// SPDX-License-Identifier: CC0-1.0

//! What a REFUSED `EnableLogging` leaves behind, end to end over the awsQuery
//! wire: nothing at all.
//!
//! The RULE under test: audit logging is turned on only on a cluster that is
//! serving, so `EnableLogging` against a cluster the service is still working on
//! is refused with `InvalidClusterState` (HTTP 400) carrying that change's own
//! fixed sentence — and, being refused, it configures nothing: the cluster's
//! logging status still reports `LoggingEnabled` false with no destination and no
//! exported log type, and no log group backs a delivery that was never accepted.
//! The same request is then taken once the cluster is serving, so what was
//! refused was the state and not the request.
//!
//! `InvalidClusterStateFault` is one of the faults the operation declares
//! (`smithy_query(query="operation", operation="EnableLogging")`), with the
//! awsQuery code `InvalidClusterState` and HTTP 400.
//!
//! The rows differ along what the rule generalises over: which state the cluster
//! is in while the change is asked for (still being provisioned, already
//! restarting, compute suspended), which destination the delivery names (none at
//! all, `cloudwatch`, `s3table`) and which log types it exports (none, one, two,
//! one named twice). The sentence itself is pinned by
//! [`crate::logging_state_gate_wording`]; what this suite adds is the state the
//! refusal leaves the cluster in.
//!
//! Amazon CloudWatch Logs is mounted beside Redshift on ONE engine (the shared
//! harness), so "no log group was created" is read back through THAT service's
//! own `DescribeLogGroups` — the read [`crate::cluster_cloudwatch_log_groups`]
//! owns, and a cluster is brought to serving through the one
//! [`crate::cluster_audit_logging`] owns, rather than through a second copy of
//! either. No Amazon S3 is mounted, which establishes nothing about any bucket
//! and so refuses nothing — the state gate is reached before a bucket is
//! resolved at all, which is itself part of what a row naming a bucket asserts.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_audit_logging::serving_cluster;
use crate::cluster_cloudwatch_log_groups::held_log_groups;
use crate::cluster_lifecycle::{element_blocks, Answer, Emulator};

/// The sentence `EnableLogging` refuses a cluster that is not serving with,
/// spelled out here rather than read off the crate under test.
const REFUSAL: &str = "Logging cannot be enabled at this time. Please try again later.";

/// The bucket a row delivering to Amazon S3 names. No Amazon S3 is mounted, so
/// nothing is established about it — and the state gate is reached first anyway.
const BUCKET: &str = "redshift-logging-refusal-bucket";

/// Which state, by the work the service is doing on the cluster, a row asks its
/// change in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Transient {
    /// A cluster the service is still bringing up.
    Provisioning,
    /// A cluster the service is already restarting.
    Restarting,
    /// A cluster whose compute is suspended.
    Suspended,
}

/// One row: the cluster, the state it is in, and the delivery the request asks
/// for.
struct Row {
    case: &'static str,
    cluster: &'static str,
    transient: Transient,
    /// `LogDestinationType`, or `None` for a request that names none — which
    /// asks for the destination `BucketName` describes.
    destination: Option<&'static str>,
    /// The `LogExports` entries the row lists, in order.
    log_exports: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "a cluster still being provisioned, one log type to CloudWatch Logs",
        cluster: "logging-refusal-provisioning",
        transient: Transient::Provisioning,
        destination: Some(state::LOG_DESTINATION_CLOUDWATCH),
        log_exports: &["connectionlog"],
    },
    Row {
        case: "a cluster still being provisioned, a delivery naming no destination",
        cluster: "logging-refusal-provisioning-s3",
        transient: Transient::Provisioning,
        destination: None,
        log_exports: &[],
    },
    Row {
        case: "a cluster the service is already restarting, two log types to CloudWatch Logs",
        cluster: "logging-refusal-restarting",
        transient: Transient::Restarting,
        destination: Some(state::LOG_DESTINATION_CLOUDWATCH),
        log_exports: &["userlog", "useractivitylog"],
    },
    Row {
        case: "a cluster whose compute is suspended, system tables to S3 Tables",
        cluster: "logging-refusal-suspended",
        transient: Transient::Suspended,
        destination: Some(state::LOG_DESTINATION_S3_TABLE),
        log_exports: &["all"],
    },
    Row {
        case: "a cluster still being provisioned, one log type named twice",
        cluster: "logging-refusal-repeated-type",
        transient: Transient::Provisioning,
        destination: Some(state::LOG_DESTINATION_CLOUDWATCH),
        log_exports: &["userlog", "userlog"],
    },
];

/// The destination a row's delivery is to, which is Amazon S3 for a request that
/// names none: that is the destination `BucketName` and `S3KeyPrefix` describe.
fn destination_of(row: &Row) -> &'static str {
    row.destination.unwrap_or(state::LOG_DESTINATION_S3)
}

/// `EnableLogging` for one row, exactly as the row words it.
async fn enable_logging(emulator: &Emulator, row: &Row) -> Answer {
    let exports: Vec<(String, String)> = row
        .log_exports
        .iter()
        .enumerate()
        .map(|(index, log_type)| {
            (
                format!("LogExports.member.{}", index + 1),
                (*log_type).to_string(),
            )
        })
        .collect();
    let mut params: Vec<(&str, &str)> = vec![("ClusterIdentifier", row.cluster)];
    if let Some(destination) = row.destination {
        params.push(("LogDestinationType", destination));
    }
    if destination_of(row) == state::LOG_DESTINATION_S3 {
        params.push(("BucketName", BUCKET));
    }
    params.extend(
        exports
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
    );
    emulator.call("EnableLogging", &params).await
}

/// `DescribeLoggingStatus` for one cluster, asserted to be answered at all.
async fn logging_status(emulator: &Emulator, case: &str, cluster: &str) -> Answer {
    let read = emulator
        .call("DescribeLoggingStatus", &[("ClusterIdentifier", cluster)])
        .await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: expected HTTP 200 from DescribeLoggingStatus, got {} with body {}",
        read.status, read.body
    );
    read
}

/// The log types one row's accepted delivery exports: each distinct value once,
/// in the order the row first names it.
fn exported_log_types(row: &Row) -> Vec<String> {
    let mut exported: Vec<String> = Vec::new();
    for log_type in row.log_exports {
        if !exported.iter().any(|held| held == log_type) {
            exported.push((*log_type).to_string());
        }
    }
    exported
}

/// Create one cluster and assert the create itself was taken.
async fn create(emulator: &Emulator, case: &str, cluster: &str) {
    let created = emulator.create_minimal(cluster).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected HTTP 200 from CreateCluster {cluster}, got {} with body {}",
        created.status, created.body
    );
}

/// Read one cluster until it reports itself serving — the CONDITION the case
/// waits on, the provisioning span having been crossed by moving this emulator's
/// own clock rather than by waiting for it.
async fn await_serving(emulator: &Emulator, case: &str, cluster: &str) {
    emulator
        .poll_until(
            case,
            "DescribeClusters",
            &[("ClusterIdentifier", cluster)],
            |answer| answer.text("ClusterStatus").as_deref() == Some(state::STATUS_AVAILABLE),
        )
        .await;
}

#[tokio::test]
async fn a_refused_enable_logging_leaves_the_cluster_with_logging_off() {
    let emulator = Emulator::with_logs();

    // The clusters whose rows need them in a state reached THROUGH `available`
    // are brought there first, while the clock may still run.
    for row in ROWS {
        match row.transient {
            Transient::Suspended => {
                serving_cluster(&emulator, row.case, row.cluster).await;
                let paused = emulator
                    .call("PauseCluster", &[("ClusterIdentifier", row.cluster)])
                    .await;
                assert_eq!(
                    paused.status, 200,
                    "case {:?}: expected the pause to be accepted, got {} with body {}",
                    row.case, paused.status, paused.body
                );
                emulator.advance_clock(state::PROVISIONING_SPAN);
            }
            Transient::Restarting => serving_cluster(&emulator, row.case, row.cluster).await,
            Transient::Provisioning => {}
        }
    }

    // From here the clock is STOPPED, so no transient state can fall due while
    // the table runs — whatever the host is doing.
    emulator.stop_clock();
    for row in ROWS {
        match row.transient {
            Transient::Restarting => {
                let restarting = emulator
                    .call("RebootCluster", &[("ClusterIdentifier", row.cluster)])
                    .await;
                assert_eq!(
                    restarting.status, 200,
                    "case {:?}: expected the restart to be accepted, got {} with body {}",
                    row.case, restarting.status, restarting.body
                );
            }
            Transient::Provisioning => create(&emulator, row.case, row.cluster).await,
            Transient::Suspended => {}
        }
    }

    for row in ROWS {
        let case = row.case;
        let refused = enable_logging(&emulator, row).await;
        assert_eq!(
            (refused.status, refused.error_code().as_deref()),
            (400, Some("InvalidClusterState")),
            "case {case:?}: expected 400 InvalidClusterState from EnableLogging, got {} / {:?} \
             with body {}",
            refused.status,
            refused.error_code(),
            refused.body
        );
        assert_eq!(
            refused.text("Message").as_deref(),
            Some(REFUSAL),
            "case {case:?}: expected the message {REFUSAL:?}, got {:?} with body {}",
            refused.text("Message"),
            refused.body
        );
        // The refusal answers with no logging status at all, so a client cannot
        // read a configuration off it.
        assert_eq!(
            refused.text("LoggingEnabled"),
            None,
            "case {case:?}: expected the refusal to report no logging status, got body {}",
            refused.body
        );

        // And the cluster still carries the record a cluster nobody enabled
        // logging on carries: logging off, no destination, no exported log type.
        let read = logging_status(&emulator, case, row.cluster).await;
        assert_eq!(
            (
                read.text("LoggingEnabled").as_deref(),
                read.text("LogDestinationType"),
                read.text("BucketName"),
                element_blocks(&read.body, "member"),
            ),
            (Some("false"), None, None, Vec::new()),
            "case {case:?}: expected a refused EnableLogging to leave logging off and nothing \
             configured, got body {}",
            read.body
        );

        // Nothing backs a delivery that was never accepted either.
        let held = held_log_groups(&emulator, case, row.cluster).await;
        assert!(
            held.is_empty(),
            "case {case:?}: expected no log group under the cluster's prefix, got {held:?}"
        );
    }

    // The other half of the rule: the SAME request is taken once the cluster is
    // serving, so what was refused was the state and not the request.
    emulator.advance_clock(state::PROVISIONING_SPAN);
    for row in ROWS {
        if row.transient == Transient::Suspended {
            let resumed = emulator
                .call("ResumeCluster", &[("ClusterIdentifier", row.cluster)])
                .await;
            assert_eq!(
                resumed.status, 200,
                "case {:?}: expected the resume to be accepted, got {} with body {}",
                row.case, resumed.status, resumed.body
            );
        }
    }
    emulator.advance_clock(state::PROVISIONING_SPAN);

    for row in ROWS {
        let case = row.case;
        await_serving(&emulator, case, row.cluster).await;
        let accepted = enable_logging(&emulator, row).await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: expected HTTP 200 from the same EnableLogging once the cluster is \
             serving, got {} with body {}",
            accepted.status, accepted.body
        );

        let exported = exported_log_types(row);
        let destination = destination_of(row);
        for (source, answer) in [
            ("the EnableLogging answer", &accepted),
            (
                "the read-back status",
                &logging_status(&emulator, case, row.cluster).await,
            ),
        ] {
            assert_eq!(
                (
                    answer.text("LoggingEnabled").as_deref(),
                    answer.text("LogDestinationType").as_deref(),
                    element_blocks(&answer.body, "member"),
                ),
                (Some("true"), Some(destination), exported.clone()),
                "case {case:?}: expected {source} to report the delivery to {destination:?} \
                 exporting {exported:?}, got body {}",
                answer.body
            );
        }

        // A CloudWatch delivery is backed by one log group per exported log type,
        // which is what the refusal left uncreated above.
        if destination == state::LOG_DESTINATION_CLOUDWATCH {
            let mut expected: Vec<String> = exported
                .iter()
                .map(|log_type| state::cloudwatch_log_group(row.cluster, log_type))
                .collect();
            expected.sort();
            let held = held_log_groups(&emulator, case, row.cluster).await;
            assert_eq!(
                held, expected,
                "case {case:?}: expected the accepted delivery to be backed by {expected:?}, got \
                 {held:?}"
            );
        } else {
            let held = held_log_groups(&emulator, case, row.cluster).await;
            assert!(
                held.is_empty(),
                "case {case:?}: expected a delivery to {destination:?} to be backed by no log \
                 group, got {held:?}"
            );
        }
    }
}
