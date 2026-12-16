// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH cluster parameters a MySQL-compatible DB CLUSTER parameter group
//! family publishes, and for the published record of each: the rows
//! `DescribeEngineDefaultClusterParameters` projects into `EngineDefaults.Parameters`.
//!
//! The rules under test, each asserted over a TABLE spanning the kinds of row the published
//! list holds rather than over one of them:
//!
//! 1. A published row carries the engine catalog's OWN text and columns: `Description` is that
//!    catalog's sentence byte for byte, and `DataType`, `AllowedValues`, `ParameterValue` and
//!    `MinimumEngineVersion` are its own columns, the same answer whichever family of the
//!    engine is asked for.
//! 2. The CLUSTER list of such a family is the engine's WHOLE published parameter set: the
//!    settings settled for the cluster as a whole, together with the per-instance settings the
//!    cluster supplies the DB instances in it — each under the ONE published record its own
//!    catalog entry carries, whichever level reports it. A setting this front door publishes no
//!    record for at either level is in no list at all.
//! 3. `Parameter$SupportedEngineModes` is "the valid DB engine modes" of the PARAMETER: a row
//!    configuring the DB instances a cluster runs itself publishes the provisioned mode alone,
//!    while a row configuring a facility an Aurora Serverless v1 cluster also runs publishes
//!    that mode beside it.
//! 4. A name the cluster list publishes is a parameter a caller may set on a DB cluster
//!    parameter group of that family, which reads back as that group's own setting: the
//!    published catalog and the engine's settings namespace agree about what exists.
//!
//! Every call goes over the wire through `db_instances::emulator`, as a real awsQuery form POST
//! carrying the SigV4 credential scope the router keys on, and the assertions read the XML the
//! emulator answers with.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_rds_amazonrdsv19::state::APPLY_TYPE_DYNAMIC;

use crate::db_instances::{call, emulator, expect_ok, subtrees, text, texts};
use crate::engine_default_parameters::{reported, Reported};

/// The cluster-level engine-default report.
const CLUSTER_DEFAULTS: &str = "DescribeEngineDefaultClusterParameters";

/// The per-instance engine-default report of the same family.
const INSTANCE_DEFAULTS: &str = "DescribeEngineDefaultParameters";

/// One published row this suite holds the cluster-level report to.
struct Row {
    /// The case, naming what kind of row it is.
    case: &'static str,
    /// The DB cluster parameter group family the row is read from.
    family: &'static str,
    /// `ParameterName`.
    name: &'static str,
    /// `Description`, the published sentence carried byte for byte.
    description: &'static str,
    /// `DataType`.
    data_type: &'static str,
    /// `AllowedValues`, or `None` where the engine bounds the value by nothing.
    allowed_values: Option<&'static str>,
    /// `ParameterValue`, or `None` where the engine publishes no default of its own.
    value: Option<&'static str>,
    /// `MinimumEngineVersion`, or `None` for a row the engine has carried all along.
    minimum_engine_version: Option<&'static str>,
}

/// The whole published list of `family`, every page of it, asserted to answer 200 — read
/// through the one walker this test target owns
/// (`engine_default_parameters::walk_parameter_report`).
async fn cluster_list(router: &MultiServiceRouter, case: &str, family: &str) -> Vec<Reported> {
    crate::engine_default_parameters::walk_parameter_report(
        router,
        case,
        CLUSTER_DEFAULTS,
        "DBParameterGroupFamily",
        family,
        // The largest page the operation admits ("Constraints: Minimum 20, maximum 100").
        100,
    )
    .await
    .0
}

/// The row named `name` of `rows`, or a panic naming the list that lacks it.
fn row<'a>(case: &str, rows: &'a [Reported], name: &str) -> &'a Reported {
    rows.iter()
        .find(|reported| reported.name == name)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the published list to carry {name}, got {:?}",
                rows.iter().map(|row| &row.name).collect::<Vec<_>>()
            )
        })
}

#[tokio::test]
async fn a_published_cluster_row_carries_the_catalogs_own_text_and_columns() {
    let router = emulator();

    // The rows differ along what a published record varies in: the switch whose value comes out
    // of a two-state domain and names the release it arrived in, the engine's own Amazon S3
    // statement roles, and the `aws_default_` integration roles — each bounded by no domain and
    // given no default — read from both Aurora MySQL release lines and from the RDS for MySQL
    // family that runs the same server in a Multi-AZ DB cluster.
    let rows: &[Row] = &[
        Row {
            case: "the reader-isolation switch, on the line that introduced it",
            family: "aurora-mysql5.7",
            name: "aurora_read_replica_read_committed",
            description: "Enable support for ANSI SQL Read Committed isolation level on Aurora \
                          reader nodes",
            data_type: "string",
            allowed_values: Some("ON,OFF"),
            value: Some("OFF"),
            minimum_engine_version: Some("5.7.mysql_aurora.2.07.0"),
        },
        Row {
            case: "the same switch read from the later release line",
            family: "aurora-mysql8.0",
            name: "aurora_read_replica_read_committed",
            description: "Enable support for ANSI SQL Read Committed isolation level on Aurora \
                          reader nodes",
            data_type: "string",
            allowed_values: Some("ON,OFF"),
            value: Some("OFF"),
            minimum_engine_version: Some("5.7.mysql_aurora.2.07.0"),
        },
        Row {
            case: "the role the engine loads from Amazon S3 under",
            family: "aurora-mysql5.7",
            name: "aurora_load_from_s3_role",
            description: "IAM role ARN used to load data from AWS S3",
            data_type: "string",
            allowed_values: None,
            value: None,
            minimum_engine_version: None,
        },
        Row {
            case: "the role the engine selects data out to Amazon S3 under",
            family: "aurora-mysql5.7",
            name: "aurora_select_into_s3_role",
            description: "IAM role ARN used to select data into AWS S3",
            data_type: "string",
            allowed_values: None,
            value: None,
            minimum_engine_version: None,
        },
        Row {
            case: "that same role row read from the RDS for MySQL cluster family",
            family: "mysql8.0",
            name: "aurora_select_into_s3_role",
            description: "IAM role ARN used to select data into AWS S3",
            data_type: "string",
            allowed_values: None,
            value: None,
            minimum_engine_version: None,
        },
        Row {
            case: "a machine-learning integration role",
            family: "aurora-mysql5.7",
            name: "aws_default_comprehend_role",
            description: "Default IAM role ARN used for integration with AWS Comprehend",
            data_type: "string",
            allowed_values: None,
            value: None,
            minimum_engine_version: None,
        },
        Row {
            case: "the second machine-learning integration role",
            family: "aurora-mysql5.7",
            name: "aws_default_sagemaker_role",
            description: "Default IAM role ARN used for integration with AWS SageMaker",
            data_type: "string",
            allowed_values: None,
            value: None,
            minimum_engine_version: None,
        },
        Row {
            case: "the role the engine invokes AWS Lambda under",
            family: "aurora-mysql5.7",
            name: "aws_default_lambda_role",
            description: "Default IAM role ARN used to access AWS Lambda Service",
            data_type: "string",
            allowed_values: None,
            value: None,
            minimum_engine_version: None,
        },
        Row {
            case: "the role the engine reaches Amazon CloudWatch Logs under",
            family: "aurora-mysql5.7",
            name: "aws_default_logs_role",
            description: "Arn for the role used to upload data to CloudWatch Logs",
            data_type: "string",
            allowed_values: None,
            value: None,
            minimum_engine_version: None,
        },
        Row {
            case: "the default Amazon S3 role, read from the later release line",
            family: "aurora-mysql8.0",
            name: "aws_default_s3_role",
            description: "Default IAM role ARN used to access AWS S3",
            data_type: "string",
            allowed_values: None,
            value: None,
            minimum_engine_version: None,
        },
    ];

    for expected in rows {
        let case = format!("{} ({} of {})", expected.case, expected.name, expected.family);
        let published = cluster_list(&router, &case, expected.family).await;
        let reported = row(&case, &published, expected.name);
        assert_eq!(
            reported.description.as_deref(),
            Some(expected.description),
            "case {case:?}: expected the published sentence byte for byte, got {reported:?}"
        );
        assert_eq!(
            (
                reported.apply_type.as_deref(),
                reported.data_type.as_deref(),
                reported.allowed_values.as_deref(),
                reported.value.as_deref(),
                reported.minimum_engine_version.as_deref(),
            ),
            (
                Some(APPLY_TYPE_DYNAMIC),
                Some(expected.data_type),
                expected.allowed_values,
                expected.value,
                expected.minimum_engine_version,
            ),
            "case {case:?}: expected the published columns of this row, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn each_level_publishes_its_own_rows_under_one_published_record() {
    let router = emulator();

    // A setting this front door publishes a record for at NEITHER level — whether the
    // instance running a query may run it in parallel — so neither list carries a row for it.
    const PUBLISHED_AT_NO_LEVEL: [&str; 1] = ["aurora_parallel_query"];
    // A setting the engine settles per INSTANCE or per SESSION: the transaction mode a
    // connection opens in. It is published at the DB-PARAMETER level, so the CLUSTER-level
    // list does not carry a row for it — a parameter is published at the level whose group
    // carries it.
    const PER_INSTANCE: [&str; 1] = ["autocommit"];
    // A setting published at BOTH levels: it applies to every instance of the cluster at
    // once, and it is one of the engine's own server variables, so each list carries it —
    // under ONE published record, which is what the second half of this test reads.
    const AT_BOTH_LEVELS: &str = "auto_increment_increment";

    for family in ["aurora-mysql5.7", "aurora-mysql8.0", "mysql8.0"] {
        let case = format!("the cluster defaults of {family}");
        let published = cluster_list(&router, &case, family).await;
        let names: Vec<String> = published.iter().map(|row| row.name.clone()).collect();
        assert!(
            !names.is_empty(),
            "case {case:?}: this family publishes cluster-level defaults"
        );
        for name in PUBLISHED_AT_NO_LEVEL {
            assert!(
                !names.contains(&name.to_string()),
                "case {case:?}: this front door publishes no record for {name} at either \
                 level, so no list carries a row for it, got {names:?}"
            );
        }
        for name in PER_INSTANCE {
            assert!(
                !names.contains(&name.to_string()),
                "case {case:?}: {name} is settled per DB instance, so the CLUSTER-level list \
                 does not carry a row for it, got {names:?}"
            );
        }
        assert!(
            names.contains(&AT_BOTH_LEVELS.to_string()),
            "case {case:?}: {AT_BOTH_LEVELS} applies to every instance of the cluster at \
             once, so the cluster list carries it, got {names:?}"
        );

        // ONE published record, whichever level reports it.
        let body = expect_ok(
            &case,
            call(
                &router,
                INSTANCE_DEFAULTS,
                &[
                    ("DBParameterGroupFamily", family),
                    ("MaxRecords", "100"),
                    ("Filters.Filter.1.Name", "parameter-name"),
                    ("Filters.Filter.1.Values.Value.1", AT_BOTH_LEVELS),
                ],
            )
            .await,
        );
        let instance = reported(&body);
        let per_instance = row(&case, &instance, AT_BOTH_LEVELS);
        assert_eq!(
            (
                per_instance.description.as_deref(),
                per_instance.data_type.as_deref(),
                per_instance.value.as_deref(),
            ),
            (
                Some(
                    "Intended for use with master-to-master replication, and can be used to \
                     control the operation of AUTO_INCREMENT columns"
                ),
                Some("integer"),
                // The published list states no value for the auto-increment pair, so no row
                // of either level reports one.
                None,
            ),
            "case {case:?}: expected the per-instance published record of {AT_BOTH_LEVELS}, \
             got {per_instance:?}"
        );
        let at_the_cluster = row(&case, &published, AT_BOTH_LEVELS);
        assert_eq!(
            (
                at_the_cluster.description.as_deref(),
                at_the_cluster.data_type.as_deref(),
                at_the_cluster.value.as_deref(),
                at_the_cluster.apply_type.as_deref(),
            ),
            (
                per_instance.description.as_deref(),
                per_instance.data_type.as_deref(),
                per_instance.value.as_deref(),
                per_instance.apply_type.as_deref(),
            ),
            "case {case:?}: the two levels report one published record for \
             {AT_BOTH_LEVELS}, got {at_the_cluster:?} against {per_instance:?}"
        );
    }
}

#[tokio::test]
async fn the_engine_modes_a_cluster_row_publishes_are_the_rows_own_column() {
    let router = emulator();

    // `(case, family, parameter, the modes the published record carries)`. The rows span the
    // facility an Aurora Serverless v1 cluster also runs — invoking an AWS Lambda function —
    // against the integration roles, server settings and switches that configure the DB
    // instances a cluster runs itself, read from both release lines.
    let rows: [(&str, &str, &str, &[&str]); 5] = [
        (
            "the Lambda integration role",
            "aurora-mysql5.7",
            "aws_default_lambda_role",
            &["provisioned", "serverless"],
        ),
        (
            "the same role on the later release line",
            "aurora-mysql8.0",
            "aws_default_lambda_role",
            &["provisioned", "serverless"],
        ),
        (
            "another integration role of the same family",
            "aurora-mysql5.7",
            "aws_default_s3_role",
            &["provisioned"],
        ),
        (
            "a switch of the cluster's own instances",
            "aurora-mysql5.7",
            "aurora_read_replica_read_committed",
            &["provisioned"],
        ),
        (
            "a server setting of the whole cluster",
            "aurora-mysql8.0",
            "binlog_format",
            &["provisioned"],
        ),
    ];

    for (case, family, name, expected) in rows {
        let case = format!("{case} ({name} of {family})");
        let body = expect_ok(
            &case,
            call(
                &router,
                CLUSTER_DEFAULTS,
                &[
                    ("DBParameterGroupFamily", family),
                    ("MaxRecords", "100"),
                ],
            )
            .await,
        );
        let row = subtrees(&body, "Parameter")
            .into_iter()
            .find(|parameter| text(parameter, "ParameterName") == name)
            .unwrap_or_else(|| panic!("case {case:?}: expected the list to carry {name}"));
        let modes = subtrees(&row, "SupportedEngineModes");
        assert_eq!(
            modes.len(),
            1,
            "case {case:?}: expected one SupportedEngineModes element, got {row}"
        );
        assert_eq!(
            texts(&modes[0], "member"),
            expected.iter().map(|mode| (*mode).to_string()).collect::<Vec<String>>(),
            "case {case:?}: expected the modes this row is published as valid in, got {row}"
        );
    }
}

#[tokio::test]
async fn a_published_cluster_row_is_a_parameter_a_group_of_the_family_carries() {
    let router = emulator();

    // One row of each kind the list holds: an integration role ARN, the engine's own S3
    // statement role, and the reader-isolation switch set to the other state of its domain.
    let rows: [(&str, &str, &str); 3] = [
        (
            "an integration role ARN",
            "aws_default_logs_role",
            "arn:aws:iam::123456789012:role/aurora-cloudwatch-logs",
        ),
        (
            "the engine's own Amazon S3 statement role",
            "aurora_select_into_s3_role",
            "arn:aws:iam::123456789012:role/aurora-select-into-s3",
        ),
        (
            "the reader-isolation switch, at the other state of its domain",
            "aurora_read_replica_read_committed",
            "ON",
        ),
    ];

    for (index, (case, name, value)) in rows.into_iter().enumerate() {
        let group = format!("published-cluster-row-{index}");
        expect_ok(
            case,
            call(
                &router,
                "CreateDBClusterParameterGroup",
                &[
                    ("DBClusterParameterGroupName", group.as_str()),
                    ("DBParameterGroupFamily", "aurora-mysql5.7"),
                    ("Description", "a group under test"),
                ],
            )
            .await,
        );
        expect_ok(
            case,
            call(
                &router,
                "ModifyDBClusterParameterGroup",
                &[
                    ("DBClusterParameterGroupName", group.as_str()),
                    ("Parameters.Parameter.1.ParameterName", name),
                    ("Parameters.Parameter.1.ParameterValue", value),
                ],
            )
            .await,
        );
        let body = expect_ok(
            case,
            call(
                &router,
                "DescribeDBClusterParameters",
                &[
                    ("DBClusterParameterGroupName", group.as_str()),
                    ("Source", "user"),
                ],
            )
            .await,
        );
        let held = reported(&body);
        let setting = row(case, &held, name);
        assert_eq!(
            setting.value.as_deref(),
            Some(value),
            "case {case:?}: expected the group to report the value it was given, got {setting:?}"
        );
    }
}
