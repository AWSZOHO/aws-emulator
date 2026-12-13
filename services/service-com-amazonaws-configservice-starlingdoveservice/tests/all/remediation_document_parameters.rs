// SPDX-License-Identifier: CC0-1.0

//! A remediation configuration has to carry a value for every parameter its automation
//! document REQUIRES, and has to name a Config rule this account holds.
//!
//! The rule pinned here: **`PutRemediationConfigurations` judges the whole batch before it
//! writes anything: a configuration that leaves a parameter its Systems Manager automation
//! document declares without a default unset, or that names a Config rule this account does
//! not hold, refuses the request with HTTP 400 `InvalidParameterValueException`, states one
//! fixed sentence per finding — both when both are present — and persists nothing.**
//!
//! What a document requires is Systems Manager's to say, so Config and Systems Manager are
//! mounted on ONE engine (the harness `config_recorded_resource_compliance` builds) and the
//! documents the rows name are the ones that service publishes plus one created through its
//! own API: what makes a parameter required is the declaration in the document rather than a
//! list inside this crate.
//!
//! The rows differ along what the rule generalises over: which document the configuration
//! targets and therefore which parameters it requires, which of them the configuration
//! leaves out, whether a value is given as a static value or as the resource value a
//! remediation hands its resource through, and whether the rule it names exists.

use serde_json::{json, Value};

use crate::config_recorded_resource_compliance::{Emulator, ACCOUNT_ID};

/// The only published `RemediationTargetType` value (`smithy_query(query="shape",
/// shape="RemediationTargetType")`).
const SSM_DOCUMENT: &str = "SSM_DOCUMENT";

/// The published runbook that publishes a notification, whose `TopicArn` and `Message` are
/// declared with no default and are therefore required (the Systems Manager Automation
/// runbook reference).
const SNS_RUNBOOK: &str = "AWS-PublishSNSNotification";

/// The published runbook that configures bucket versioning, whose `BucketName` is declared
/// with no default (same reference) while its `VersioningState` carries one.
const VERSIONING_RUNBOOK: &str = "AWS-ConfigureS3BucketVersioning";

/// The `ResourceValueType` a remediation hands the resource it is about through
/// (`com.amazonaws.configservice#ResourceValueType`, whose one value this is).
const RESOURCE_ID: &str = "RESOURCE_ID";

/// The role every configuration below runs as.
fn role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT_ID}:role/config-remediation")
}

/// A static remediation parameter carrying `value`.
fn static_value(value: &str) -> Value {
    json!({ "StaticValue": { "Values": [value] } })
}

/// Put a managed Config rule called `rule`, with the configuration recorder a rule needs.
async fn with_rule(emulator: &Emulator, rule: &str) {
    emulator
        .config(
            "PutConfigurationRecorder",
            &json!({
                "ConfigurationRecorder": {
                    "name": "the-recorder",
                    "roleARN": format!("arn:aws:iam::{ACCOUNT_ID}:role/config-role"),
                }
            }),
        )
        .await;
    emulator
        .config(
            "PutConfigRule",
            &json!({
                "ConfigRule": {
                    "ConfigRuleName": rule,
                    "Source": {
                        "Owner": "AWS",
                        "SourceIdentifier": "S3_BUCKET_VERSIONING_ENABLED",
                    },
                },
            }),
        )
        .await;
}

/// The `PutRemediationConfigurations` body for one configuration of `rule` targeting
/// `document` with `parameters`.
fn put(rule: &str, document: &str, parameters: Value) -> Value {
    json!({
        "RemediationConfigurations": [{
            "ConfigRuleName": rule,
            "TargetType": SSM_DOCUMENT,
            "TargetId": document,
            "Parameters": parameters,
        }],
    })
}

/// The `(status, error code, message)` of a `PutRemediationConfigurations` call.
async fn answered(emulator: &Emulator, body: &Value) -> (u16, String, String) {
    let (status, parsed) = emulator
        .call(
            "config",
            "StarlingDoveService",
            "1.1",
            "PutRemediationConfigurations",
            body,
        )
        .await;
    let code = parsed["__type"]
        .as_str()
        .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
        .unwrap_or_else(|| format!("<no __type in {parsed}>"));
    (
        status,
        code,
        parsed["message"].as_str().unwrap_or_default().to_string(),
    )
}

/// The `TargetId` of every remediation configuration the account holds for `rule`.
async fn described(emulator: &Emulator, rule: &str) -> Vec<String> {
    let body = emulator
        .config(
            "DescribeRemediationConfigurations",
            &json!({ "ConfigRuleNames": [rule] }),
        )
        .await;
    body["RemediationConfigurations"]
        .as_array()
        .unwrap_or_else(|| panic!("expected RemediationConfigurations, got {body}"))
        .iter()
        .map(|configuration| {
            configuration["TargetId"]
                .as_str()
                .unwrap_or("<no TargetId>")
                .to_string()
        })
        .collect()
}

/// The sentence a batch missing required document parameters for `rules` states.
fn missing_parameters_sentence(rules: &str) -> String {
    format!(
        "RemediationConfiguration(s) for AWS Config Rule(s) {rules} are missing required \
         document parameters. Specify all required document parameters and try again."
    )
}

/// The sentence a batch naming the absent rules `rules` states.
fn no_such_rule_sentence(rules: &str) -> String {
    format!(
        "No AWS Config rule found with name {rules}. Specify an appropriate AWS Config rule \
         for RemediationConfiguration and try again."
    )
}

#[tokio::test]
async fn a_configuration_missing_a_required_document_parameter_is_refused() {
    // Rows differ along which document the configuration targets, which required parameter
    // it leaves out, and whether it carries any parameter at all.
    let rows: [(&str, &str, Value); 5] = [
        (
            "the notification runbook with only the role",
            SNS_RUNBOOK,
            json!({ "AutomationAssumeRole": static_value(&role_arn()) }),
        ),
        (
            "the notification runbook with one of its two required parameters",
            SNS_RUNBOOK,
            json!({
                "AutomationAssumeRole": static_value(&role_arn()),
                "TopicArn": static_value("arn:aws:sns:us-east-1:000000000000:a-topic"),
            }),
        ),
        (
            "the notification runbook with no parameters at all",
            SNS_RUNBOOK,
            json!({}),
        ),
        (
            "the versioning runbook with only the role",
            VERSIONING_RUNBOOK,
            json!({ "AutomationAssumeRole": static_value(&role_arn()) }),
        ),
        (
            "the versioning runbook with its optional parameter alone",
            VERSIONING_RUNBOOK,
            json!({
                "AutomationAssumeRole": static_value(&role_arn()),
                "VersioningState": static_value("Enabled"),
            }),
        ),
    ];

    for (case, document, parameters) in rows {
        let emulator = Emulator::new();
        let rule = "remediation-parameters-rule";
        with_rule(&emulator, rule).await;

        let (status, code, message) = answered(&emulator, &put(rule, document, parameters)).await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (
                400,
                "InvalidParameterValueException",
                missing_parameters_sentence(rule).as_str()
            ),
            "case {case:?}: expected the missing-parameters refusal naming {rule}, got {status} \
             {code} with {message:?}"
        );
        let held = described(&emulator, rule).await;
        assert!(
            held.is_empty(),
            "case {case:?}: a refused configuration is persisted nowhere, got {held:?}"
        );
    }
}

#[tokio::test]
async fn a_configuration_carrying_every_required_parameter_is_taken_and_read_back() {
    // Rows differ along the document and along HOW a required value is given: as a static
    // value, and as the resource value a remediation hands its resource through.
    let rows: [(&str, &str, Value); 3] = [
        (
            "the notification runbook with both required parameters",
            SNS_RUNBOOK,
            json!({
                "AutomationAssumeRole": static_value(&role_arn()),
                "TopicArn": static_value("arn:aws:sns:us-east-1:000000000000:a-topic"),
                "Message": static_value("a remediation ran"),
            }),
        ),
        (
            "the versioning runbook with its bucket as a static value",
            VERSIONING_RUNBOOK,
            json!({
                "AutomationAssumeRole": static_value(&role_arn()),
                "BucketName": static_value("a-bucket"),
            }),
        ),
        (
            "the versioning runbook with its bucket as the resource value",
            VERSIONING_RUNBOOK,
            json!({
                "AutomationAssumeRole": static_value(&role_arn()),
                "BucketName": { "ResourceValue": { "Value": RESOURCE_ID } },
            }),
        ),
    ];

    for (case, document, parameters) in rows {
        let emulator = Emulator::new();
        let rule = "remediation-parameters-rule";
        with_rule(&emulator, rule).await;

        let answer = emulator
            .config(
                "PutRemediationConfigurations",
                &put(rule, document, parameters),
            )
            .await;
        assert_eq!(
            answer["FailedBatches"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: a configuration the account can hold fails no batch, got {answer}"
        );
        let held = described(&emulator, rule).await;
        assert_eq!(
            held,
            vec![document.to_string()],
            "case {case:?}: the stored configuration targets the document it was sent with, \
             got {held:?}"
        );
    }
}

#[tokio::test]
async fn a_batch_longer_than_the_published_maximum_is_refused() {
    let emulator = Emulator::new();
    let rule = "remediation-parameters-rule";
    with_rule(&emulator, rule).await;

    // `RemediationConfigurations` carries at most twenty-five entries
    // (`smithy_query(query="shape", shape="PutRemediationConfigurationsRequest")`:
    // `@length(min: 0, max: 25)`), which is what bounds how many questions one request can
    // put about the documents it names. The published maximum is served and one past it is
    // refused.
    let configuration = |index: usize| {
        json!({
            "ConfigRuleName": rule,
            "TargetType": SSM_DOCUMENT,
            "TargetId": VERSIONING_RUNBOOK,
            "ResourceType": "AWS::S3::Bucket",
            "Parameters": {
                "AutomationAssumeRole": static_value(&role_arn()),
                "BucketName": static_value(&format!("bucket-{index}")),
            },
        })
    };

    let at_the_maximum: Vec<Value> = (0..25).map(configuration).collect();
    let answer = emulator
        .config(
            "PutRemediationConfigurations",
            &json!({ "RemediationConfigurations": at_the_maximum }),
        )
        .await;
    assert_eq!(
        answer["FailedBatches"].as_array().map(Vec::len),
        Some(0),
        "case \"the published maximum\": a batch at the bound is served, got {answer}"
    );

    let past_the_maximum: Vec<Value> = (0..26).map(configuration).collect();
    let (status, code, message) = answered(
        &emulator,
        &json!({ "RemediationConfigurations": past_the_maximum }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"one past the published maximum\": expected HTTP 400, got {status} {code} with \
         {message:?}"
    );
}

#[tokio::test]
async fn a_batch_with_both_findings_states_both_sentences() {
    let emulator = Emulator::new();
    let absent = "remediation-no-such-rule";

    // The batch names a rule this account does not hold AND leaves out the parameters the
    // document requires, so the message accounts for both findings, the document-parameter
    // one first.
    let (status, code, message) = answered(
        &emulator,
        &put(
            absent,
            SNS_RUNBOOK,
            json!({ "AutomationAssumeRole": static_value(&role_arn()) }),
        ),
    )
    .await;
    let expected = format!(
        "{} {}",
        missing_parameters_sentence(absent),
        no_such_rule_sentence(absent)
    );
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (400, "InvalidParameterValueException", expected.as_str()),
        "case \"both findings\": expected {expected:?}, got {status} {code} with {message:?}"
    );
    let held = described(&emulator, absent).await;
    assert!(
        held.is_empty(),
        "case \"both findings\": a refused batch persists nothing, got {held:?}"
    );
}
