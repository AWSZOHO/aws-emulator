// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the FIRST version of the AutoML create, `CreateAutoMLJob`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! shared `Emulator` harness in `inference_deployment_lifecycle`.
//!
//! The tests assert RULES over TABLES of inputs rather than one recorded call: a job either
//! version of the create accepts is ONE record in the one AutoML job store, so
//! `DescribeAutoMLJobV2` reports it — "information about an AutoML job created by calling
//! `CreateAutoMLJobV2` or `CreateAutoMLJob`" — and `StopAutoMLJob` resolves and stops it,
//! whichever create started it; the account-level `AutoMLJobName` space is shared by both
//! versions; and a V1 request's members land on the V2 view the way AWS's own migration
//! guidance maps them.

use serde_json::{json, Value};

use crate::automl_job_v2_stop::{describe, poll_until_status};
use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};

/// A `RoleArn` satisfying the modelled pattern
/// `^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/AmazonSageMaker-ExecutionRole";

/// One V1 input channel: `AutoMLChannel` carries the target column beside the data source
/// (`smithy_query` shape=AutoMLChannel), which is where a V1 job states it.
fn channel(uri: &str, target: &str, channel_type: &str) -> Value {
    json!({
        "ChannelType": channel_type,
        "ContentType": "text/csv;header=present",
        "CompressionType": "None",
        "TargetAttributeName": target,
        "DataSource": { "S3DataSource": { "S3DataType": "S3Prefix", "S3Uri": uri } },
    })
}

/// A minimal valid `CreateAutoMLJob` body: the four members the operation marks required
/// (`smithy_query` operation=CreateAutoMLJob).
fn create_body(name: &str, channels: Value) -> Value {
    json!({
        "AutoMLJobName": name,
        "InputDataConfig": channels,
        "OutputDataConfig": { "S3OutputPath": "s3://autopilot-output/jobs/" },
        "RoleArn": ROLE_ARN,
    })
}

/// The `TabularJobConfig` of a described job, which is what a V1 job's configuration reads
/// back as.
fn tabular_view<'v>(read: &'v Value, case: &str) -> &'v Value {
    read.get("AutoMLProblemTypeConfig")
        .and_then(|config| config.get("TabularJobConfig"))
        .unwrap_or_else(|| panic!("case {case:?}: expected a TabularJobConfig in {read}"))
}

/// One row of the table below: what the V1 request carries, and what the V2 view of the job
/// must then report.
struct Row {
    case: &'static str,
    region: &'static str,
    name: &'static str,
    /// The casing the stop addresses the job in ("the name … is case insensitive").
    stop_name: &'static str,
    /// `ProblemType`, one of the three the model declares (`smithy_query` shape=ProblemType),
    /// or `None` for a request that names none.
    problem_type: Option<&'static str>,
    /// `AutoMLJobConfig`, the V1 collection of settings, or `None`.
    config: Option<Value>,
    /// `GenerateCandidateDefinitionsOnly` as the request carried it.
    candidates_only: Option<bool>,
    /// The channels the request carried, and the target column they agree on.
    channels: Value,
    target: &'static str,
}

/// The rows: they differ along what the rule generalises over — the supervised problem type,
/// the Region the caller signs for, how many channels the job reads, whether the V1
/// `AutoMLJobConfig` is given at all, the candidate-definitions switch, and the casing the
/// stop addresses the job in.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "binary classification, no job config",
            region: "us-east-1",
            name: "v1-binary",
            stop_name: "v1-binary",
            problem_type: Some("BinaryClassification"),
            config: None,
            candidates_only: None,
            channels: json!([channel("s3://autopilot-input/train/", "churn", "training")]),
            target: "churn",
        },
        Row {
            case: "multiclass classification, full job config, another region",
            region: "eu-west-2",
            name: "v1-multiclass",
            stop_name: "v1-multiclass",
            problem_type: Some("MulticlassClassification"),
            config: Some(json!({
                "CompletionCriteria": { "MaxCandidates": 3 },
                "Mode": "ENSEMBLING",
                "SecurityConfig": { "EnableInterContainerTrafficEncryption": true },
                "DataSplitConfig": { "ValidationFraction": 0.25 },
                "CandidateGenerationConfig": {
                    "FeatureSpecificationS3Uri": "s3://autopilot-input/features.json",
                },
            })),
            candidates_only: Some(true),
            channels: json!([channel("s3://autopilot-input/train/", "species", "training")]),
            target: "species",
        },
        Row {
            case: "regression, two channels, stop addressed in another casing",
            region: "ap-southeast-1",
            name: "v1-regression",
            stop_name: "V1-REGRESSION",
            problem_type: Some("Regression"),
            config: Some(json!({ "CompletionCriteria": { "MaxCandidates": 1 } })),
            candidates_only: Some(false),
            channels: json!([
                channel("s3://autopilot-input/train/", "price", "training"),
                channel("s3://autopilot-input/validate/", "price", "validation"),
            ]),
            target: "price",
        },
        Row {
            case: "no problem type at all",
            region: "us-west-2",
            name: "v1-unspecified",
            stop_name: "v1-unspecified",
            problem_type: None,
            config: None,
            candidates_only: None,
            channels: json!([channel("s3://autopilot-input/train/", "y", "training")]),
            target: "y",
        },
    ]
}

/// RULE: a job created by `CreateAutoMLJob` lives in the one AutoML job store, so
/// `DescribeAutoMLJobV2` reports it as the tabular job the V1 request states, and
/// `StopAutoMLJob` resolves it and drives it to `Stopped` — exactly as for a job the V2
/// create accepted.
#[tokio::test]
async fn a_v1_auto_ml_job_reads_back_and_stops_like_any_other() {
    let emulator = Emulator::new();

    for row in rows() {
        let case = row.case;
        let mut body = create_body(row.name, row.channels.clone());
        if let Some(problem_type) = row.problem_type {
            body["ProblemType"] = json!(problem_type);
        }
        if let Some(config) = &row.config {
            body["AutoMLJobConfig"] = config.clone();
        }
        if let Some(candidates_only) = row.candidates_only {
            body["GenerateCandidateDefinitionsOnly"] = json!(candidates_only);
        }

        let (status, created) = emulator
            .call_in(row.region, "CreateAutoMLJob", &body)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateAutoMLJob to answer 200, got {status} with {created:?}"
        );
        let expected_arn = format!(
            "arn:aws:sagemaker:{}:{ACCOUNT}:automl-job/{}",
            row.region, row.name
        );
        assert_eq!(
            str_field(&created, "AutoMLJobArn"),
            expected_arn,
            "case {case:?}: the ARN the create reports, got {created:?}"
        );

        // The job is in the store every AutoML reader reaches.
        let (status, read) = describe(&emulator, row.region, row.name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeAutoMLJobV2 must report the job, got {status} with {read:?}"
        );
        assert_eq!(
            str_field(&read, "AutoMLJobName"),
            row.name,
            "case {case:?}: the name reads back as sent, got {read:?}"
        );
        assert_eq!(
            str_field(&read, "AutoMLJobArn"),
            expected_arn,
            "case {case:?}: the describe reports the ARN the create minted, got {read:?}"
        );
        assert_eq!(
            str_field(&read, "RoleArn"),
            ROLE_ARN,
            "case {case:?}: the role the job runs as, got {read:?}"
        );
        assert_eq!(
            str_field(&read, "AutoMLProblemTypeConfigName"),
            "Tabular",
            "case {case:?}: a V1 job is a tabular job, got {read:?}"
        );
        assert_eq!(
            read["AutoMLJobInputDataConfig"].as_array().map(Vec::len),
            row.channels.as_array().map(Vec::len),
            "case {case:?}: every channel the request carried, got {read:?}"
        );
        assert_eq!(
            read["OutputDataConfig"]["S3OutputPath"].as_str(),
            Some("s3://autopilot-output/jobs/"),
            "case {case:?}: the output location reads back as sent, got {read:?}"
        );

        // The V1 members AWS's migration maps onto the tabular configuration.
        let tabular = tabular_view(&read, case);
        assert_eq!(
            tabular["TargetAttributeName"].as_str(),
            Some(row.target),
            "case {case:?}: the target column the channels agree on, got {tabular}"
        );
        assert_eq!(
            tabular["ProblemType"].as_str(),
            row.problem_type,
            "case {case:?}: the problem type the request named, got {tabular}"
        );
        assert_eq!(
            tabular["GenerateCandidateDefinitionsOnly"].as_bool(),
            Some(row.candidates_only.unwrap_or(false)),
            "case {case:?}: the candidate-definitions switch, got {tabular}"
        );
        if let Some(config) = &row.config {
            assert_eq!(
                tabular["CompletionCriteria"], config["CompletionCriteria"],
                "case {case:?}: the completion criteria the job runs under, got {tabular}"
            );
            assert_eq!(
                tabular["Mode"].as_str(),
                config["Mode"].as_str(),
                "case {case:?}: the training mode, got {tabular}"
            );
            assert_eq!(
                tabular["FeatureSpecificationS3Uri"].as_str(),
                config["CandidateGenerationConfig"]["FeatureSpecificationS3Uri"].as_str(),
                "case {case:?}: the feature specification, got {tabular}"
            );
            assert_eq!(
                read["SecurityConfig"], config["SecurityConfig"],
                "case {case:?}: the security configuration, got {read:?}"
            );
            assert_eq!(
                read["DataSplitConfig"], config["DataSplitConfig"],
                "case {case:?}: the data split configuration, got {read:?}"
            );
        }

        // And the stop resolves it — the whole point of one store per resource.
        let (status, stopped) = emulator
            .call_in(
                row.region,
                "StopAutoMLJob",
                &json!({ "AutoMLJobName": row.stop_name }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected StopAutoMLJob to answer 200, got {status} with {stopped:?}"
        );
        let settled = poll_until_status(&emulator, case, row.region, row.name, "Stopped").await;
        assert_eq!(
            str_field(&settled, "AutoMLJobSecondaryStatus"),
            "Stopped",
            "case {case:?}: the secondary status follows the job's status, got {settled:?}"
        );

        // A job that has reached a terminal status has nothing left to stop.
        let (status, refused) = emulator
            .call_in(
                row.region,
                "StopAutoMLJob",
                &json!({ "AutoMLJobName": row.name }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for a stopped job, got {status} with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected the refusal code, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            format!(
                "You can't stop the {} AutoML job because it has already reached a terminal \
                 state.",
                row.name
            ),
            "case {case:?}: expected the terminal-state sentence, got {:?}",
            message(&refused)
        );
    }
}

/// RULE: `AutoMLJobName` "must be unique to your account and is case insensitive" across BOTH
/// versions of the create, so a name either version holds refuses the other's create with the
/// modelled `ResourceInUse` rather than minting a second job.
#[tokio::test]
async fn the_two_auto_ml_creates_share_one_name_space() {
    let emulator = Emulator::new();

    let v1_channels = json!([channel("s3://autopilot-input/train/", "y", "training")]);
    let v2_body = |name: &str| {
        json!({
            "AutoMLJobName": name,
            "AutoMLJobInputDataConfig": [{
                "ChannelType": "training",
                "ContentType": "text/csv;header=present",
                "CompressionType": "None",
                "DataSource": {
                    "S3DataSource": {
                        "S3DataType": "S3Prefix",
                        "S3Uri": "s3://autopilot-input/train/",
                    },
                },
            }],
            "OutputDataConfig": { "S3OutputPath": "s3://autopilot-output/jobs/" },
            "AutoMLProblemTypeConfig": { "TabularJobConfig": { "TargetAttributeName": "y" } },
            "RoleArn": ROLE_ARN,
        })
    };

    // Rows: a V1 create colliding with a V1 name, with a V2 name, and a V2 create colliding
    // with a V1 name — each addressed in another casing, since the name space is case
    // insensitive.
    emulator
        .ok("CreateAutoMLJob", &create_body("shared-v1", v1_channels.clone()))
        .await;
    emulator.ok("CreateAutoMLJobV2", &v2_body("shared-v2")).await;

    let cases: Vec<(&str, &str, Value)> = vec![
        (
            "v1 over a v1 name",
            "CreateAutoMLJob",
            create_body("SHARED-V1", v1_channels.clone()),
        ),
        (
            "v1 over a v2 name",
            "CreateAutoMLJob",
            create_body("Shared-V2", v1_channels.clone()),
        ),
        ("v2 over a v1 name", "CreateAutoMLJobV2", v2_body("Shared-V1")),
    ];
    for (case, target, body) in &cases {
        let (status, refused) = emulator.call(target, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceInUse",
            "case {case:?}: expected the modelled collision error, got {refused:?}"
        );
        let name = str_field(body, "AutoMLJobName");
        assert_eq!(
            message(&refused),
            format!("An AutoML job with the name {name} already exists. Choose a different name."),
            "case {case:?}: expected the family's collision sentence, got {:?}",
            message(&refused)
        );
    }
}

/// RULE: "Tag keys must be unique per resource" (`Tags`), a rule the model cannot express, so
/// a V1 create whose `Tags` repeat a key is refused with HTTP 400 `ValidationException` and
/// stores no job — the same rule the V2 create is held to.
#[tokio::test]
async fn a_v1_create_whose_tag_keys_repeat_is_refused() {
    let emulator = Emulator::new();
    let channels = json!([channel("s3://autopilot-input/train/", "y", "training")]);

    let mut body = create_body("v1-repeated-tags", channels);
    body["Tags"] = json!([
        { "Key": "team", "Value": "ml" },
        { "Key": "team", "Value": "ops" },
    ]);
    let (status, refused) = emulator.call("CreateAutoMLJob", &body).await;
    assert_eq!(
        status, 400,
        "case repeated-tag-keys: expected HTTP 400, got {status} with {refused:?}"
    );
    assert_eq!(
        error_code(&refused),
        "ValidationException",
        "case repeated-tag-keys: expected the refusal code, got {refused:?}"
    );

    // Nothing was stored, so the name resolves to no job at all.
    let (status, read) = describe(&emulator, "us-east-1", "v1-repeated-tags").await;
    assert_eq!(
        status, 400,
        "case repeated-tag-keys: the refused create stored no job, got {status} with {read:?}"
    );
    assert_eq!(
        error_code(&read),
        "ResourceNotFound",
        "case repeated-tag-keys: expected the reader's not-found error, got {read:?}"
    );
}
