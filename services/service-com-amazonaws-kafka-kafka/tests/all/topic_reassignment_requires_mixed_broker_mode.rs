// SPDX-License-Identifier: CC0-1.0

//! WHICH CLUSTER `StartTopicReassignment` acts on, driven end to end over the same
//! `MultiServiceRouter` the emulator serves from (the shared harness in
//! `tests/all/kafka_harness.rs`).
//!
//! RULE under test: a topic reassignment is the operation of a cluster in MIXED
//! BROKER MODE — one running brokers of BOTH broker categories at once, which is
//! what a migration between them leaves behind — so a cluster running one category
//! is refused `400 BadRequestException` carrying the one sentence that states that
//! precondition, whatever broker type the request names, and nothing is filed for
//! it: the cluster keeps the reassignment list it had and stays `ACTIVE`. The
//! precondition is the CLUSTER's broker mode and not the target value, so a
//! single-category cluster asked to reassign onto its OWN type and onto a type of
//! the other category are refused alike; a mixed-mode cluster is served for either
//! of the two types it runs, and only a target it runs no brokers of is refused —
//! on the target, in the words that name it.
//!
//! The rows differ along what the rule generalises over: which broker categories
//! the cluster runs (Standard only, Express only, both while a migration is still
//! rolling out, and both once it has settled), and which type the request names (the
//! cluster's own, the other category's, the one it is migrating to, the one it is
//! migrating from, and a type of neither).
//!
//! Each row stands up a cluster of its own, so one row's accepted operation is
//! never the reason another row is answered (a cluster reassigns one set of
//! partitions at a time).
//!
//! The router, the `Reply` wrapper, the percent-encoder and the `CreateCluster`
//! request builder come from [`crate::kafka_harness`], and the refusal sentence
//! from the crate's own state module, so no expected text is spelled twice.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_kafka_kafka::state::TOPIC_REASSIGNMENT_MIXED_MODE_ONLY_MESSAGE;

use crate::kafka_harness::{pct, poll_until_active, ClusterRequest, Emulator, Reply};

/// The Standard broker type the clusters below are created on, and the Express type
/// a migration moves one of them to.
const STANDARD_TYPE: &str = "kafka.m5.large";
/// See [`STANDARD_TYPE`].
const EXPRESS_TYPE: &str = "express.m7g.large";

/// A Standard type NO cluster of this suite runs: the target a mixed-mode cluster is
/// refused on the TARGET for, rather than on its broker mode.
const UNHELD_TYPE: &str = "kafka.m7g.large";

/// What the cluster of one row runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BrokerMode {
    /// Brokers of the Standard category alone, with no migration in progress.
    StandardOnly,
    /// Brokers of the Express category alone.
    ExpressOnly,
    /// A Standard cluster whose brokers an accepted `UpdateBrokerType` is moving to
    /// the Express category, asked while that update is still rolling out: the
    /// cluster runs the type it is moving from and the one it is moving to.
    MigratingInFlight,
    /// The same migration once the clock owes it its completion: the cluster runs
    /// the Express brokers it moved to and keeps the Standard ones until its
    /// partitions have been reassigned.
    MigratingSettled,
}

impl BrokerMode {
    /// The broker type a cluster of this mode is CREATED on.
    fn created_on(self) -> &'static str {
        match self {
            Self::ExpressOnly => EXPRESS_TYPE,
            _ => STANDARD_TYPE,
        }
    }

    /// Whether a cluster of this mode is migrated across the broker categories.
    fn migrates(self) -> bool {
        matches!(self, Self::MigratingInFlight | Self::MigratingSettled)
    }
}

/// One row: the cluster to stand up, the type the request names, and what the
/// service must answer.
struct Row {
    case: &'static str,
    mode: BrokerMode,
    /// `StartTopicReassignmentRequest$TargetInstanceType`.
    target: &'static str,
    /// Whether the call must be SERVED; a refused one is checked against the
    /// mixed-mode sentence unless [`Row::refused_on_target`] says otherwise.
    served: bool,
    /// Whether the refusal is the one about the TARGET the request named, which
    /// names that type, rather than the one about the cluster's broker mode.
    refused_on_target: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "standard-only, its own type",
            mode: BrokerMode::StandardOnly,
            target: STANDARD_TYPE,
            served: false,
            refused_on_target: false,
        },
        Row {
            case: "standard-only, an Express type it does not run",
            mode: BrokerMode::StandardOnly,
            target: EXPRESS_TYPE,
            served: false,
            refused_on_target: false,
        },
        Row {
            case: "express-only, its own type",
            mode: BrokerMode::ExpressOnly,
            target: EXPRESS_TYPE,
            served: false,
            refused_on_target: false,
        },
        Row {
            case: "express-only, a Standard type it does not run",
            mode: BrokerMode::ExpressOnly,
            target: STANDARD_TYPE,
            served: false,
            refused_on_target: false,
        },
        Row {
            case: "migrating, onto the Express type it is moving to",
            mode: BrokerMode::MigratingInFlight,
            target: EXPRESS_TYPE,
            served: true,
            refused_on_target: false,
        },
        Row {
            case: "migrated, back onto the Standard type it still runs",
            mode: BrokerMode::MigratingSettled,
            target: STANDARD_TYPE,
            served: true,
            refused_on_target: false,
        },
        Row {
            case: "migrated, onto a type it runs no brokers of",
            mode: BrokerMode::MigratingSettled,
            target: UNHELD_TYPE,
            served: false,
            refused_on_target: true,
        },
    ]
}

async fn start_reassignment(
    emulator: &Emulator,
    cluster_arn: &str,
    target: &str,
    client_token: &str,
) -> Reply {
    emulator
        .call(
            "POST",
            &format!("/v1/clusters/{}/topic-reassignments", pct(cluster_arn)),
            Some(json!({
                "targetInstanceType": target,
                "topicsToInclude": [".*"],
                "clientToken": client_token,
            })),
        )
        .await
}

/// The reassignment operations the cluster holds, as the listing pages them.
async fn listed_reassignments(emulator: &Emulator, cluster_arn: &str, case: &str) -> Vec<Value> {
    let listed = emulator
        .call(
            "GET",
            &format!("/v1/clusters/{}/topic-reassignments", pct(cluster_arn)),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: expected ListTopicReassignments to answer 200, got {} {}",
        listed.status, listed.body
    );
    listed
        .at("/reassignments")
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Ask `UpdateBrokerType` to move the cluster's brokers to [`EXPRESS_TYPE`], which
/// is the migration that puts it in mixed broker mode. `MANUAL` — the documented
/// default — so the service starts no reassignment of its own and every operation
/// the listing reports below is one this suite filed.
async fn migrate_to_express(emulator: &Emulator, cluster_arn: &str, case: &str) {
    let version = emulator
        .describe(cluster_arn)
        .await
        .at("/clusterInfo/currentVersion")
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: an ACTIVE cluster reports a currentVersion"))
        .to_string();
    let accepted = emulator
        .call(
            "PUT",
            &format!("/v1/clusters/{}/nodes/type", pct(cluster_arn)),
            Some(json!({
                "currentVersion": version,
                "targetInstanceType": EXPRESS_TYPE,
                "topicReassignment": "MANUAL",
            })),
        )
        .await;
    assert_eq!(
        accepted.status, 200,
        "case {case:?}: expected UpdateBrokerType to answer 200, got {} {}",
        accepted.status, accepted.body
    );
}

/// RULE: see the module docs.
#[tokio::test(flavor = "current_thread")]
async fn a_reassignment_is_served_only_for_a_cluster_running_both_broker_categories() {
    let emulator = Emulator::new();
    let rows = rows();
    // Created first, together: the move out of `CREATING` is one the CLOCK owes
    // each cluster, so the rows serve their spans alongside each other rather than
    // one after another.
    let mut clusters = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let request = ClusterRequest {
            instance_type: row.mode.created_on(),
            ..ClusterRequest::named(&format!("mixedmode-{index}"))
        };
        clusters.push(emulator.create_ok(&request).await);
    }
    for (row, cluster_arn) in rows.iter().zip(&clusters) {
        poll_until_active(&emulator, cluster_arn, row.case).await;
        if row.mode.migrates() {
            migrate_to_express(&emulator, cluster_arn, row.case).await;
        }
    }
    for (row, cluster_arn) in rows.iter().zip(&clusters) {
        let case = row.case;
        // A migration the row asks to be SETTLED is waited out here — its
        // completion is one the clock owes the cluster, so this looks again until
        // it is reported rather than waiting a span. A row asking for one still
        // rolling out waits for nothing, and is served either way: the cluster runs
        // both broker types from the moment the update is accepted.
        if row.mode == BrokerMode::MigratingSettled {
            poll_until_active(&emulator, cluster_arn, case).await;
        }
        let before = listed_reassignments(&emulator, cluster_arn, case).await;
        let answered = start_reassignment(&emulator, cluster_arn, row.target, case).await;
        let after = listed_reassignments(&emulator, cluster_arn, case).await;

        if row.served {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: a cluster running both broker categories is served, got {} {}",
                answered.status, answered.body
            );
            assert_eq!(
                (
                    answered.at("/clusterArn").as_str(),
                    answered.at("/status").as_str()
                ),
                (Some(cluster_arn.as_str()), Some("PENDING")),
                "case {case:?}: the served call reports the cluster it acts on and a queued \
                 operation, got {}",
                answered.body
            );
            assert_eq!(
                after.len(),
                before.len() + 1,
                "case {case:?}: the served call files exactly one operation, got {after:?}"
            );
            continue;
        }

        assert_eq!(
            (answered.status, answered.error_code()),
            (400, "BadRequestException"),
            "case {case:?}: expected a 400 BadRequestException, got {} {}",
            answered.status,
            answered.body
        );
        match row.refused_on_target {
            // The TARGET is what is at fault here, so the refusal names it and is
            // not the sentence about the cluster's broker mode.
            true => {
                let message = answered.error_message();
                assert!(
                    message.contains(row.target)
                        && message != TOPIC_REASSIGNMENT_MIXED_MODE_ONLY_MESSAGE,
                    "case {case:?}: expected the refusal to name the target {:?}, got {}",
                    row.target,
                    answered.body
                );
            }
            false => assert_eq!(
                answered.error_message(),
                TOPIC_REASSIGNMENT_MIXED_MODE_ONLY_MESSAGE,
                "case {case:?}: expected the mixed-broker-mode sentence, got {}",
                answered.body
            ),
        }
        assert_eq!(
            after, before,
            "case {case:?}: a refused start files nothing, got {after:?}"
        );
        assert_eq!(
            emulator
                .describe(cluster_arn)
                .await
                .at("/clusterInfo/state")
                .as_str(),
            Some("ACTIVE"),
            "case {case:?}: a refused start leaves the cluster serving"
        );
    }
}

/// How long this suite waits for a status the clock owes a reassignment before it
/// calls the emulator broken: far longer than the spans the service owes those
/// transitions, so the deadline says nothing about how fast the host runs.
const REASSIGNMENT_DEADLINE: Duration = Duration::from_secs(60);

/// The cadence an unsettled reassignment is re-read at — a probing interval, not a
/// bound on any transition.
const REASSIGNMENT_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// RULE, over the END of a migration: mixed broker mode lasts until the partitions
/// have moved onto the broker type the cluster migrated TO — the brokers of the type
/// it moved off are retired then — so a reassignment is served while a cluster is
/// mixed and refused, in that same sentence, once its own reassignment onto the type
/// it now runs has completed.
#[tokio::test(flavor = "current_thread")]
async fn a_cluster_whose_partitions_have_moved_runs_one_broker_type_again() {
    let emulator = Emulator::new();
    let case = "migration-completed";
    let request = ClusterRequest {
        instance_type: STANDARD_TYPE,
        ..ClusterRequest::named("mixedmode-completed")
    };
    let cluster_arn = emulator.create_ok(&request).await;
    poll_until_active(&emulator, &cluster_arn, case).await;
    migrate_to_express(&emulator, &cluster_arn, case).await;
    poll_until_active(&emulator, &cluster_arn, case).await;

    let served = start_reassignment(&emulator, &cluster_arn, EXPRESS_TYPE, "first").await;
    assert_eq!(
        served.status, 200,
        "case {case:?}: a migrating cluster is served, got {} {}",
        served.status, served.body
    );
    let operation_arn = served
        .at("/topicReassignmentOperationArn")
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the start returned no operation ARN"))
        .to_string();

    // Waited for the CONDITION the operation's own reader reports: its completion is
    // one the clock owes it.
    let deadline = Instant::now() + REASSIGNMENT_DEADLINE;
    loop {
        let described = emulator
            .call(
                "GET",
                &format!(
                    "/v1/clusters/{}/topic-reassignments/{}",
                    pct(&cluster_arn),
                    pct(&operation_arn)
                ),
                None,
            )
            .await;
        if described.at("/status").as_str() == Some("COMPLETE") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the reassignment never reported COMPLETE, last read {} {}",
            described.status,
            described.body
        );
        std::thread::sleep(REASSIGNMENT_POLL_INTERVAL);
    }

    // The partitions are across, so the cluster runs the Express brokers alone and
    // has no migration left to reassign within.
    let refused = start_reassignment(&emulator, &cluster_arn, EXPRESS_TYPE, "second").await;
    assert_eq!(
        (
            refused.status,
            refused.error_code(),
            refused.error_message()
        ),
        (
            400,
            "BadRequestException",
            TOPIC_REASSIGNMENT_MIXED_MODE_ONLY_MESSAGE
        ),
        "case {case:?}: a cluster whose partitions have moved is refused in the mixed-broker-mode \
         sentence, got {} {}",
        refused.status,
        refused.body
    );
    assert_eq!(
        listed_reassignments(&emulator, &cluster_arn, case).await.len(),
        1,
        "case {case:?}: the cluster still holds exactly the one operation it accepted"
    );
}
