// SPDX-License-Identifier: CC0-1.0

//! The EARLY-ACCESS options a cluster is created with: the `ephemeral` lifetime
//! after which Aurora DSQL deletes it, the `earlyAccess` features in effect on it
//! and the major `versions` it runs on.
//!
//! RULE: the three members are create-only, interlocked and read back off the
//! cluster. An `ephemeral` lifetime is an ISO 8601 duration of at most seven days,
//! and the instant it runs out — measured from the cluster's creation — is the
//! `ephemeral.clusterWillBeDeletedAt` every read reports and the instant the clock
//! itself starts the cluster's deletion, whether or not anybody calls and whatever
//! the cluster's deletion protection says, because that protection refuses a CALL.
//! A cluster reports the early-access features its create enabled and the major
//! version its create named — or the version of the cluster it was created FROM —
//! with the most recent action for that version and the status of that action,
//! which follows the cluster's own status. A create whose members contradict the
//! conditions their documentation states is refused with `ValidationException`
//! (400) naming the member, and nothing is created.
//!
//! The tables span the class rather than one case: every form the lifetime arrives
//! in and the bound past it, several major versions, and each documented
//! contradiction. Everything is driven over the wire through the `Dsql` harness in
//! `tests/all/harness.rs`.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_dsql_dsql::state::{
    FEATURE_PREVIEW_VERSIONS, FEATURE_VERSION_UPGRADES, STATUS_ACTIVE, STATUS_CREATING,
    VERSION_ACTION_DEFAULT, VERSION_STATUS_COMPLETE, VERSION_STATUS_IN_PROGRESS,
};

use crate::harness::{Answer, Dsql};

/// How long a case waits for a change the clock owes before giving up. Generous: it
/// bounds a wait for a condition, not the span the emulator settles in.
const DEADLINE: Duration = Duration::from_secs(30);

/// How often a case looks again while waiting for such a change.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(20);

/// The shortest lifetime the member's `@pattern` can spell, which is what the case
/// that waits for the automatic deletion asks for
/// (`^P(?:\d+W|(?:\d+D)?(?:T(?:\d+H)?(?:\d+M)?(?:\d+S)?)?)$`,
/// `smithy_query(query="shape", shape="EphemeralDuration")`).
const SHORTEST_LIFETIME: &str = "PT1S";

/// RULE: the instant a read reports as `ephemeral.clusterWillBeDeletedAt` is the
/// cluster's creation plus the lifetime its create named, and an ephemeral cluster
/// holds no recovery period.
#[tokio::test]
async fn the_reported_deletion_instant_is_the_creation_plus_the_lifetime() {
    let dsql = Dsql::new();

    // Every form the duration grammar the member admits spells a span in — hours,
    // days, the week designator, a combination, and the documented maximum — with
    // the span it names in seconds.
    let cases: [(&str, u64); 6] = [
        ("PT1H", 3_600),
        ("PT12H", 12 * 3_600),
        ("P3D", 3 * 86_400),
        ("P1W", 7 * 86_400),
        ("P7D", 7 * 86_400),
        ("P1DT2H3M4S", 86_400 + 2 * 3_600 + 3 * 60 + 4),
    ];
    for (lifetime, seconds) in cases {
        let created = dsql
            .create(json!({
                "deletionProtectionEnabled": false,
                "ephemeral": lifetime,
                "earlyAccess": [FEATURE_VERSION_UPGRADES],
            }))
            .await;
        assert_eq!(
            created.status, 200,
            "case {lifetime}: CreateCluster must be served, got {} {:?}",
            created.status, created.body
        );
        let identifier = created.str("identifier");
        let announced = deletion_instant(&created);
        assert_eq!(
            announced.map(|at| at - instant(&created, "creationTime").unwrap_or_default()),
            Some(seconds as f64),
            "case {lifetime}: expected the cluster to be deleted {seconds} s after its \
             creation, got {:?}",
            created.get("ephemeral")
        );

        // The same instant, read back off the cluster: it is the cluster's own and
        // no later read recomputes it.
        let read = dsql.get(&identifier).await;
        assert_eq!(
            deletion_instant(&read),
            announced,
            "case {lifetime}: every read reports one deletion instant, got {:?} after \
             {announced:?}",
            read.get("ephemeral")
        );
        assert_eq!(
            read.get("earlyAccess"),
            json!([FEATURE_VERSION_UPGRADES]),
            "case {lifetime}: the cluster reports the features its create enabled, got \
             {:?}",
            read.get("earlyAccess")
        );
        // "You can't recover an ephemeral cluster to an earlier point in time. Its
        // recovery period is 0."
        assert_eq!(
            read.get("recoveryDetails")
                .get("recoveryPeriodInDays")
                .and_then(Value::as_i64),
            Some(0),
            "case {lifetime}: an ephemeral cluster holds no recovery period, got {:?}",
            read.get("recoveryDetails")
        );
    }
}

/// RULE: the clock deletes an ephemeral cluster when its lifetime runs out — the
/// deletion is Aurora DSQL's own, so the cluster's deletion protection, which
/// refuses a CALL, does not hold it off.
#[tokio::test]
async fn the_clock_deletes_an_ephemeral_cluster_when_its_lifetime_runs_out() {
    let dsql = Dsql::new();

    // No `deletionProtectionEnabled`, so the member takes its modelled default of
    // true (`smithy_query(query="operation", operation="CreateCluster")`): a
    // caller's own `DeleteCluster` would be refused over it.
    let created = dsql
        .create(json!({
            "ephemeral": SHORTEST_LIFETIME,
            "earlyAccess": [FEATURE_VERSION_UPGRADES],
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "CreateCluster must be served, got {} {:?}",
        created.status, created.body
    );
    assert_eq!(
        created.get("deletionProtectionEnabled"),
        json!(true),
        "the cluster must carry the member's default, got {:?}",
        created.get("deletionProtectionEnabled")
    );
    let identifier = created.str("identifier");

    // The caller asks for nothing more: the deletion is owed by the clock.
    waited_for_absence(&dsql, &identifier).await;
    let listed: Vec<String> = dsql
        .list("")
        .await
        .get("clusters")
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .filter_map(|cluster| cluster.get("identifier").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    assert!(
        !listed.contains(&identifier),
        "the deleted cluster must leave the listing, got {listed:?}"
    );
}

/// RULE: a cluster reports the major version its create named, with the action that
/// version carries and the status of that action — which follows the cluster's own
/// status.
#[tokio::test]
async fn a_cluster_reports_the_major_version_it_was_created_on() {
    let dsql = Dsql::new();

    // Several values of `MvrVersion`'s `^MVR\.[0-9]{4}\.[1-9][0-9]?$`
    // (`smithy_query(query="shape", shape="MvrVersion")`), the two-digit minor
    // among them.
    for version in ["MVR.2026.1", "MVR.2025.9", "MVR.2030.12"] {
        let created = dsql
            .create(json!({
                "deletionProtectionEnabled": false,
                "ephemeral": "PT12H",
                "earlyAccess": [FEATURE_PREVIEW_VERSIONS],
                "versions": [{"version": version}],
            }))
            .await;
        assert_eq!(
            created.status, 200,
            "case {version}: CreateCluster must be served, got {} {:?}",
            created.status, created.body
        );
        assert_eq!(
            created.str("status"),
            STATUS_CREATING,
            "case {version}: a created cluster is still coming up, got {:?}",
            created.get("status")
        );
        // The cluster is coming up ON that version, so the action is in progress
        // while the cluster is.
        assert_eq!(
            created.get("versions"),
            json!([{
                "version": version,
                "action": VERSION_ACTION_DEFAULT,
                "status": VERSION_STATUS_IN_PROGRESS,
            }]),
            "case {version}: expected the version the create named, got {:?}",
            created.get("versions")
        );

        let identifier = created.str("identifier");
        let up = waited_for(&dsql, &identifier, STATUS_ACTIVE).await;
        assert_eq!(
            up.get("versions"),
            json!([{
                "version": version,
                "action": VERSION_ACTION_DEFAULT,
                "status": VERSION_STATUS_COMPLETE,
            }]),
            "case {version}: once the cluster is up the action is complete, got {:?}",
            up.get("versions")
        );
    }
}

/// RULE: "a cluster that you create from a source uses the source cluster's
/// version", so the created cluster reports the version the source runs on without
/// naming one of its own.
#[tokio::test]
async fn a_cluster_created_from_a_source_runs_the_sources_version() {
    let dsql = Dsql::new();
    let version = "MVR.2025.4";

    // The source: a cluster on a major version of its own, with a recovery window
    // open so a create can be made from it.
    let source = dsql
        .create(json!({
            "deletionProtectionEnabled": false,
            "recoveryPeriodInDays": 7,
            "versions": [{"version": version}],
        }))
        .await;
    assert_eq!(
        source.status, 200,
        "the source cluster must be created, got {} {:?}",
        source.status, source.body
    );
    let source_identifier = source.str("identifier");
    waited_for(&dsql, &source_identifier, STATUS_ACTIVE).await;

    let at = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("the clock is past the epoch")
        .as_secs_f64();
    let created = dsql
        .create(json!({
            "deletionProtectionEnabled": false,
            "source": {"pointInTime": {
                "sourceClusterIdentifier": source_identifier,
                "target": {"timestamp": at},
            }},
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "CreateCluster from a source must be served, got {} {:?}",
        created.status, created.body
    );
    let identifier = created.str("identifier");
    let read = waited_for(&dsql, &identifier, STATUS_ACTIVE).await;
    assert_eq!(
        read.get("versions"),
        json!([{
            "version": version,
            "action": VERSION_ACTION_DEFAULT,
            "status": VERSION_STATUS_COMPLETE,
        }]),
        "the created cluster must run the source cluster's version, got {:?}",
        read.get("versions")
    );
}

/// RULE: a cluster created without the three members reports none of them — the
/// cluster is not ephemeral, has no early-access feature in effect and runs no
/// version this service holds.
#[tokio::test]
async fn a_cluster_created_without_the_members_reports_none_of_them() {
    let dsql = Dsql::new();
    let created = dsql.create(json!({"deletionProtectionEnabled": false})).await;
    assert_eq!(
        created.status, 200,
        "CreateCluster must be served, got {} {:?}",
        created.status, created.body
    );
    let read = dsql.get(&created.str("identifier")).await;
    for member in ["ephemeral", "earlyAccess", "versions"] {
        for (call, answer) in [("CreateCluster", &created), ("GetCluster", &read)] {
            assert_eq!(
                answer.get(member),
                Value::Null,
                "case {call}: a cluster created without {member} reports none, got {:?}",
                answer.get(member)
            );
        }
    }
}

/// RULE: a create whose early-access members contradict the conditions their
/// documentation states is refused with `ValidationException` (400) naming the
/// member, and nothing is created.
#[tokio::test]
async fn the_documented_contradictions_are_refused() {
    let dsql = Dsql::new();

    let cases: [(&str, Value, &str); 8] = [
        (
            "an ephemeral lifetime with no early-access feature",
            json!({"ephemeral": "PT12H"}),
            "earlyAccess",
        ),
        (
            "a feature that requires an ephemeral cluster, without one",
            json!({"earlyAccess": [FEATURE_VERSION_UPGRADES]}),
            "ephemeral",
        ),
        (
            "an ephemeral lifetime past the documented maximum",
            json!({"ephemeral": "P8D", "earlyAccess": [FEATURE_VERSION_UPGRADES]}),
            "ephemeral",
        ),
        (
            "a lifetime that names no span at all",
            json!({"ephemeral": "P", "earlyAccess": [FEATURE_VERSION_UPGRADES]}),
            "ephemeral",
        ),
        (
            "an ephemeral multi-Region cluster",
            json!({
                "ephemeral": "PT12H",
                "earlyAccess": [FEATURE_VERSION_UPGRADES],
                "multiRegionProperties": {"multiRegionEnabled": true},
            }),
            "ephemeral",
        ),
        (
            "an ephemeral cluster with a recovery period",
            json!({
                "ephemeral": "PT12H",
                "earlyAccess": [FEATURE_VERSION_UPGRADES],
                "recoveryPeriodInDays": 7,
            }),
            "recoveryPeriodInDays",
        ),
        (
            "more than one major version",
            json!({"versions": [{"version": "MVR.2026.1"}, {"version": "MVR.2026.2"}]}),
            "versions",
        ),
        (
            "a major version beside a source",
            json!({
                "versions": [{"version": "MVR.2026.1"}],
                "source": {"pointInTime": {
                    "sourceClusterIdentifier": "aaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "target": {"timestamp": 1.0},
                }},
            }),
            "versions",
        ),
    ];
    for (case, body, member) in cases {
        let mut request = json!({"deletionProtectionEnabled": false});
        for (name, value) in body.as_object().expect("the case body is an object") {
            request[name] = value.clone();
        }
        let refused = dsql.create(request).await;
        assert_eq!(
            refused.status, 400,
            "case {case}: expected the modelled 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error.as_deref(),
            Some("ValidationException"),
            "case {case}: expected a ValidationException, got {:?}",
            refused.error
        );
        let named: Vec<String> = refused
            .get("fieldList")
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .filter_map(|field| field.get("name").and_then(Value::as_str))
            .map(str::to_string)
            .collect();
        assert!(
            named.iter().any(|name| name == member),
            "case {case}: the refusal must name {member}, got {named:?} in {:?}",
            refused.body
        );
    }

    // Nothing of any of them was created.
    let listed = dsql.list("").await;
    assert_eq!(
        listed.get("clusters"),
        json!([]),
        "a refused create must mint no cluster, got {:?}",
        listed.get("clusters")
    );
}

/// RULE: a retry carrying the `clientToken` of a served create answers the entries
/// that call reported, and the same token presented for a create asking for a
/// different lifetime is a conflict.
#[tokio::test]
async fn a_retry_answers_the_entries_the_first_call_reported() {
    let dsql = Dsql::new();
    let token = "early-access-token";
    let body = json!({
        "deletionProtectionEnabled": false,
        "clientToken": token,
        "ephemeral": "PT12H",
        "earlyAccess": [FEATURE_PREVIEW_VERSIONS],
        "versions": [{"version": "MVR.2026.3"}],
    });

    let created = dsql.create(body.clone()).await;
    assert_eq!(
        created.status, 200,
        "CreateCluster must be served, got {} {:?}",
        created.status, created.body
    );
    let identifier = created.str("identifier");
    // The clock carries the cluster on, which is what the entries the retry answers
    // must NOT follow: a retry answers the result of the original call.
    waited_for(&dsql, &identifier, STATUS_ACTIVE).await;

    let replayed = dsql.create(body).await;
    assert_eq!(
        replayed.status, 200,
        "the retry must be served, got {} {:?}",
        replayed.status, replayed.body
    );
    assert_eq!(
        replayed.str("identifier"),
        identifier,
        "the retry must mint no second cluster, got {:?}",
        replayed.body
    );
    assert_eq!(
        replayed.get("versions"),
        created.get("versions"),
        "the retry must answer the entries the first call reported, got {:?} after {:?}",
        replayed.get("versions"),
        created.get("versions")
    );
    assert_eq!(
        replayed.get("ephemeral"),
        created.get("ephemeral"),
        "the retry must answer the deletion instant the first call reported, got {:?} \
         after {:?}",
        replayed.get("ephemeral"),
        created.get("ephemeral")
    );

    // The same token for a create asking for a DIFFERENT lifetime is another
    // request wearing a used token.
    let conflicting = dsql
        .create(json!({
            "deletionProtectionEnabled": false,
            "clientToken": token,
            "ephemeral": "PT13H",
            "earlyAccess": [FEATURE_PREVIEW_VERSIONS],
            "versions": [{"version": "MVR.2026.3"}],
        }))
        .await;
    assert_eq!(
        conflicting.status, 409,
        "case a used token with another lifetime: expected the modelled 409, got {} {:?}",
        conflicting.status, conflicting.body
    );
}

/// The `ephemeral.clusterWillBeDeletedAt` an answer reports, as the epoch seconds
/// the restJson1 protocol carries a timestamp as.
fn deletion_instant(answer: &Answer) -> Option<f64> {
    answer
        .get("ephemeral")
        .get("clusterWillBeDeletedAt")
        .and_then(Value::as_f64)
}

/// One timestamp member of an answer, read the same way.
fn instant(answer: &Answer, member: &str) -> Option<f64> {
    answer.get(member).as_f64()
}

/// Look at `GetCluster` until the cluster reports `status`, or the deadline passes.
///
/// The emulator never sleeps for a change it owes — it stores the instant it falls
/// due — so a case that wants the settled state waits for the CONDITION.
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

/// Look at `GetCluster` until the cluster is no longer among the live ones, or the
/// deadline passes.
async fn waited_for_absence(dsql: &Dsql, identifier: &str) {
    let giving_up_at = SystemTime::now() + DEADLINE;
    loop {
        let read = dsql.get(identifier).await;
        if read.status == 404 {
            return;
        }
        assert!(
            SystemTime::now() < giving_up_at,
            "the cluster {identifier} must be deleted when its lifetime runs out, got \
             {} {:?}",
            read.status,
            read.body
        );
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}
