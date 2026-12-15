// SPDX-License-Identifier: CC0-1.0

//! The members every `LoggingStatus` of this service reports, end to end over the
//! awsQuery wire: `DeprecatedBucketPolicy`, and the configuration a stopped
//! delivery is still reported by.
//!
//! Three rules are asserted here, one per test:
//!
//! * EVERY logging status carries a `DeprecatedBucketPolicy`, and it is `false`
//!   exactly for a delivery to a destination that is authorized without any
//!   bucket policy — `cloudwatch`, `s3table`. A delivery to an Amazon S3 bucket
//!   rests on the policy ON that bucket, which is the superseded way to authorize
//!   the delivery of a cluster's audit logs, and so does a cluster whose delivery
//!   was never moved to one of those destinations — a cluster carrying no delivery
//!   at all among them — so each of those reports `true`. It is reported whether
//!   logging is on or off, so a client reading the member to decide whether it has
//!   a bucket policy to migrate can tell "nothing to migrate" from "not reported".
//!   Which POLICY admits an S3 delivery does not change the answer: the rows below
//!   deliver to buckets policed two different ways.
//! * `DisableLogging` stops what the request named and keeps the delivery's
//!   CONFIGURATION, so the status it answers with — and every later
//!   `DescribeLoggingStatus` — still names the destination and the log types that
//!   were in effect, with `LoggingEnabled` false.
//! * `EnableLogging` refuses a `LogExports` entry that is no log type a delivery
//!   to that destination exports, with the `InvalidParameterValue` such a request
//!   is refused with, and configures nothing; a log type it names several times
//!   is exported once.
//!
//! Amazon S3 is mounted beside Redshift on ONE engine, because the bucket an S3
//! delivery names is a resource of THAT service: every bucket here is created and
//! policed through its own API, and every logging record is read back through
//! Redshift's own `DescribeLoggingStatus`.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_audit_logging::{
    create_bucket, delivery_policy, serving_cluster, DOCUMENTED_ACTIONS,
};
use crate::cluster_db_revision_patch_revision::shapes_of;
use crate::cluster_lifecycle::{element_blocks, Answer, Emulator};

/// A bucket whose policy grants the delivery both documented permissions,
/// conditioned the way the Amazon Redshift Cluster Management Guide's published
/// audit-logging policy conditions them.
const CONDITIONED_BUCKET: &str = "redshift-reported-logs-conditioned";
/// A bucket whose policy grants put-object alone and conditions nothing — another
/// policy that admits the delivery, so a row can deliver to a bucket policed a
/// different way.
const UNCONDITIONED_BUCKET: &str = "redshift-reported-logs-unconditioned";

/// An emulator with Amazon S3 mounted and the two buckets above created and
/// policed.
async fn harness() -> Emulator {
    let emulator = Emulator::with_s3();
    create_bucket(
        &emulator,
        CONDITIONED_BUCKET,
        Some(delivery_policy(CONDITIONED_BUCKET, &DOCUMENTED_ACTIONS, true)),
    )
    .await;
    create_bucket(
        &emulator,
        UNCONDITIONED_BUCKET,
        Some(delivery_policy(UNCONDITIONED_BUCKET, &["s3:PutObject"], false)),
    )
    .await;
    emulator
}

/// `EnableLogging` for `cluster` with these members beside its identifier.
async fn enable_logging(emulator: &Emulator, cluster: &str, params: &[(&str, &str)]) -> Answer {
    let mut sent: Vec<(&str, &str)> = vec![("ClusterIdentifier", cluster)];
    sent.extend_from_slice(params);
    emulator.call("EnableLogging", &sent).await
}

/// `DescribeLoggingStatus` for `cluster`.
async fn logging_status(emulator: &Emulator, cluster: &str) -> Answer {
    emulator
        .call("DescribeLoggingStatus", &[("ClusterIdentifier", cluster)])
        .await
}

/// One row of the reported-member table: the delivery a cluster is configured
/// with, and what its logging status must then report for the member.
struct Row {
    case: &'static str,
    cluster: &'static str,
    /// The `EnableLogging` members beside `ClusterIdentifier`, or `None` for a
    /// cluster nobody configures logging on at all.
    enable: Option<&'static [(&'static str, &'static str)]>,
    /// Whether a `DisableLogging` naming no log type then stops the delivery.
    then_disabled: bool,
    /// `DeprecatedBucketPolicy`, as the answer spells the boolean.
    deprecated_bucket_policy: &'static str,
}

/// The rows differ along what the rule generalises over: which DESTINATION the
/// delivery is to, which policy admits an S3 delivery, whether the request names a
/// key prefix, whether the delivery was stopped again, and whether the cluster
/// carries a delivery at all.
const ROWS: &[Row] = &[
    Row {
        case: "an S3 delivery to a bucket policed the way the guide's policy is",
        cluster: "reported-logs-conditioned",
        enable: Some(&[("BucketName", CONDITIONED_BUCKET)]),
        then_disabled: false,
        deprecated_bucket_policy: "true",
    },
    Row {
        case: "an S3 delivery to a bucket policed another way, under a key prefix",
        cluster: "reported-logs-unconditioned",
        enable: Some(&[
            ("BucketName", UNCONDITIONED_BUCKET),
            ("S3KeyPrefix", "audit/redshift/"),
        ]),
        then_disabled: false,
        deprecated_bucket_policy: "true",
    },
    Row {
        case: "an S3 delivery that was stopped again, which still has that bucket policy",
        cluster: "reported-logs-stopped-s3",
        enable: Some(&[("BucketName", CONDITIONED_BUCKET)]),
        then_disabled: true,
        deprecated_bucket_policy: "true",
    },
    Row {
        case: "a CloudWatch delivery, which is authorized without a bucket policy",
        cluster: "reported-logs-cloudwatch",
        enable: Some(&[
            ("LogDestinationType", state::LOG_DESTINATION_CLOUDWATCH),
            ("LogExports.member.1", "userlog"),
        ]),
        then_disabled: false,
        deprecated_bucket_policy: "false",
    },
    Row {
        case: "an S3 Tables delivery, which is authorized without one either",
        cluster: "reported-logs-s3table",
        enable: Some(&[
            ("LogDestinationType", state::LOG_DESTINATION_S3_TABLE),
            ("LogExports.member.1", "stl_query"),
        ]),
        then_disabled: false,
        deprecated_bucket_policy: "false",
    },
    Row {
        case: "a cluster nobody configured logging on",
        cluster: "reported-logs-unconfigured",
        enable: None,
        then_disabled: false,
        deprecated_bucket_policy: "true",
    },
];

#[tokio::test]
async fn every_logging_status_reports_whether_the_delivery_rests_on_a_bucket_policy() {
    let emulator = harness().await;

    for row in ROWS {
        serving_cluster(&emulator, row.case, row.cluster).await;
        if let Some(params) = row.enable {
            let answered = enable_logging(&emulator, row.cluster, params).await;
            assert_eq!(
                answered.status, 200,
                "case {:?}: expected HTTP 200 from EnableLogging, got {} with body {}",
                row.case, answered.status, answered.body
            );
            // The write reports it, so a client that only enables logging already
            // knows whether the delivery it configured has a bucket policy behind
            // it.
            assert_eq!(
                answered.text("DeprecatedBucketPolicy").as_deref(),
                Some(row.deprecated_bucket_policy),
                "case {:?}: expected DeprecatedBucketPolicy={:?} on the EnableLogging answer, \
                 got {:?} in body {}",
                row.case,
                row.deprecated_bucket_policy,
                answered.text("DeprecatedBucketPolicy"),
                answered.body
            );
        }
        if row.then_disabled {
            let stopped = emulator
                .call("DisableLogging", &[("ClusterIdentifier", row.cluster)])
                .await;
            assert_eq!(
                (
                    stopped.status,
                    stopped.text("DeprecatedBucketPolicy").as_deref(),
                ),
                (200, Some(row.deprecated_bucket_policy)),
                "case {:?}: expected the DisableLogging answer to report it too, got {} with \
                 body {}",
                row.case,
                stopped.status,
                stopped.body
            );
        }

        let read = logging_status(&emulator, row.cluster).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected HTTP 200 from DescribeLoggingStatus, got {} with body {}",
            row.case, read.status, read.body
        );
        assert_eq!(
            read.text("DeprecatedBucketPolicy").as_deref(),
            Some(row.deprecated_bucket_policy),
            "case {:?}: expected DeprecatedBucketPolicy={:?} on the read-back status, got {:?} \
             in body {}",
            row.case,
            row.deprecated_bucket_policy,
            read.text("DeprecatedBucketPolicy"),
            read.body
        );
    }
}

#[tokio::test]
async fn a_stopped_delivery_is_still_reported_by_the_configuration_it_was_stopped_with() {
    let emulator = harness().await;
    let cluster = "reported-logs-stopped";
    serving_cluster(&emulator, "the stopped delivery", cluster).await;

    let enabled = enable_logging(
        &emulator,
        cluster,
        &[
            ("LogDestinationType", state::LOG_DESTINATION_CLOUDWATCH),
            ("LogExports.member.1", "connectionlog"),
            ("LogExports.member.2", "userlog"),
        ],
    )
    .await;
    assert_eq!(
        enabled.status, 200,
        "case the stopped delivery: expected HTTP 200 from EnableLogging, got {} with body {}",
        enabled.status, enabled.body
    );

    // A request naming no log type stops the delivery itself. What it answers
    // with, and what every later read answers with, is the delivery that was
    // stopped — with logging off.
    let stopped = emulator
        .call("DisableLogging", &[("ClusterIdentifier", cluster)])
        .await;
    let read_back = logging_status(&emulator, cluster).await;
    for (source, answer) in [
        ("the DisableLogging answer", &stopped),
        ("the read-back status", &read_back),
    ] {
        assert_eq!(
            answer.status, 200,
            "case the stopped delivery: expected HTTP 200 from {source}, got {} with body {}",
            answer.status, answer.body
        );
        for (member, expected) in [
            ("LoggingEnabled", "false"),
            ("LogDestinationType", state::LOG_DESTINATION_CLOUDWATCH),
            ("DeprecatedBucketPolicy", "false"),
        ] {
            assert_eq!(
                answer.text(member).as_deref(),
                Some(expected),
                "case the stopped delivery: expected {member}={expected:?} on {source}, got \
                 {:?} in body {}",
                answer.text(member),
                answer.body
            );
        }
        assert_eq!(
            element_blocks(&answer.body, "member"),
            vec!["connectionlog".to_string(), "userlog".to_string()],
            "case the stopped delivery: expected the log types that were in effect on \
             {source}, got body {}",
            answer.body
        );
    }

    // Stopping ONE log type of a delivery that is on leaves the rest exporting,
    // which is the other half of the same rule: what is stopped is what the
    // request named.
    let re_enabled = enable_logging(
        &emulator,
        cluster,
        &[
            ("LogDestinationType", state::LOG_DESTINATION_CLOUDWATCH),
            ("LogExports.member.1", "connectionlog"),
            ("LogExports.member.2", "userlog"),
        ],
    )
    .await;
    assert_eq!(
        re_enabled.status, 200,
        "case one log type is stopped: expected HTTP 200 from EnableLogging, got {} with body {}",
        re_enabled.status, re_enabled.body
    );
    let narrowed = emulator
        .call(
            "DisableLogging",
            &[
                ("ClusterIdentifier", cluster),
                ("LogExports.member.1", "connectionlog"),
            ],
        )
        .await;
    assert_eq!(
        (
            narrowed.status,
            narrowed.text("LoggingEnabled").as_deref(),
            element_blocks(&narrowed.body, "member"),
        ),
        (200, Some("true"), vec!["userlog".to_string()]),
        "case one log type is stopped: expected the delivery still on with the remaining log \
         type, got body {}",
        narrowed.body
    );
}

/// One row of the log-export table: the delivery a request asks for, and the
/// entry it must be refused for (`None` where every entry is a log type that
/// delivery exports).
struct ExportRow {
    case: &'static str,
    cluster: &'static str,
    params: &'static [(&'static str, &'static str)],
    refused_for: Option<&'static str>,
}

/// The rows differ along what the rule generalises over: which destination the
/// delivery is to, where in the list the value that is no log type sits, how it
/// differs from a published one (a log type of another service, a value the
/// member's documentation reserves for system tables, and a published type in the
/// wrong case), and the `s3table` destination, whose values are "the names of the
/// system tables to publish" rather than entries of a published set
/// (`smithy_query(query="doc", shape="EnableLoggingMessage",
/// member="LogExports")`).
const EXPORT_ROWS: &[ExportRow] = &[
    ExportRow {
        case: "a CloudWatch delivery exporting every published log type",
        cluster: "log-export-published",
        params: &[
            ("LogDestinationType", state::LOG_DESTINATION_CLOUDWATCH),
            ("LogExports.member.1", "connectionlog"),
            ("LogExports.member.2", "useractivitylog"),
            ("LogExports.member.3", "userlog"),
        ],
        refused_for: None,
    },
    ExportRow {
        case: "a CloudWatch delivery exporting nothing at all",
        cluster: "log-export-none",
        params: &[("LogDestinationType", state::LOG_DESTINATION_CLOUDWATCH)],
        refused_for: None,
    },
    ExportRow {
        case: "a CloudWatch delivery naming a log type no Redshift delivery exports",
        cluster: "log-export-querylog",
        params: &[
            ("LogDestinationType", state::LOG_DESTINATION_CLOUDWATCH),
            ("LogExports.member.1", "querylog"),
        ],
        refused_for: Some("querylog"),
    },
    ExportRow {
        case: "an S3 delivery naming a published log type and then one that is none",
        cluster: "log-export-s3-second",
        params: &[
            ("BucketName", CONDITIONED_BUCKET),
            ("LogExports.member.1", "connectionlog"),
            ("LogExports.member.2", "auditlog"),
        ],
        refused_for: Some("auditlog"),
    },
    ExportRow {
        case: "a CloudWatch delivery naming the value reserved for system tables",
        cluster: "log-export-all",
        params: &[
            ("LogDestinationType", state::LOG_DESTINATION_CLOUDWATCH),
            ("LogExports.member.1", "all"),
        ],
        refused_for: Some("all"),
    },
    ExportRow {
        case: "a CloudWatch delivery naming a published log type in the wrong case",
        cluster: "log-export-case",
        params: &[
            ("LogDestinationType", state::LOG_DESTINATION_CLOUDWATCH),
            ("LogExports.member.1", "UserLog"),
        ],
        refused_for: Some("UserLog"),
    },
    ExportRow {
        case: "an S3 Tables delivery publishing system tables, which are named by the database",
        cluster: "log-export-s3table",
        params: &[
            ("LogDestinationType", state::LOG_DESTINATION_S3_TABLE),
            ("LogExports.member.1", "stl_query"),
            ("LogExports.member.2", "svl_statementtext"),
        ],
        refused_for: None,
    },
];

#[tokio::test]
async fn a_log_export_that_is_no_log_type_of_the_delivery_is_refused() {
    let emulator = harness().await;

    for row in EXPORT_ROWS {
        serving_cluster(&emulator, row.case, row.cluster).await;
        let answered = enable_logging(&emulator, row.cluster, row.params).await;

        let Some(refused_for) = row.refused_for else {
            assert_eq!(
                answered.status, 200,
                "case {:?}: expected HTTP 200 from EnableLogging, got {} with body {}",
                row.case, answered.status, answered.body
            );
            continue;
        };

        assert_eq!(
            (answered.status, answered.error_code().as_deref()),
            (400, Some("InvalidParameterValue")),
            "case {:?}: expected 400 InvalidParameterValue, got {} / {:?} with body {}",
            row.case,
            answered.status,
            answered.error_code(),
            answered.body
        );
        assert_eq!(
            answered.text("Message").as_deref(),
            Some(format!("Log export '{refused_for}' is not valid.").as_str()),
            "case {:?}: expected the refusal to name the entry the request carried, got {:?}",
            row.case,
            answered.text("Message")
        );
        // A refused request configures nothing: the cluster still reports the
        // record a cluster nobody enabled logging on carries.
        let read = logging_status(&emulator, row.cluster).await;
        assert_eq!(
            (
                read.status,
                read.text("LoggingEnabled").as_deref(),
                read.text("LogDestinationType"),
            ),
            (200, Some("false"), None),
            "case {:?}: expected a refused request to leave logging off, got body {}",
            row.case,
            read.body
        );
    }
}

/// A delivery exports a log type or it does not, so a request naming one several
/// times configures the delivery that exports it ONCE — which is also what bounds
/// the record an `s3` or `cloudwatch` delivery leaves to the published log types.
#[tokio::test]
async fn a_log_type_a_request_names_several_times_is_exported_once() {
    let emulator = harness().await;

    // The rows differ along how the repetition is written: a type named twice in
    // a row, two types each named twice out of order, and every published type
    // with one of them repeated.
    let rows: [(&str, &str, &[&str], &[&str]); 3] = [
        (
            "one log type named twice",
            "log-export-repeated-one",
            &["connectionlog", "connectionlog"],
            &["connectionlog"],
        ),
        (
            "two log types each named twice, interleaved",
            "log-export-repeated-two",
            &["userlog", "connectionlog", "userlog", "connectionlog"],
            &["userlog", "connectionlog"],
        ),
        (
            "every published log type, one of them repeated",
            "log-export-repeated-all",
            &[
                "connectionlog",
                "useractivitylog",
                "userlog",
                "useractivitylog",
            ],
            &["connectionlog", "useractivitylog", "userlog"],
        ),
    ];

    for (case, cluster, requested, expected) in rows {
        serving_cluster(&emulator, case, cluster).await;
        let mut params: Vec<(&str, &str)> =
            vec![("LogDestinationType", state::LOG_DESTINATION_CLOUDWATCH)];
        let members: Vec<(String, String)> = requested
            .iter()
            .enumerate()
            .map(|(index, log_type)| {
                (
                    format!("LogExports.member.{}", index + 1),
                    (*log_type).to_string(),
                )
            })
            .collect();
        params.extend(
            members
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str())),
        );
        let answered = enable_logging(&emulator, cluster, &params).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected HTTP 200 from EnableLogging, got {} with body {}",
            answered.status, answered.body
        );
        let exported: Vec<String> = expected.iter().map(|it| (*it).to_string()).collect();
        for (source, answer) in [
            ("the EnableLogging answer", &answered),
            (
                "the read-back status",
                &logging_status(&emulator, cluster).await,
            ),
        ] {
            assert_eq!(
                element_blocks(&answer.body, "member"),
                exported,
                "case {case:?}: expected the exported log types {exported:?} on {source}, got \
                 body {}",
                answer.body
            );
        }
    }
}

/// The overlay model restates the snapshot's `LoggingStatus` exactly, and differs
/// from it by exactly the one member AWS answers with and the snapshot does not
/// declare.
///
/// This is the guard on the overlay (see `smithy-model/LOCAL-ADDITIONS.md`): a
/// snapshot refreshed with that member, with a member the overlay does not
/// restate, or with a changed target, fails here — and the local declaration
/// should then give way to the modelled shape.
#[test]
fn the_overlay_restates_the_snapshots_logging_status_shape() {
    let snapshot =
        shapes_of("smithy-model/com-amazonaws-redshift-redshiftserviceversion20121201.json");
    let overlay = shapes_of("smithy-model/local-additions.json");

    let members_of = |shapes: &serde_json::Map<String, serde_json::Value>| {
        shapes["com.amazonaws.redshift#LoggingStatus"]["members"]
            .as_object()
            .expect("LoggingStatus declares members")
            .clone()
    };
    let snapshot_members = members_of(&snapshot);
    let overlay_members = members_of(&overlay);

    // Every member the snapshot declares is restated, at the SAME target: the
    // overlay generates the three types this crate reports a logging status
    // through, so a member it dropped would leave the wire a member short.
    for (name, declared) in &snapshot_members {
        let restated = overlay_members.get(name).unwrap_or_else(|| {
            panic!("case {name}: the overlay must restate every member the snapshot declares")
        });
        assert_eq!(
            restated["target"], declared["target"],
            "case {name}: expected the overlay to target the shape the snapshot targets, got \
             {:?} against {:?}",
            restated["target"], declared["target"]
        );
    }

    // And it adds exactly one.
    let added: Vec<&String> = overlay_members
        .keys()
        .filter(|name| !snapshot_members.contains_key(*name))
        .collect();
    assert_eq!(
        added,
        vec!["DeprecatedBucketPolicy"],
        "case the overlay's own members: expected exactly the member AWS answers with and the \
         snapshot omits, got {added:?}"
    );
}
