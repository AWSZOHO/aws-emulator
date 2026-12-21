// SPDX-License-Identifier: CC0-1.0

//! WHO may place a remediation exception: the account, for the remediation IT created.
//!
//! The rule under test: **a remediation configuration an AWS SERVICE created is
//! maintained by that service (`RemediationConfiguration$CreatedByService`), so it is
//! SERVICE-LINKED and the account has no exception to place against it —
//! `PutRemediationExceptions` for such a rule is refused 400
//! `InsufficientPermissionsException` with the fixed service-linked sentence and nothing
//! is stored, while the same call against a remediation the account created itself is
//! taken.** A conformance pack's deployment is what creates such a configuration here: it
//! deploys the remediation its template declares through Config's own service-linked role.
//!
//! Every case drives the emulator the way a client does, through the same
//! `MultiServiceRouter` the production router builds, over a TABLE of inputs rather than
//! one recorded call: the rows differ along how many resource keys one request carries and
//! along the resource type and id each key names, with the account's own remediation as
//! the control on every row — the ONLY difference between the two calls of a row is who
//! created the remediation.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::state::{
    conformance_pack_rule_name, CONFORMANCE_PACK_SERVICE_PRINCIPAL,
};

use crate::config_setup_and_rule_loop::{
    managed_rule, with_recorder_and_channel, with_verdicts, Emulator,
};

/// How Config words the refusal of a remediation exception asked for against a
/// service-linked remediation configuration: FIXED text carrying no part of the request,
/// the missing space before `RemediationConfigurations` included.
const SERVICE_LINKED_DENIED_MESSAGE: &str =
    "RemediationExceptions are not allowed to be put for \
     service-linkedRemediationConfigurations";

/// The error this refusal is modelled as (`smithy_query(query="operation",
/// operation="PutRemediationExceptions")` declares `InsufficientPermissionsException`,
/// client, httpError 400, beside `InvalidParameterValueException`).
const INSUFFICIENT_PERMISSIONS: &str = "InsufficientPermissionsException";

/// The two resource types a conformance pack template declares, as `PutConformancePack`
/// documents them ("a YAML template with two resource types: Config rule
/// (AWS::Config::ConfigRule) and remediation action
/// (AWS::Config::RemediationConfiguration)").
const CONFIG_RULE_TYPE: &str = "AWS::Config::ConfigRule";
/// See [`CONFIG_RULE_TYPE`].
const REMEDIATION_TYPE: &str = "AWS::Config::RemediationConfiguration";

/// The one `RemediationTargetType` the model declares, and an automation document of the
/// kind its `TargetId` names ("the target ID is the name of the SSM document").
const TARGET_TYPE: &str = "SSM_DOCUMENT";
/// See [`TARGET_TYPE`].
const TARGET_DOCUMENT: &str = "AWS-ConfigureS3BucketVersioning";

/// The `ComplianceType` a resource has to be placed at for an exception to be generated
/// for it ("Placing an exception can only be performed on resources that are
/// NON_COMPLIANT").
const NON_COMPLIANT: &str = "NON_COMPLIANT";

/// The name the template gives the rule the pack deploys, before the deployment suffixes
/// it with the pack's id.
const DECLARED_RULE: &str = "pack-governed";

/// The Config rule the ACCOUNT creates and remediates itself: the control.
const OWN_RULE: &str = "account-governed";

/// How long a poll waits for the deployment the clock owes: many spans' worth of slack,
/// not a span the behaviour depends on.
const DEPLOYMENT_BUDGET: Duration = Duration::from_secs(30);

/// How long a poll waits between two reads.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// A YAML template declaring one Config rule and the remediation action that remediates
/// it, which is what makes the deployment create a service-linked remediation
/// configuration.
fn template() -> String {
    format!(
        "Resources:\n  Rule:\n    Type: {CONFIG_RULE_TYPE}\n    Properties:\n      \
         ConfigRuleName: {DECLARED_RULE}\n      Source:\n        Owner: AWS\n        \
         SourceIdentifier: S3_BUCKET_VERSIONING_ENABLED\n  TheFix:\n    Type: \
         {REMEDIATION_TYPE}\n    Properties:\n      ConfigRuleName: {DECLARED_RULE}\n      \
         TargetType: {TARGET_TYPE}\n      TargetId: {TARGET_DOCUMENT}\n      Automatic: \
         false\n"
    )
}

/// A resource key naming both members, which is what identifies a resource in Config.
fn key(resource_type: &str, resource_id: &str) -> Value {
    json!({ "ResourceType": resource_type, "ResourceId": resource_id })
}

/// The `PutRemediationExceptions` body for `rule` over `keys`.
fn put(rule: &str, keys: &[Value]) -> Value {
    json!({
        "ConfigRuleName": rule,
        "ResourceKeys": keys,
        "Message": "reviewed by the platform team",
    })
}

/// Deploy a conformance pack that owns a remediation, and answer the name Config gave the
/// rule its deployment created.
async fn deployed_pack_rule(case: &str, emulator: &Emulator, pack: &str) -> String {
    emulator
        .ok(
            "PutConformancePack",
            &json!({ "ConformancePackName": pack, "TemplateBody": template() }),
        )
        .await;
    let deadline = Instant::now() + DEPLOYMENT_BUDGET;
    loop {
        let status = emulator
            .ok(
                "DescribeConformancePackStatus",
                &json!({ "ConformancePackNames": [pack] }),
            )
            .await;
        let detail = &status["ConformancePackStatusDetails"][0];
        if detail["ConformancePackState"] == json!("CREATE_COMPLETE") {
            let id = detail["ConformancePackId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected the pack's id, got {status}"));
            return conformance_pack_rule_name(DECLARED_RULE, id);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the pack's deployment to settle, last read {status}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Give the account's own rule `rule` the remediation configuration an exception exempts a
/// resource from.
async fn with_own_remediation(emulator: &Emulator, rule: &str) {
    emulator
        .ok(
            "PutRemediationConfigurations",
            &json!({
                "RemediationConfigurations": [{
                    "ConfigRuleName": rule,
                    "TargetType": TARGET_TYPE,
                    "TargetId": TARGET_DOCUMENT,
                }],
            }),
        )
        .await;
}

/// What `CreatedByService` the account's read reports for `rule`'s remediation
/// configuration.
async fn created_by_service(emulator: &Emulator, rule: &str) -> Option<String> {
    let body = emulator
        .ok(
            "DescribeRemediationConfigurations",
            &json!({ "ConfigRuleNames": [rule] }),
        )
        .await;
    body["RemediationConfigurations"][0]["CreatedByService"]
        .as_str()
        .map(str::to_string)
}

/// The `(ResourceType, ResourceId)` pairs of every exception `rule` holds.
async fn exceptions_of(emulator: &Emulator, rule: &str) -> Vec<(String, String)> {
    let body = emulator
        .ok(
            "DescribeRemediationExceptions",
            &json!({ "ConfigRuleName": rule }),
        )
        .await;
    let mut held: Vec<(String, String)> = body["RemediationExceptions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|exception| {
            let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
            (text(&exception["ResourceType"]), text(&exception["ResourceId"]))
        })
        .collect();
    held.sort();
    held
}

/// Record `rule`'s own NON_COMPLIANT verdict about every resource `keys` names, which is
/// what an accepted put resolves its keys against.
fn found_non_compliant(emulator: &Emulator, rule: &str, keys: &[Value]) {
    let resources: Vec<(String, String)> = keys
        .iter()
        .map(|named| {
            let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
            (text(&named["ResourceType"]), text(&named["ResourceId"]))
        })
        .collect();
    with_verdicts(emulator, rule, NON_COMPLIANT, &resources);
}

#[tokio::test]
async fn a_pack_owned_remediation_takes_no_exception_while_the_accounts_own_does() {
    // Rows differ along how many resources one request exempts and along the type and id
    // each key names, including the account-level type Config uses for the account itself.
    let rows: [(&str, Vec<Value>); 3] = [
        ("the account itself", vec![key("AWS::::Account", "000000000000")]),
        ("one bucket", vec![key("AWS::S3::Bucket", "the-logs-bucket")]),
        (
            "two resources of different types",
            vec![
                key("AWS::EC2::Volume", "vol-0abc"),
                key("AWS::S3::Bucket", "another-bucket"),
            ],
        ),
    ];

    for (case, keys) in rows {
        let emulator = Emulator::new();
        with_recorder_and_channel(&emulator).await;

        // The rule a conformance pack deployed, with the remediation that deployment
        // created for it.
        let pack_rule = deployed_pack_rule(case, &emulator, "governing-pack").await;
        // The rule the account created and remediated itself.
        emulator.ok("PutConfigRule", &managed_rule(OWN_RULE)).await;
        with_own_remediation(&emulator, OWN_RULE).await;

        // Both rules have found every resource the request names NON_COMPLIANT, so the
        // only thing that differs between the two calls below is who created the
        // remediation.
        found_non_compliant(&emulator, &pack_rule, &keys);
        found_non_compliant(&emulator, OWN_RULE, &keys);

        assert_eq!(
            created_by_service(&emulator, &pack_rule).await.as_deref(),
            Some(CONFORMANCE_PACK_SERVICE_PRINCIPAL),
            "case {case:?}: the pack's deployment created that remediation, which is what \
             CreatedByService reports"
        );
        assert_eq!(
            created_by_service(&emulator, OWN_RULE).await,
            None,
            "case {case:?}: a remediation the account created carries no CreatedByService"
        );

        // The pack-owned remediation: refused, and nothing stored.
        let (status, parsed) = emulator
            .call("PutRemediationExceptions", &put(&pack_rule, &keys))
            .await;
        assert_eq!(
            (
                status,
                parsed["__type"].as_str().unwrap_or_default(),
                parsed["message"].as_str().unwrap_or_default(),
            ),
            (400, INSUFFICIENT_PERMISSIONS, SERVICE_LINKED_DENIED_MESSAGE),
            "case {case:?}: expected the modelled refusal, got {status} {parsed}"
        );
        assert_eq!(
            exceptions_of(&emulator, &pack_rule).await,
            Vec::new(),
            "case {case:?}: a refused put stores no exception at all"
        );

        // The account's own remediation: taken, for exactly the same keys.
        let answered = emulator
            .ok("PutRemediationExceptions", &put(OWN_RULE, &keys))
            .await;
        assert_eq!(
            answered["FailedBatches"],
            json!([]),
            "case {case:?}: every key the request named took an exception, got {answered}"
        );
        let mut expected: Vec<(String, String)> = keys
            .iter()
            .map(|named| {
                let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
                (text(&named["ResourceType"]), text(&named["ResourceId"]))
            })
            .collect();
        expected.sort();
        assert_eq!(
            exceptions_of(&emulator, OWN_RULE).await,
            expected,
            "case {case:?}: the account's own rule holds an exception per key it named"
        );
    }
}
