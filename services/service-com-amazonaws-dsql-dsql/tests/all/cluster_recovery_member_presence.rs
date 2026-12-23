// SPDX-License-Identifier: CC0-1.0

//! WHICH MEMBERS a read reports about a cluster's recovery window and its
//! deletion, and when.
//!
//! RULE: every member of `recoveryDetails`, and `deletionTime` beside it, is
//! reported exactly while the cluster it describes is in the state that member
//! applies to, and absent otherwise:
//!
//! * `recoveryPeriodInDays` is the cluster's own setting and `@required` inside the
//!   structure, so every read of every cluster reports it;
//! * `earliestRecoverableTime` is "absent when `recoveryPeriodInDays` is 0, and
//!   absent until the cluster first becomes `ACTIVE`", so a cluster still coming
//!   up, one waiting for its peering and one whose creation failed report none, and
//!   a cluster that has once been `ACTIVE` keeps reporting one for the rest of its
//!   life;
//! * `deletionTime` is "present only when the status is `DELETING` or `DELETED`";
//! * `recoverableUntil` is "present only when the status is `DELETING` or `DELETED`
//!   and the cluster can still be recovered", so the window a cluster has already
//!   outlived is named by nothing.
//!
//! Source for all four: `smithy_query(query="shape", shape="RecoveryDetails")` and
//! `smithy_query(query="doc", shape="GetClusterOutput", member="deletionTime")`.
//!
//! The table spans what the rule generalises over rather than one cluster: every
//! `ClusterStatus` the model publishes, read from the model's own value set; the
//! recovery period on both published bounds and off (0, 1 day, 35 days); whether
//! the cluster had come up before its deletion, for the statuses where both are
//! possible; and a deletion old enough to have closed the window beside one that
//! has not. The lifecycle cases drive the same rule through the emulator's own
//! create, read and delete, so what the clock does to those members is read back
//! over the wire.
//!
//! Every call goes through the `Dsql` harness in `tests/all/harness.rs`, this
//! crate's one test client.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_dsql_dsql::ops::types::CLUSTER_STATUS_VALUES;
use service_com_amazonaws_dsql_dsql::state::{
    new_vpc_endpoint_service_suffix, Cluster, ComAmazonawsDsqlDsqlState, RECOVERY_DAY,
    STATUS_ACTIVE, STATUS_CREATING, STATUS_DELETED, STATUS_DELETING, STATUS_FAILED,
    STATUS_PENDING_DELETE, STATUS_PENDING_SETUP,
};

use crate::harness::{expected_arn, Answer, Dsql};

/// The region every case of this suite is served at.
const REGION: &str = "us-east-1";

/// How long a case waits for a status the clock owes before giving up. Generous:
/// it bounds a wait for a condition, not the span the emulator settles in.
const DEADLINE: Duration = Duration::from_secs(30);

/// How often a case looks again while waiting for such a status.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(20);

/// The published bounds of `recoveryPeriodInDays` and one value between them.
/// Source: `smithy_query(query="shape", shape="RecoveryPeriodInDays")` —
/// `@range(min: 0, max: 35)`.
const RECOVERY_PERIODS: [i32; 3] = [0, 1, 35];

/// One seeded cluster: the status a read finds it in, whether the clock had carried
/// it into `ACTIVE` before that, how long ago it was deleted (`None` for a cluster
/// nobody deleted) and the recovery period it holds.
struct Case {
    status: &'static str,
    has_been_active: bool,
    deleted_ago: Option<Duration>,
    period: i32,
}

impl Case {
    /// The name a failure reports this case by.
    fn name(&self) -> String {
        format!(
            "a {} cluster holding {} day(s), {}, {}",
            self.status,
            self.period,
            if self.has_been_active {
                "which had come up"
            } else {
                "which never came up"
            },
            match self.deleted_ago {
                Some(ago) => format!("deleted {ago:?} ago"),
                None => "never deleted".to_string(),
            }
        )
    }

    /// Whether the cluster's own removal has started, which is what the model names
    /// for `deletionTime` and `recoverableUntil`: the status is `DELETING` or
    /// `DELETED`. Spelled from the status here so the table states the expectation
    /// rather than reading it off the code under test.
    fn removal_started(&self) -> bool {
        self.status == STATUS_DELETING || self.status == STATUS_DELETED
    }

    /// Whether the window this cluster's deletion opened is still open: its
    /// deletion happened less than a recovery period ago.
    fn recovery_window_open(&self) -> bool {
        self.deleted_ago
            .is_some_and(|ago| ago < RECOVERY_DAY * u32::try_from(self.period).unwrap_or_default())
    }
}

/// Whether a cluster in `status` can have reached `ACTIVE` already, can only not
/// have, or could be either.
///
/// A cluster is `CREATING` before it ever comes up, waits in `PENDING_SETUP` for a
/// peering it has not had yet, and reaches `FAILED` from `CREATING`, so none of the
/// three has been `ACTIVE`. Every status a cluster reaches from service has.
/// A deletion can be asked for in either case — a multi-Region cluster can be
/// deleted while it is still waiting for its peering — so the deletion chain takes
/// both.
fn has_been_active_values(status: &str) -> &'static [bool] {
    if status == STATUS_CREATING || status == STATUS_PENDING_SETUP || status == STATUS_FAILED {
        &[false]
    } else if status == STATUS_PENDING_DELETE
        || status == STATUS_DELETING
        || status == STATUS_DELETED
    {
        &[false, true]
    } else {
        &[true]
    }
}

/// Every case the table drives: each published status, crossed with the
/// `has_been_active` values that status admits, each recovery period, and — for a
/// status the deletion chain reports — a deletion whose window is still open beside
/// one whose window has closed.
fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for status in CLUSTER_STATUS_VALUES {
        let deletions: &[Option<Duration>] = if *status == STATUS_PENDING_DELETE
            || *status == STATUS_DELETING
            || *status == STATUS_DELETED
        {
            // An hour ago, which every non-zero period still covers, and longer ago
            // than the longest period the member admits, which none covers.
            &[
                Some(Duration::from_secs(3_600)),
                Some(Duration::from_secs(3_600 + 36 * 24 * 3_600)),
            ]
        } else {
            &[None]
        };
        for has_been_active in has_been_active_values(status) {
            for deleted_ago in deletions {
                for period in RECOVERY_PERIODS {
                    cases.push(Case {
                        status,
                        has_been_active: *has_been_active,
                        deleted_ago: *deleted_ago,
                        period,
                    });
                }
            }
        }
    }
    cases
}

/// The cluster `case` describes, stored as the store holds one: the clock owes it
/// nothing, so a read finds it in exactly the status the case names.
fn stored_cluster(identifier: &str, case: &Case, now: SystemTime) -> Cluster {
    Cluster {
        identifier: identifier.to_string(),
        vpc_endpoint_service_suffix: new_vpc_endpoint_service_suffix(),
        arn: expected_arn(REGION, identifier),
        status: case.status.to_string(),
        // Old enough that no recovery period the table drives reaches past it, so
        // the window's near end is what the period decides rather than the age.
        creation_time: now - RECOVERY_DAY * 40,
        deletion_protection_enabled: false,
        kms_encryption_key: None,
        encryption_details: None,
        multi_region_properties: None,
        multi_region_enabled: false,
        tags: Default::default(),
        metric_groups: Default::default(),
        policy: None,
        last_policy_version: 0,
        streams: Default::default(),
        // Nothing owed, so the read reports the seeded status itself.
        pending: None,
        encryption_pending: None,
        recovery_period_in_days: case.period,
        source_cluster_arn: None,
        deletion_time: case.deleted_ago.map(|ago| now - ago),
        has_been_active: case.has_been_active,
        failure: None,
        database: None,
        ephemeral_deleted_at: None,
        early_access: Default::default(),
        versions: Default::default(),
    }
}

/// A 26-character cluster id for case `n`, which `ClusterId`'s `^[a-z0-9]{26}$`
/// admits.
fn cluster_id_for(n: usize) -> String {
    format!("{n:026}")
}

/// Whether a member of the reply is present at all.
fn present(answer: &Answer, member: &str) -> bool {
    !answer.get(member).is_null()
}

/// Whether a member of the reply's `recoveryDetails` is present at all.
fn detail_present(answer: &Answer, member: &str) -> bool {
    answer
        .get("recoveryDetails")
        .get(member)
        .is_some_and(|value| !value.is_null())
}

/// RULE: a read reports each recovery and deletion member exactly where the model
/// says it applies, for every published status and every published period.
#[tokio::test]
async fn each_recovery_member_is_reported_exactly_where_it_applies() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let dsql = Dsql::sharing(&engine, REGION);
    let now = SystemTime::now();

    for (number, case) in cases().into_iter().enumerate() {
        let identifier = cluster_id_for(number + 1);
        let name = case.name();
        engine
            .state::<ComAmazonawsDsqlDsqlState>()
            .lock()
            .clusters
            .insert(identifier.clone(), stored_cluster(&identifier, &case, now));

        let read = dsql.get(&identifier).await;
        assert_eq!(
            read.status, 200,
            "case {name:?}: GetCluster must report the stored cluster, got {} {:?}",
            read.status, read.body
        );

        // The `@required` member of the structure: every cluster reports its own
        // period, the cluster opted out of recovery included.
        assert_eq!(
            read.get("recoveryDetails")
                .get("recoveryPeriodInDays")
                .and_then(Value::as_i64),
            Some(i64::from(case.period)),
            "case {name:?}: expected the cluster's own period, got {:?}",
            read.get("recoveryDetails")
        );

        let expected_earliest = case.period > 0 && case.has_been_active;
        assert_eq!(
            detail_present(&read, "earliestRecoverableTime"),
            expected_earliest,
            "case {name:?}: earliestRecoverableTime must be {} here, got {:?}",
            if expected_earliest { "present" } else { "absent" },
            read.get("recoveryDetails")
        );

        let expected_deletion_time = case.removal_started();
        assert_eq!(
            present(&read, "deletionTime"),
            expected_deletion_time,
            "case {name:?}: deletionTime must be {} here, got {:?}",
            if expected_deletion_time {
                "present"
            } else {
                "absent"
            },
            read.get("deletionTime")
        );

        let expected_until = case.removal_started() && case.recovery_window_open();
        assert_eq!(
            detail_present(&read, "recoverableUntil"),
            expected_until,
            "case {name:?}: recoverableUntil must be {} here, got {:?}",
            if expected_until { "present" } else { "absent" },
            read.get("recoveryDetails")
        );
    }
}

/// RULE, through the emulator's own lifecycle: the window is absent until the
/// cluster first becomes `ACTIVE`, so the create's own reply names no earliest
/// point however long a period the cluster holds, and the read once the clock has
/// brought the cluster up names one exactly when that period is not 0.
#[tokio::test]
async fn a_cluster_reports_no_window_until_it_first_becomes_active() {
    let dsql = Dsql::new();
    for period in RECOVERY_PERIODS {
        let case = format!("a cluster created holding {period} day(s)");
        let created = dsql
            .create(json!({"deletionProtectionEnabled": false, "recoveryPeriodInDays": period}))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateCluster must be served, got {} {:?}",
            created.status, created.body
        );
        assert_eq!(
            created.str("status"),
            STATUS_CREATING,
            "case {case:?}: a create answers the cluster still coming up, got {:?}",
            created.get("status")
        );
        assert!(
            !detail_present(&created, "earliestRecoverableTime"),
            "case {case:?}: a cluster that has not become ACTIVE yet has no earliest point, \
             got {:?}",
            created.get("recoveryDetails")
        );
        assert!(
            !present(&created, "deletionTime"),
            "case {case:?}: nobody has deleted the created cluster, got {:?}",
            created.get("deletionTime")
        );

        let identifier = created.str("identifier");
        let active = waited_for(&dsql, &identifier, STATUS_ACTIVE).await;
        assert_eq!(
            detail_present(&active, "earliestRecoverableTime"),
            period > 0,
            "case {case:?}: once the cluster is ACTIVE the window exists exactly when the \
             period is not 0, got {:?}",
            active.get("recoveryDetails")
        );
        assert!(
            !detail_present(&active, "recoverableUntil"),
            "case {case:?}: a live cluster's window is not closing, got {:?}",
            active.get("recoveryDetails")
        );
    }
}

/// RULE, through the emulator's own lifecycle: a cluster whose removal has started
/// reports its deletion time and the instant its window closes, where the same
/// cluster reported neither while it was in service.
#[tokio::test]
async fn a_cluster_being_removed_reports_its_deletion_and_its_closing_window() {
    let dsql = Dsql::new();
    let period = 1;
    let created = dsql
        .create(json!({"deletionProtectionEnabled": false, "recoveryPeriodInDays": period}))
        .await;
    assert_eq!(
        created.status, 200,
        "CreateCluster must be served, got {} {:?}",
        created.status, created.body
    );
    let identifier = created.str("identifier");
    let active = waited_for(&dsql, &identifier, STATUS_ACTIVE).await;
    assert!(
        !present(&active, "deletionTime") && !detail_present(&active, "recoverableUntil"),
        "a cluster in service reports neither member, got {:?}",
        active.body
    );

    let deleted = dsql.delete(&identifier).await;
    assert_eq!(
        deleted.status, 200,
        "DeleteCluster must be served, got {} {:?}",
        deleted.status, deleted.body
    );

    // Whichever leg of the removal the read lands in — `DELETING` while the clock
    // still owes the removal, `DELETED` once it has come due, which only the
    // `include-deleted` read reports — the same two members apply, so the rule is
    // asserted on whichever answers rather than on a race with the clock.
    let (leg, read) = read_while_being_removed(&dsql, &identifier).await;
    assert!(
        [STATUS_DELETING, STATUS_DELETED].contains(&read.str("status").as_str()),
        "case {leg}: expected a status of the removal, got {:?}",
        read.get("status")
    );
    let deletion_time = read
        .get("deletionTime")
        .as_f64()
        .unwrap_or_else(|| panic!("case {leg}: expected a deletionTime, got {:?}", read.body));
    let until = read
        .get("recoveryDetails")
        .get("recoverableUntil")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| {
            panic!(
                "case {leg}: expected a closing window, got {:?}",
                read.get("recoveryDetails")
            )
        });
    let expected_until = deletion_time + RECOVERY_DAY.as_secs_f64() * f64::from(period);
    assert!(
        (until - expected_until).abs() < 1.0,
        "case {leg}: the window closes a period after the deletion ({expected_until}), got {until}"
    );
    assert!(
        detail_present(&read, "earliestRecoverableTime"),
        "case {leg}: a cluster that has been ACTIVE keeps its earliest point, got {:?}",
        read.get("recoveryDetails")
    );
}

/// The read that reports a cluster whose removal has started, and which leg of the
/// removal it found: the live read while the cluster is still `DELETING`, and the
/// `include-deleted` read once the clock has carried it to `DELETED`.
async fn read_while_being_removed(dsql: &Dsql, identifier: &str) -> (&'static str, Answer) {
    let live = dsql.get(identifier).await;
    if live.status == 200 {
        return ("the removal still in flight", live);
    }
    let recoverable = dsql
        .call(
            "GET",
            &format!("/cluster/{identifier}?include-deleted=true"),
            None,
        )
        .await;
    assert_eq!(
        recoverable.status, 200,
        "a deleted cluster inside its window is reported to the include-deleted read, got {} {:?}",
        recoverable.status, recoverable.body
    );
    ("the removal already settled", recoverable)
}

/// Look at `GetCluster` until the cluster reports `status`, or the deadline passes.
///
/// The emulator never sleeps for a transition it owes — it stores the instant it
/// falls due — so a case that wants the settled state waits for the CONDITION.
async fn waited_for(dsql: &Dsql, identifier: &str, status: &str) -> Answer {
    let giving_up_at = SystemTime::now() + DEADLINE;
    loop {
        let read = dsql.get(identifier).await;
        if read.status == 200 && read.str("status") == status {
            return read;
        }
        assert!(
            SystemTime::now() < giving_up_at,
            "the cluster {identifier} must reach {status}, got {} {:?}",
            read.status,
            read.body
        );
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}
