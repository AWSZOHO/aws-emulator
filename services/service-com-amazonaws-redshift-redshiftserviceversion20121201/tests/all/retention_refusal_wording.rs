// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE this service refuses a retention period it does not admit, and a
//! batch snapshot request carrying more identifiers than the published limit,
//! with — end to end over the awsQuery wire.
//!
//! Every case drives a real HTTP request through the same `MultiServiceRouter`
//! the production router builds (the harness is shared with
//! [`crate::cluster_lifecycle`]), so each assertion covers the whole walk:
//! form-urlencoded deserialize -> handler -> XML serialize.
//!
//! The suite asserts the RULES rather than one recorded request, each over a
//! table spanning what it generalises over — the operation that carried the
//! value, the member it carried it in, and which bound the value broke:
//!
//! * a manual-snapshot retention period outside the admitted set (the
//!   "indefinitely" sentinel, or a day count inside the published range) is
//!   refused with one of two FIXED sentences, naming the bound it broke and
//!   echoing neither the value nor the member;
//! * an automated-snapshot retention period outside its published range is
//!   refused with the service's `InvalidParameterValue` code and a sentence
//!   naming the period and that range;
//! * a batch snapshot request longer than the published identifier limit is
//!   refused with a sentence naming how many identifiers it carried and the
//!   limit.
//!
//! The sentences are SPELLED OUT here rather than read off the crate under test,
//! so a case cannot pass by restating whatever the handler happened to build; the
//! first test checks the published bounds they name against the constants the
//! handlers are decided by, so the two cannot drift apart.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::{assert_refusal, Emulator, HARNESS_MASTER_PASSWORD};
use crate::modify_cluster_snapshot::seed_snapshot;

/// The cluster the rows that need one name.
const CLUSTER: &str = "wording-retention-host";

/// The `available`, `manual` snapshot the `ModifyClusterSnapshot` rows name.
const SNAPSHOT: &str = "wording-retention-snap";

/// The refusal for a manual retention period ABOVE the published maximum.
const MANUAL_ABOVE_THE_MAXIMUM: &str = "Retention period cannot exceed 3653 days.";

/// The refusal for a manual retention period at or below zero that is not the
/// "indefinitely" sentinel.
const MANUAL_BELOW_THE_MINIMUM: &str = "Retention period cannot be 0 or less than -1.";

/// The refusal for an automated retention period outside its published range,
/// which names the period the request carried.
fn automated_out_of_range(period: i32) -> String {
    format!("Invalid automated snapshot retention period: {period}. Retention period must be between 0 and 35.")
}

/// The refusal for a batch snapshot request carrying more identifiers than the
/// published limit, which names the number carried and the limit.
fn batch_over_the_limit(request: &str, supplied: usize) -> String {
    format!(
        "The supplied number of input identifiers [{supplied}] in {request} request exceeded the limit [100]."
    )
}

/// Which of the two manual-retention sentences a period must be refused with.
fn expected_manual_sentence(period: i32) -> &'static str {
    if period > 3653 {
        MANUAL_ABOVE_THE_MAXIMUM
    } else {
        MANUAL_BELOW_THE_MINIMUM
    }
}

/// An emulator holding [`CLUSTER`] and the `available` manual snapshot
/// [`SNAPSHOT`], with no clock-owed transition left to wait for: the snapshot is
/// written straight into the shared store the handlers read.
async fn seeded_emulator() -> Emulator {
    let emulator = Emulator::new();
    let created = emulator.create_minimal(CLUSTER).await;
    assert_eq!(
        created.status, 200,
        "case seed cluster {CLUSTER}: expected 200, got {} with body {}",
        created.status, created.body
    );
    seed_snapshot(
        &emulator,
        SNAPSHOT,
        state::SNAPSHOT_TYPE_MANUAL,
        0,
        state::MANUAL_RETENTION_INDEFINITE,
    );
    emulator
}

/// The published bounds the sentences of this suite name are the ones the
/// handlers decide by, so a bound that moves cannot leave a sentence behind.
#[test]
fn the_sentences_of_this_suite_name_the_published_bounds() {
    assert_eq!(
        (
            state::MANUAL_RETENTION_BOUNDS,
            state::MANUAL_RETENTION_INDEFINITE,
            state::AUTOMATED_RETENTION_BOUNDS,
            state::BATCH_SNAPSHOT_IDENTIFIER_LIMIT,
        ),
        ((1, 3653), -1, (0, 35), 100),
        "case the published bounds: the sentences this suite spells out name 1..3653 / -1 / \
         0..35 / 100, got {:?} / {:?} / {:?} / {:?}",
        state::MANUAL_RETENTION_BOUNDS,
        state::MANUAL_RETENTION_INDEFINITE,
        state::AUTOMATED_RETENTION_BOUNDS,
        state::BATCH_SNAPSHOT_IDENTIFIER_LIMIT,
    );
}

/// Every operation that takes a manual-snapshot retention period refuses one
/// outside the admitted set with the sentence for the bound it broke, whatever
/// member carried it.
#[tokio::test]
async fn a_manual_retention_period_outside_the_admitted_set_is_refused_with_its_own_sentence() {
    let emulator = seeded_emulator().await;

    // The rows differ along the BOUND the value breaks and how far past it the
    // value is: zero (neither a day count nor the sentinel), one past the
    // sentinel, far below it, one past the maximum, far past it, and the largest
    // value the member can carry at all.
    let periods: [i32; 6] = [0, -2, -1_000, 3654, 40_000, i32::MAX];

    for period in periods {
        let value = period.to_string();
        let expected = expected_manual_sentence(period);
        for (index, (operation, member)) in [
            ("CreateCluster", "ManualSnapshotRetentionPeriod"),
            ("ModifyCluster", "ManualSnapshotRetentionPeriod"),
            ("CreateClusterSnapshot", "ManualSnapshotRetentionPeriod"),
            ("ModifyClusterSnapshot", "ManualSnapshotRetentionPeriod"),
            ("BatchModifyClusterSnapshots", "ManualSnapshotRetentionPeriod"),
            ("DeleteCluster", "FinalClusterSnapshotRetentionPeriod"),
        ]
        .into_iter()
        .enumerate()
        {
            // A row that MINTS a resource names one no other row named, so no two
            // rows collide on an identifier; the rows that refuse before anything
            // is minted leave the store exactly as they found it either way.
            let minted = format!("wording-manual-{index}-{}", period.unsigned_abs());
            let mut params: Vec<(&str, &str)> = match operation {
                "CreateCluster" => vec![
                    ("ClusterIdentifier", minted.as_str()),
                    ("NodeType", "ra3.xlplus"),
                    ("MasterUsername", "admin"),
                    ("MasterUserPassword", HARNESS_MASTER_PASSWORD),
                ],
                "ModifyCluster" => vec![("ClusterIdentifier", CLUSTER)],
                "CreateClusterSnapshot" => vec![
                    ("SnapshotIdentifier", minted.as_str()),
                    ("ClusterIdentifier", CLUSTER),
                ],
                "ModifyClusterSnapshot" => vec![("SnapshotIdentifier", SNAPSHOT)],
                "BatchModifyClusterSnapshots" => {
                    vec![("SnapshotIdentifierList.String.1", SNAPSHOT)]
                }
                _ => vec![
                    ("ClusterIdentifier", CLUSTER),
                    ("SkipFinalClusterSnapshot", "false"),
                    ("FinalClusterSnapshotIdentifier", minted.as_str()),
                ],
            };
            params.push((member, value.as_str()));

            let case = format!("{operation} with {member}={period}");
            let answer = emulator.call(operation, &params).await;
            assert_refusal(&case, &answer, 400, "InvalidRetentionPeriodFault", expected);
        }
    }

    // The cluster and the snapshot the rows named are still there: not one
    // refusal changed anything.
    for (case, action, locator) in [
        (
            "the host cluster",
            "DescribeClusters",
            ("ClusterIdentifier", CLUSTER),
        ),
        (
            "the host snapshot",
            "DescribeClusterSnapshots",
            ("SnapshotIdentifier", SNAPSHOT),
        ),
    ] {
        let read = emulator.call(action, &[locator]).await;
        assert_eq!(
            read.status, 200,
            "case {case} survives every refusal: expected 200, got {} with body {}",
            read.status, read.body
        );
    }
}

/// An automated-snapshot retention period outside its published range is refused
/// with the service's `InvalidParameterValue` code and the sentence naming the
/// period and that range, while a period inside the range is applied.
#[tokio::test]
async fn an_automated_retention_period_outside_its_range_is_an_invalid_parameter_value() {
    let emulator = seeded_emulator().await;

    // The rows differ along which bound the value breaks and how far past it it
    // is, with both published bounds themselves as the accepted controls.
    let periods: [(i32, bool); 7] = [
        (0, true),
        (35, true),
        (-1, false),
        (-100, false),
        (36, false),
        (1_000, false),
        (i32::MAX, false),
    ];

    for (period, accepted) in periods {
        let value = period.to_string();
        for (index, operation) in ["CreateCluster", "ModifyCluster"].into_iter().enumerate() {
            let minted = format!("wording-auto-{index}-{}", period.unsigned_abs());
            let mut params: Vec<(&str, &str)> = if operation == "CreateCluster" {
                vec![
                    ("ClusterIdentifier", minted.as_str()),
                    ("NodeType", "ra3.xlplus"),
                    ("MasterUsername", "admin"),
                    ("MasterUserPassword", HARNESS_MASTER_PASSWORD),
                ]
            } else {
                vec![("ClusterIdentifier", CLUSTER)]
            };
            params.push(("AutomatedSnapshotRetentionPeriod", value.as_str()));

            let case = format!("{operation} with AutomatedSnapshotRetentionPeriod={period}");
            let answer = emulator.call(operation, &params).await;
            if accepted {
                assert_eq!(
                    answer.status, 200,
                    "case {case}: expected 200, got {} with body {}",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.text("AutomatedSnapshotRetentionPeriod").as_deref(),
                    Some(value.as_str()),
                    "case {case}: expected the period to be reported back, got {:?}",
                    answer.text("AutomatedSnapshotRetentionPeriod")
                );
            } else {
                assert_refusal(
                    &case,
                    &answer,
                    400,
                    "InvalidParameterValue",
                    &automated_out_of_range(period),
                );
            }
        }
    }
}

/// A batch snapshot request carrying more identifiers than the published limit is
/// refused with the sentence naming the number it carried and that limit, while a
/// request at the limit is served.
#[tokio::test]
async fn a_batch_request_past_the_published_limit_names_the_count_and_the_limit() {
    let emulator = Emulator::new();
    let limit = state::BATCH_SNAPSHOT_IDENTIFIER_LIMIT;

    // The rows differ along the LENGTH of the list — at the limit, one past it
    // and well past it — and along which batch operation carried it, each with
    // its own modelled limit fault and its own name in the sentence.
    for (operation, request, code, prefix) in [
        (
            "BatchDeleteClusterSnapshots",
            "batch delete",
            "BatchDeleteRequestSizeExceeded",
            "Identifiers.DeleteClusterSnapshotMessage",
        ),
        (
            "BatchModifyClusterSnapshots",
            "batch modify",
            "BatchModifyClusterSnapshotsLimitExceededFault",
            "SnapshotIdentifierList.String",
        ),
    ] {
        for supplied in [limit, limit + 1, limit + 7] {
            let params: Vec<(String, String)> = (0..supplied)
                .map(|position| {
                    let name = if operation == "BatchDeleteClusterSnapshots" {
                        format!("{prefix}.{}.SnapshotIdentifier", position + 1)
                    } else {
                        format!("{prefix}.{}", position + 1)
                    };
                    (name, format!("wording-filler-{position}"))
                })
                .collect();
            let borrowed: Vec<(&str, &str)> = params
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str()))
                .collect();

            let case = format!("{operation} with {supplied} identifiers");
            let answer = emulator.call(operation, &borrowed).await;
            if supplied <= limit {
                // At the limit the call is SERVED: every entry names a snapshot
                // this account holds none of, so each comes back as its own
                // per-entry failure rather than refusing the request.
                assert_eq!(
                    answer.status, 200,
                    "case {case}: expected 200, got {} with body {}",
                    answer.status, answer.body
                );
            } else {
                assert_refusal(
                    &case,
                    &answer,
                    400,
                    code,
                    &batch_over_the_limit(request, supplied),
                );
            }
        }
    }
}
