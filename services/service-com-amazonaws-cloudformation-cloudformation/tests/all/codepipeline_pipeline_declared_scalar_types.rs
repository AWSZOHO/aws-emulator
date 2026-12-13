// SPDX-License-Identifier: CC0-1.0

//! What a JSON scalar an `AWS::CodePipeline::Pipeline` declares becomes in the pipeline
//! CodePipeline really holds.
//!
//! RULE: **a value a template states for a member CodePipeline models as TEXT travels to that
//! service as the single text that scalar spells, and one stated for a member it models as an
//! INTEGER travels as the number that text names** — "all property values in a template are
//! strings", so the JSON type the author happened to write is the author's spelling of the
//! value and never the type the call takes. An action's `configuration` is an
//! `ActionConfigurationMap` of string to string, every member of `ActionTypeId` is a string and
//! a pipeline variable's `defaultValue` is a string, while an action's `runOrder` and
//! `timeoutInMinutes` are integers (`smithy_query query="closure"
//! operation="CreatePipeline"`). So a source action written the natural YAML way —
//! `PollForSourceChanges: false`, the bare boolean — deploys, and `GetPipeline` reads that
//! entry back as the string `"false"` rather than the stack being rolled back for it.
//!
//! The rows differ along what the rule generalises over: the JSON type the template writes (a
//! boolean either way, a whole number, a fractional number, text), the member it writes it for
//! (a configuration value of a source action and of a deploy action, an action type's version,
//! a pipeline variable's default, an action's run order), and both directions of the reading —
//! a bare scalar where text is modelled and quoted text where an integer is.
//!
//! No expected value is read out of the answer being checked: each one is computed here from
//! what the row declared. Everything goes over the wire each service speaks — awsQuery for
//! CloudFormation, awsJson1.1 for CodePipeline — through the one router `harness.rs` builds.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{create_stack, router, settled_stack, xml_text, REGION};
use crate::stack_lifecycle::acknowledging_iam;

/// The `X-Amz-Target` prefix CodePipeline's OPERATIONS.md records.
const CODEPIPELINE_TARGET_PREFIX: &str = "CodePipeline_20150709";

/// The logical ids every template here declares its resources under.
const STORE_LOGICAL_ID: &str = "Store";
const ROLE_LOGICAL_ID: &str = "PipelineRole";
const PIPELINE_LOGICAL_ID: &str = "Pipeline";

/// One CodePipeline request, over the awsJson1.1 wire its model declares.
async fn codepipeline(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/codepipeline/aws4_request, \
         SignedHeaders=host, Signature=0123456789abcdef"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://codepipeline.{REGION}.amazonaws.com/"))
        .header("host", format!("codepipeline.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("{CODEPIPELINE_TARGET_PREFIX}.{operation}"),
        )
        .header("authorization", authorization)
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed CodePipeline request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// A trust policy the declared role carries, so CodePipeline can assume it — without which
/// that service refuses the declaration outright.
fn trust_policy() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "codepipeline.amazonaws.com" },
            "Action": "sts:AssumeRole"
        }]
    })
}

/// One row: the scalars a template states, and what the pipeline must then hold for them.
struct Row {
    case: &'static str,
    stack: &'static str,
    pipeline: &'static str,
    /// The source action's `PollForSourceChanges`, as the template writes it.
    poll_for_source_changes: fn() -> Value,
    /// The source action's `ActionTypeId.Version`, as the template writes it.
    source_action_version: fn() -> Value,
    /// The deploy action's `Extract`, as the template writes it.
    extract: fn() -> Value,
    /// The deploy action's `RunOrder`, as the template writes it.
    deploy_run_order: fn() -> Value,
    /// A pipeline variable's `DefaultValue`, as the template writes it.
    variable_default: fn() -> Value,
    /// The texts the three textual members above must be read back as, and the number the
    /// run order must be read back as.
    expected_poll: &'static str,
    expected_version: &'static str,
    expected_extract: &'static str,
    expected_variable_default: &'static str,
    expected_run_order: i64,
}

/// The name the row's pipeline variable is declared under.
const VARIABLE_NAME: &str = "Retries";

const ROWS: &[Row] = &[
    Row {
        // The spelling the issue's template used: the boolean a YAML author writes for a flag.
        case: "bare JSON booleans, a quoted action type version and a declared run order",
        stack: "cp-scalar-booleans",
        pipeline: "cp-scalar-booleans-flow",
        poll_for_source_changes: || json!(false),
        source_action_version: || json!("1"),
        extract: || json!(true),
        deploy_run_order: || json!(2),
        variable_default: || json!("3"),
        expected_poll: "false",
        expected_version: "1",
        expected_extract: "true",
        expected_variable_default: "3",
        expected_run_order: 2,
    },
    Row {
        case: "numbers where text is modelled, and text where an integer is",
        stack: "cp-scalar-numbers",
        pipeline: "cp-scalar-numbers-flow",
        poll_for_source_changes: || json!(true),
        source_action_version: || json!(1),
        extract: || json!(false),
        deploy_run_order: || json!("3"),
        variable_default: || json!(1.5),
        expected_poll: "true",
        expected_version: "1",
        expected_extract: "false",
        expected_variable_default: "1.5",
        expected_run_order: 3,
    },
];

/// The template a row deploys: the artifact store, the role the pipeline runs under, and the
/// pipeline wired to both through `Ref`/`Fn::GetAtt`.
fn template(row: &Row) -> String {
    json!({
        "Resources": {
            STORE_LOGICAL_ID: {
                "Type": "AWS::S3::Bucket",
                "Properties": { "BucketName": format!("{}-store", row.stack) }
            },
            ROLE_LOGICAL_ID: {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": format!("{}-role", row.stack),
                    "AssumeRolePolicyDocument": trust_policy()
                }
            },
            PIPELINE_LOGICAL_ID: {
                "Type": "AWS::CodePipeline::Pipeline",
                "Properties": {
                    "Name": row.pipeline,
                    "RoleArn": { "Fn::GetAtt": [ROLE_LOGICAL_ID, "Arn"] },
                    "ArtifactStore": { "Type": "S3", "Location": { "Ref": STORE_LOGICAL_ID } },
                    "Variables": [{
                        "Name": VARIABLE_NAME,
                        "DefaultValue": (row.variable_default)()
                    }],
                    "Stages": [
                        {
                            "Name": "Source",
                            "Actions": [{
                                "Name": "Fetch",
                                "ActionTypeId": {
                                    "Category": "Source",
                                    "Owner": "AWS",
                                    "Provider": "S3",
                                    "Version": (row.source_action_version)()
                                },
                                "Configuration": {
                                    "S3Bucket": { "Ref": STORE_LOGICAL_ID },
                                    "S3ObjectKey": "source.zip",
                                    "PollForSourceChanges": (row.poll_for_source_changes)()
                                },
                                "OutputArtifacts": [{ "Name": "SourceOut" }],
                                "RunOrder": 1
                            }]
                        },
                        {
                            "Name": "Deploy",
                            "Actions": [{
                                "Name": "Ship",
                                "ActionTypeId": {
                                    "Category": "Deploy",
                                    "Owner": "AWS",
                                    "Provider": "S3",
                                    "Version": "1"
                                },
                                "Configuration": {
                                    "BucketName": { "Ref": STORE_LOGICAL_ID },
                                    "ObjectKey": "shipped.zip",
                                    "Extract": (row.extract)()
                                },
                                "InputArtifacts": [{ "Name": "SourceOut" }],
                                "RunOrder": (row.deploy_run_order)()
                            }]
                        }
                    ]
                }
            }
        }
    })
    .to_string()
}

/// One action of the structure CodePipeline reports, by stage and action name.
fn reported_action<'a>(pipeline: &'a Value, stage: &str, action: &str) -> &'a Value {
    pipeline
        .get("stages")
        .and_then(Value::as_array)
        .and_then(|stages| {
            stages
                .iter()
                .find(|held| held.get("name").and_then(Value::as_str) == Some(stage))
        })
        .and_then(|held| held.get("actions"))
        .and_then(Value::as_array)
        .and_then(|actions| {
            actions
                .iter()
                .find(|held| held.get("name").and_then(Value::as_str) == Some(action))
        })
        .unwrap_or(&Value::Null)
}

/// One configuration entry of one action, as CodePipeline reports it.
fn configuration_entry(pipeline: &Value, stage: &str, action: &str, key: &str) -> Option<String> {
    reported_action(pipeline, stage, action)
        .get("configuration")?
        .get(key)?
        .as_str()
        .map(str::to_string)
}

#[tokio::test]
async fn a_declared_scalar_reaches_codepipeline_as_the_type_that_member_is_modelled_as() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let body = template(row);
        let (status, answered) =
            create_stack(&router, row.stack, &body, &acknowledging_iam(&[])).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must be accepted, got {status} {answered}"
        );
        let described = settled_stack(case, &router, REGION, row.stack).await;

        // THE RULE, first half: the scalar types the template wrote are no reason to refuse the
        // resource, so the stack deploys.
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: the stack must deploy, got {described}"
        );

        // ...and second half: the pipeline CodePipeline holds carries each value as the type
        // that member is modelled as.
        let (status, read) = codepipeline(
            &router,
            "GetPipeline",
            &json!({ "name": row.pipeline }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPipeline({:?}) must answer 200, got {status} {read}",
            row.pipeline
        );
        let pipeline = read.get("pipeline").cloned().unwrap_or(Value::Null);

        let actual = configuration_entry(&pipeline, "Source", "Fetch", "PollForSourceChanges");
        assert_eq!(
            actual.as_deref(),
            Some(row.expected_poll),
            "case {case:?}: expected PollForSourceChanges {:?}, got {actual:?} in {pipeline}",
            row.expected_poll
        );
        let actual = configuration_entry(&pipeline, "Deploy", "Ship", "Extract");
        assert_eq!(
            actual.as_deref(),
            Some(row.expected_extract),
            "case {case:?}: expected Extract {:?}, got {actual:?} in {pipeline}",
            row.expected_extract
        );
        let actual = reported_action(&pipeline, "Source", "Fetch")
            .get("actionTypeId")
            .and_then(|identifier| identifier.get("version"))
            .and_then(Value::as_str)
            .map(str::to_string);
        assert_eq!(
            actual.as_deref(),
            Some(row.expected_version),
            "case {case:?}: expected the action type version {:?}, got {actual:?} in {pipeline}",
            row.expected_version
        );
        let actual = reported_action(&pipeline, "Deploy", "Ship")
            .get("runOrder")
            .and_then(Value::as_i64);
        assert_eq!(
            actual,
            Some(row.expected_run_order),
            "case {case:?}: expected the run order {}, got {actual:?} in {pipeline}",
            row.expected_run_order
        );
        let actual = pipeline
            .get("variables")
            .and_then(Value::as_array)
            .and_then(|variables| {
                variables
                    .iter()
                    .find(|held| held.get("name").and_then(Value::as_str) == Some(VARIABLE_NAME))
            })
            .and_then(|held| held.get("defaultValue"))
            .and_then(Value::as_str)
            .map(str::to_string);
        assert_eq!(
            actual.as_deref(),
            Some(row.expected_variable_default),
            "case {case:?}: expected the variable default {:?}, got {actual:?} in {pipeline}",
            row.expected_variable_default
        );

        // The configuration entries the template stated as text are untouched beside them, and
        // the provider's own keys keep their case.
        let actual = configuration_entry(&pipeline, "Source", "Fetch", "S3ObjectKey");
        assert_eq!(
            actual.as_deref(),
            Some("source.zip"),
            "case {case:?}: expected S3ObjectKey carried as declared, got {actual:?} in \
             {pipeline}"
        );
    }
}
