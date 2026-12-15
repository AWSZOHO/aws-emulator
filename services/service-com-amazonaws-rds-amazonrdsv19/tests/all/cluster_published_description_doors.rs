// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `Parameter$Description` — "Provides a description of the parameter" —
//! on the CLUSTER-level parameter catalogs, at every door that reports one of their rows.
//!
//! The rule under test: a cluster parameter's `Description` is the sentence that parameter's
//! own published catalog entry carries, reported BYTE FOR BYTE and belonging to the PARAMETER
//! rather than to the request — so the same string comes back from the family's cluster
//! engine-default report and from a DB CLUSTER parameter group of that family, whichever
//! release line of the engine is asked, whether the group reports the published value or a
//! value the caller set over it, and however the report is paged. A sentence reworded for one
//! door, or one carrying a neighbour entry's wording, is a `Parameter$Description` the service
//! never reports, which is what a console, a doc generator or a configuration-drift check
//! surfaces to a human.
//!
//! The sibling suite `published_parameter_descriptions` asserts the same rule at the DB
//! (instance) parameter doors; this one covers the CLUSTER doors, whose catalogs hold rows no
//! instance-level list publishes at all.
//!
//! The tables span what the rule generalises over rather than one request:
//!
//! * [`PUBLISHED_TEXT`] is one row per kind of cluster-level entry — the integration-role
//!   entries, whose published sentence names the integration, the service or the data each role
//!   is for and is therefore written per entry rather than from one template; the engine's own
//!   Amazon S3 statement role; a server setting whose sentence ends in a period; and the
//!   cluster rows of the PostgreSQL-compatible, graph and document engines, including a
//!   sentence written as a bare title — read from several families of each engine, and from
//!   entries no issue cited;
//! * every row is read at the family's engine-default door, at a group of that family reporting
//!   the published value, and at the same group once a caller has set a value over it;
//! * [`both_cluster_doors_agree_on_every_parameter_of_a_family`] widens the door comparison to
//!   EVERY parameter of each family rather than the named ones;
//! * [`the_published_sentence_is_not_a_function_of_the_page`] reads a whole catalog one small
//!   page at a time and holds every sentence to the one the single-page report carried.
//!
//! Every call goes over the wire through `db_instances::emulator`, as a real awsQuery form POST
//! carrying the SigV4 credential scope the router keys on, so every assertion reads the XML the
//! emulator itself produced.

use std::collections::BTreeMap;

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_rds_amazonrdsv19::state::{
    APPLY_METHOD_PENDING_REBOOT, PARAMETER_SOURCE_USER,
};

use crate::cluster_parameter_groups::{create_group, modify};
use crate::db_instances::{call, emulator, expect_ok, optional_text};
use crate::engine_default_parameters::{reported, Reported};

/// One published cluster-level sentence: the entry it belongs to, the family it is read from,
/// the text the API reports for it, and a value the entry admits so the same sentence can be
/// read back beside a value the CALLER set.
struct PublishedText {
    case: &'static str,
    family: &'static str,
    name: &'static str,
    description: &'static str,
    /// A value this parameter admits, written to a group of the family.
    value: &'static str,
}

/// The rows the rule is asserted over.
///
/// Source: the cluster-level parameter catalogs this front door publishes —
/// `service_com_amazonaws_rds_amazonrdsv19::ops` MySQL, PostgreSQL and Neptune cluster
/// catalogs and `service_common::rds_cluster_parameters::DOCDB_CLUSTER_PARAMETERS` — each
/// sentence as the API reports it, its punctuation and its missing trailing period included.
const PUBLISHED_TEXT: &[PublishedText] = &[
    PublishedText {
        case: "the role the engine uploads log data under, named for the data it uploads",
        family: "aurora-mysql5.7",
        name: "aws_default_logs_role",
        description: "Arn for the role used to upload data to CloudWatch Logs",
        value: "arn:aws:iam::123456789012:role/emu-logs-role",
    },
    PublishedText {
        case: "that same role entry read from the later release line",
        family: "aurora-mysql8.0",
        name: "aws_default_logs_role",
        description: "Arn for the role used to upload data to CloudWatch Logs",
        value: "arn:aws:iam::123456789012:role/emu-logs-role",
    },
    PublishedText {
        case: "the default role for the service the role reaches",
        family: "aurora-mysql8.0",
        name: "aws_default_s3_role",
        description: "Default IAM role ARN used to access AWS S3",
        value: "arn:aws:iam::123456789012:role/emu-s3-role",
    },
    PublishedText {
        case: "a machine-learning integration role, named for the integration",
        family: "aurora-mysql5.7",
        name: "aws_default_sagemaker_role",
        description: "Default IAM role ARN used for integration with AWS SageMaker",
        value: "arn:aws:iam::123456789012:role/emu-sagemaker-role",
    },
    PublishedText {
        case: "the second machine-learning integration role",
        family: "aurora-mysql8.0",
        name: "aws_default_comprehend_role",
        description: "Default IAM role ARN used for integration with AWS Comprehend",
        value: "arn:aws:iam::123456789012:role/emu-comprehend-role",
    },
    PublishedText {
        case: "the role the engine invokes a function under",
        family: "aurora-mysql5.7",
        name: "aws_default_lambda_role",
        description: "Default IAM role ARN used to access AWS Lambda Service",
        value: "arn:aws:iam::123456789012:role/emu-lambda-role",
    },
    PublishedText {
        case: "the engine's own Amazon S3 statement role",
        family: "aurora-mysql5.7",
        name: "aurora_select_into_s3_role",
        description: "IAM role ARN used to select data into AWS S3",
        value: "arn:aws:iam::123456789012:role/emu-select-into-s3",
    },
    PublishedText {
        case: "that same statement role read from the RDS for MySQL cluster family",
        family: "mysql8.0",
        name: "aurora_select_into_s3_role",
        description: "IAM role ARN used to select data into AWS S3",
        value: "arn:aws:iam::123456789012:role/emu-select-into-s3",
    },
    PublishedText {
        case: "a server setting whose sentence ends in a period",
        family: "aurora-mysql8.0",
        name: "binlog_format",
        description: "The format binary log events are written in; OFF disables binary \
                      logging.",
        value: "ROW",
    },
    PublishedText {
        case: "a cluster row of the PostgreSQL-compatible engine",
        family: "aurora-postgresql16",
        name: "rds.logical_replication",
        description: "Enables logical decoding.",
        value: "1",
    },
    PublishedText {
        case: "a graph-engine cluster row, with no trailing period",
        family: "neptune1.3",
        name: "neptune_streams",
        description: "Enable or disable Neptune Streams feature",
        value: "1",
    },
    PublishedText {
        case: "a graph-engine cluster row read from the later family",
        family: "neptune1.4",
        name: "neptune_streams_expiry_days",
        description: "The number of days the cluster keeps the change-log records of its \
                      graph.",
        value: "30",
    },
    PublishedText {
        case: "a document-engine cluster row published as a bare title",
        family: "docdb5.0",
        name: "tls",
        description: "TLS Settings",
        value: "disabled",
    },
];

/// The families whose two cluster doors are compared parameter by parameter: both release
/// lines of the MySQL-compatible engine, the RDS for MySQL cluster family, and one family of
/// each of the other cluster engines this front door serves.
const COMPARED_FAMILIES: [&str; 6] = [
    "aurora-mysql5.7",
    "aurora-mysql8.0",
    "mysql8.0",
    "aurora-postgresql16",
    "neptune1.3",
    "docdb5.0",
];

/// "Constraints: Minimum 20, maximum 100" — the largest page these reports admit. A
/// cluster-level catalog is longer than that for the families whose parameters are the
/// engine's own, so the readers below follow the `Marker` to the end of the report.
const WHOLE_PAGE: usize = 100;

/// The smallest page those same constraints admit, so a catalog is walked over several pages.
const SMALLEST_PAGE: &str = "20";

/// The whole cluster-level engine-default report of `family`, every page of it — read
/// through the one walker this test target owns
/// (`crate::engine_default_parameters::walk_parameter_report`).
async fn cluster_defaults(
    router: &MultiServiceRouter,
    case: &str,
    family: &str,
) -> Vec<Reported> {
    crate::engine_default_parameters::walk_parameter_report(
        router,
        case,
        "DescribeEngineDefaultClusterParameters",
        "DBParameterGroupFamily",
        family,
        WHOLE_PAGE,
    )
    .await
    .0
}

/// Every parameter a DB CLUSTER parameter group reports, optionally narrowed to one `Source`.
///
/// The `Source`-narrowed read is a page-sized window the walker above does not take a filter
/// for, so this one pages the group's listing itself.
async fn group_parameters(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    source: Option<&str>,
) -> Vec<Reported> {
    if source.is_none() {
        return crate::engine_default_parameters::walk_parameter_report(
            router,
            case,
            "DescribeDBClusterParameters",
            "DBClusterParameterGroupName",
            group,
            WHOLE_PAGE,
        )
        .await
        .0;
    }
    let mut rows: Vec<Reported> = Vec::new();
    let mut marker: Option<String> = None;
    loop {
        let mut params = vec![
            ("DBClusterParameterGroupName".to_string(), group.to_string()),
            ("MaxRecords".to_string(), WHOLE_PAGE.to_string()),
        ];
        if let Some(source) = source {
            params.push(("Source".to_string(), source.to_string()));
        }
        if let Some(token) = &marker {
            params.push(("Marker".to_string(), token.clone()));
        }
        let body = expect_ok(
            case,
            call(router, "DescribeDBClusterParameters", &params).await,
        );
        rows.extend(reported(&body));
        marker = optional_text(&body, "Marker");
        if marker.is_none() {
            return rows;
        }
    }
}

/// The row named `name` of `rows`, or a panic naming the list that lacks it.
fn row<'a>(case: &str, rows: &'a [Reported], name: &str) -> &'a Reported {
    rows.iter()
        .find(|reported| reported.name == name)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the report to carry {name}, got {:?}",
                rows.iter().map(|row| &row.name).collect::<Vec<_>>()
            )
        })
}

/// `name` -> `Description`, for every row of a report.
fn described(rows: &[Reported]) -> BTreeMap<String, Option<String>> {
    rows.iter()
        .map(|row| (row.name.clone(), row.description.clone()))
        .collect()
}

/// Each published cluster entry reports its own published sentence — at the family's
/// engine-default door, at a group of that family, and at that group once a caller has set a
/// value over the published one.
#[tokio::test]
async fn each_cluster_parameter_reports_its_published_sentence_at_every_door() {
    let router = emulator();

    for (index, published) in PUBLISHED_TEXT.iter().enumerate() {
        let case = format!(
            "{} ({} of {})",
            published.case, published.name, published.family
        );

        // 1. The family's own cluster-level engine-default report.
        let defaults = cluster_defaults(&router, &case, published.family).await;
        let at_family = row(&case, &defaults, published.name);
        assert_eq!(
            at_family.description.as_deref(),
            Some(published.description),
            "case {case:?}: expected the published sentence byte for byte, got {at_family:?}"
        );

        // 2. A group of that family, which describes its parameters from the same catalog.
        let group = format!("emu-cluster-text-{index}");
        create_group(&router, &case, &group, published.family).await;
        let listed = group_parameters(&router, &case, &group, None).await;
        let in_group = row(&case, &listed, published.name);
        assert_eq!(
            in_group.description.as_deref(),
            Some(published.description),
            "case {case:?}: a group reports its family's published sentence, got {in_group:?}"
        );

        // 3. The same group once the caller's own value stands in for the published one: a
        //    value replaces the VALUE and none of the published metadata.
        let (status, body) = modify(
            &router,
            &group,
            published.name,
            published.value,
            Some(APPLY_METHOD_PENDING_REBOOT),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the modify to be served, got {status} {body}"
        );
        let own = group_parameters(&router, &case, &group, Some(PARAMETER_SOURCE_USER)).await;
        let written = row(&case, &own, published.name);
        assert_eq!(
            (written.description.as_deref(), written.value.as_deref()),
            (Some(published.description), Some(published.value)),
            "case {case:?}: expected the published sentence beside the value the caller set, \
             got {written:?}"
        );
    }
}

/// For EVERY parameter of a cluster family — not only the named rows — the family's
/// cluster-level engine-default door and a group of that family report one and the same
/// `Description`, and every published entry carries a sentence except the named rows whose
/// published list carries none.
#[tokio::test]
async fn both_cluster_doors_agree_on_every_parameter_of_a_family() {
    let router = emulator();

    for (index, family) in COMPARED_FAMILIES.iter().enumerate() {
        let case = format!("family {family}");
        let group = format!("emu-cluster-doors-{index}");
        create_group(&router, &case, &group, family).await;

        let at_family = described(&cluster_defaults(&router, &case, family).await);
        let in_group = described(&group_parameters(&router, &case, &group, None).await);
        assert!(
            !at_family.is_empty(),
            "case {case:?}: this family publishes cluster-level defaults"
        );
        assert_eq!(
            at_family.keys().collect::<Vec<_>>(),
            in_group.keys().collect::<Vec<_>>(),
            "case {case:?}: a group inherits its family's whole published list"
        );
        for (name, sentence) in &at_family {
            // A row the published list carries no text for reports the empty sentence — the
            // NAMED exceptions the sibling suite pins
            // (`engine_default_parameters::NO_PUBLISHED_DESCRIPTION`) — and every other row
            // reports its own.
            if !crate::engine_default_parameters::NO_PUBLISHED_DESCRIPTION
                .contains(&name.as_str())
            {
                assert!(
                    sentence.as_ref().is_some_and(|text| !text.is_empty()),
                    "case {case:?}: {name} must report the catalog's own sentence, got \
                     {sentence:?}"
                );
            }
            let group_sentence = in_group.get(name).cloned().flatten();
            assert_eq!(
                group_sentence.as_deref(),
                sentence.as_deref(),
                "case {case:?}: {name} must read the same published sentence at both doors, \
                 got {sentence:?} at the family and {group_sentence:?} in the group"
            );
        }
    }
}

/// The sentence belongs to the parameter and not to the request: a catalog read one small page
/// at a time reports, for every entry, the sentence the single-page report carried.
#[tokio::test]
async fn the_published_sentence_is_not_a_function_of_the_page() {
    /// More pages than any cluster catalog this front door publishes can fill at the smallest
    /// page size the report admits, so a walk that does not end is a failure, not a hang.
    const PAGE_LIMIT: usize = 32;

    let router = emulator();

    for family in COMPARED_FAMILIES {
        let case = format!("the cluster defaults of {family}, paged");
        let whole = described(&cluster_defaults(&router, &case, family).await);

        let mut walked: BTreeMap<String, Option<String>> = BTreeMap::new();
        let mut marker: Option<String> = None;
        let mut ended = false;
        for _ in 0..PAGE_LIMIT {
            let mut params = vec![
                (
                    "DBParameterGroupFamily".to_string(),
                    family.to_string(),
                ),
                ("MaxRecords".to_string(), SMALLEST_PAGE.to_string()),
            ];
            if let Some(marker) = &marker {
                params.push(("Marker".to_string(), marker.clone()));
            }
            let body = expect_ok(
                &case,
                call(&router, "DescribeEngineDefaultClusterParameters", &params).await,
            );
            walked.extend(described(&reported(&body)));
            marker = optional_text(&body, "Marker");
            if marker.is_none() {
                ended = true;
                break;
            }
        }
        assert!(
            ended,
            "case {case:?}: the paged walk did not end within {PAGE_LIMIT} pages"
        );
        assert_eq!(
            walked, whole,
            "case {case:?}: paging reports the same entries under the same sentences"
        );
    }
}
