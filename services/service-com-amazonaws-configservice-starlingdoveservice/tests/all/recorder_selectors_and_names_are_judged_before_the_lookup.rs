// SPDX-License-Identifier: CC0-1.0

//! The PRECONDITIONS this service applies to the value a request names a resource by,
//! before it looks that resource up, end to end over the wire.
//!
//! The rules pinned here, each over a TABLE of inputs rather than one recorded call:
//!
//! 1. a value at a member carrying a Config RULE NAME is held to the characters Config
//!    writes rule names with, and one written with anything else is a request-validation
//!    refusal quoting the value at that member — never a rule this account does not hold —
//!    wherever such a member travels;
//! 2. the configuration-HISTORY read answers about the resource KEY it was given: a
//!    resource type it holds no configuration item under is a resource it has not
//!    discovered, whatever that type name is, rather than a value set it refuses;
//! 3. an operation that names ONE configuration recorder by ARN parses that ARN before the
//!    lookup, and refuses a value that is no configuration recorder ARN as not valid rather
//!    than reporting the recorder as absent;
//! 4. an operation that resolves a configuration recorder from a `ServicePrincipal` refuses
//!    a principal that links no recorder at all, instead of answering about the recorders
//!    the request did not ask for.
//!
//! Every case drives the emulator the way a client does — an `awsJson1_1` `POST /` through
//! the same `MultiServiceRouter` the production router builds — reusing the `Emulator`
//! harness `config_setup_and_rule_loop` defines.

use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::state;

use crate::config_setup_and_rule_loop::{recorder_request, Emulator, ROLE_ARN};

/// The expression Config advertises for a member carrying a Config rule name, written out
/// here rather than read from the service's own constant so this suite PINS it.
const RULE_NAME_EXPRESSION: &str = "[A-Za-z0-9_-]+";

/// A resource type the modelled `ResourceType` value set carries
/// (`smithy_query(query="shape", shape="ResourceType")`).
const S3_BUCKET: &str = "AWS::S3::Bucket";

/// The sentence the recorder-describe surface refuses an `Arn` that is no configuration
/// recorder ARN with, written out for the same reason as [`RULE_NAME_EXPRESSION`].
const RECORDER_ID_NOT_VALID: &str = "The configuration recorder id is not valid.";

/// The sentence the resource-type association surface refuses a
/// `ConfigurationRecorderArn` that is no configuration recorder ARN with.
const RECORDER_ARN_NOT_VALID: &str = "The configuration recorder arn provided is not valid.";

/// The sentence a recorder read refuses a `ServicePrincipal` that links no configuration
/// recorder with.
const UNRESOLVABLE_PRINCIPAL: &str =
    "The service principal of the configuration recorder you entered cannot be found. \
     Verify the configuration recorder service principal, and try again.";

/// Call `operation` and answer the status, the error code and the message of the refusal.
async fn refusal(emulator: &Emulator, operation: &str, body: &Value) -> (u16, String, String) {
    let (status, parsed) = emulator.call(operation, body).await;
    let code = parsed["__type"]
        .as_str()
        .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
        .unwrap_or_else(|| format!("<no __type in {parsed}>"));
    let message = parsed["message"].as_str().unwrap_or("<no message>").to_string();
    (status, code, message)
}

/// The envelope and clause a request-validation refusal of `name` at `configRuleName`
/// carries, written out here so this suite pins the template rather than restating it.
fn rule_name_clause(name: &str) -> String {
    format!(
        "1 validation error detected: Value '{name}' at 'configRuleName' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {RULE_NAME_EXPRESSION}"
    )
}

/// One request per operation that names ONE Config rule by a `ConfigRuleName` member and
/// judges that name BEFORE its lookup (`smithy_query(query="operation", operation=<each
/// below>)`: every one of them declares the member against the `ConfigRuleName` shape).
///
/// `StartRemediationExecution` is NOT among them: it resolves the rule's remediation
/// configuration and answers a name it holds none for with the precondition its model
/// documents, which `remediation_execution` drives.
fn requests_naming_a_rule(name: &str) -> Vec<(&'static str, Value)> {
    // The resource-key shape the remediation-exception operations take, with the member
    // names its own shape declares (`smithy_query(query="shape",
    // shape="RemediationExceptionResourceKey")`).
    let exception_keys = json!([{ "ResourceType": S3_BUCKET, "ResourceId": "config-bucket" }]);
    vec![
        ("DeleteConfigRule", json!({ "ConfigRuleName": name })),
        ("GetCustomRulePolicy", json!({ "ConfigRuleName": name })),
        (
            "PutExternalEvaluation",
            json!({
                "ConfigRuleName": name,
                "ExternalEvaluation": {
                    "ComplianceResourceType": "AWS::::Account",
                    "ComplianceResourceId": emulator_server::emulator_account_id(),
                    "ComplianceType": "COMPLIANT",
                    "OrderingTimestamp": 1_767_225_600,
                },
            }),
        ),
        (
            "DeleteRemediationConfiguration",
            json!({ "ConfigRuleName": name }),
        ),
        (
            "PutRemediationExceptions",
            json!({ "ConfigRuleName": name, "ResourceKeys": exception_keys }),
        ),
        (
            "DeleteRemediationExceptions",
            json!({ "ConfigRuleName": name, "ResourceKeys": exception_keys }),
        ),
        (
            "DescribeRemediationExceptions",
            json!({ "ConfigRuleName": name }),
        ),
        (
            "DescribeRemediationExecutionStatus",
            json!({ "ConfigRuleName": name }),
        ),
        (
            "GetAggregateComplianceDetailsByConfigRule",
            json!({
                "ConfigurationAggregatorName": "org-wide",
                "ConfigRuleName": name,
                "AccountId": emulator_server::emulator_account_id(),
                "AwsRegion": "us-east-1",
            }),
        ),
    ]
}

#[tokio::test]
async fn a_rule_name_outside_configs_character_set_is_refused_before_the_lookup() {
    let emulator = Emulator::new();

    // Rows differ along HOW the name misses the character rule: an embedded space,
    // leading padding, trailing padding, padding on both sides, a dot, a colon, a slash
    // and a non-ASCII letter. The model's own `@pattern` (`\S`) admits every one of them,
    // so each is refused by the rule the service applies rather than by the boundary.
    for name in [
        "my rule", " rule", "rule ", "  rule  ", "norule.dotted", "rule:one", "rule/one", "règle",
    ] {
        let expected = rule_name_clause(name);
        for (operation, body) in requests_naming_a_rule(name) {
            let case = format!("{operation} carrying {name:?}");
            let (status, code, message) = refusal(&emulator, operation, &body).await;
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (400, "ValidationException", expected.as_str()),
                "case {case:?}: expected the request-validation refusal {expected:?}, got \
                 {status} {code} with {message:?}"
            );
        }
    }

    // The control: a WELL-FORMED name no rule exists under reaches the lookup, which
    // answers about the rule rather than about the characters — so the rows above are
    // refused for what they were written with.
    for name in ["well-formed_rule-1", "RULE1"] {
        for (operation, body) in requests_naming_a_rule(name) {
            let case = format!("{operation} carrying {name:?}");
            let (status, code, message) = refusal(&emulator, operation, &body).await;
            assert!(
                !message.contains("regular expression pattern"),
                "case {case:?}: a well-formed name earns no pattern clause, got {status} \
                 {code} with {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_configuration_history_read_refuses_about_the_resource_key_it_was_given() {
    let emulator = Emulator::new();

    // Rows differ along the resource type named: one the modelled value set carries, a
    // CloudFormation registry type name it does not carry, a type of a service Config
    // records whose type the snapshot does not list, a mis-cased type, and a value that is
    // no type name at all. Config holds no configuration item under any of them for the id
    // sent, so each is the resource this read has not discovered.
    for resource_type in [
        S3_BUCKET,
        "Sim2Real::FidelityProbe::Widget",
        "AWS::SSM::Parameter",
        "aws::s3::bucket",
        "not-a-resource-type",
    ] {
        // The id varies with the type so no row reads back another row's resource.
        let resource_id = format!("absent-{}", resource_type.len());
        let case = format!("a history read for {resource_type:?}");
        let expected = format!(
            "Resource {resource_id} of resourceType:{resource_type} is unknown or has not \
             been discovered"
        );
        let (status, code, message) = refusal(
            &emulator,
            "GetResourceConfigHistory",
            &json!({ "resourceType": resource_type, "resourceId": resource_id }),
        )
        .await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "ResourceNotDiscoveredException", expected.as_str()),
            "case {case:?}: expected the undiscovered-resource refusal, got {status} {code} \
             with {message:?}"
        );
    }
}

/// Values that are no configuration recorder ARN, each missing the form a different way.
fn malformed_recorder_arns() -> Vec<(&'static str, String)> {
    let account = emulator_server::emulator_account_id();
    vec![
        ("no ARN at all", "default".to_string()),
        (
            "too few ARN fields",
            format!("arn:aws:config:us-east-1:{account}"),
        ),
        (
            "another service's ARN",
            format!("arn:aws:s3:us-east-1:{account}:configuration-recorder/default/cr-1"),
        ),
        (
            "another resource type of this service",
            format!("arn:aws:config:us-east-1:{account}:connector/azure-tenant"),
        ),
        (
            "no recorder id segment",
            format!("arn:aws:config:us-east-1:{account}:configuration-recorder/default"),
        ),
        (
            "an empty recorder id",
            format!("arn:aws:config:us-east-1:{account}:configuration-recorder/default/"),
        ),
        (
            "a recorder id carrying a character no assigned id carries",
            format!("arn:aws:config:us-east-1:{account}:configuration-recorder/default/cr 1"),
        ),
        (
            "a recorder id past the identifier bound",
            format!(
                "arn:aws:config:us-east-1:{account}:configuration-recorder/default/{}",
                "a".repeat(257)
            ),
        ),
        (
            "no Region",
            format!("arn:aws:config::{account}:configuration-recorder/default/cr-1"),
        ),
    ]
}

#[tokio::test]
async fn a_value_that_is_no_recorder_arn_is_refused_as_not_valid() {
    let emulator = Emulator::new();

    // Each surface states the refusal as the service words it there: the association
    // surface about the ARN it was given, the describe surface about the recorder id
    // inside it. Rows differ along the operation and along how the value misses the ARN
    // form.
    let surfaces: [(&str, &str, &str); 4] = [
        (
            "AssociateResourceTypes",
            "ConfigurationRecorderArn",
            RECORDER_ARN_NOT_VALID,
        ),
        (
            "DisassociateResourceTypes",
            "ConfigurationRecorderArn",
            RECORDER_ARN_NOT_VALID,
        ),
        ("DescribeConfigurationRecorders", "Arn", RECORDER_ID_NOT_VALID),
        (
            "DescribeConfigurationRecorderStatus",
            "Arn",
            RECORDER_ID_NOT_VALID,
        ),
    ];

    for (operation, member, expected) in surfaces {
        for (how, arn) in malformed_recorder_arns() {
            let mut body = json!({ member: arn });
            if member == "ConfigurationRecorderArn" {
                body["ResourceTypes"] = json!([S3_BUCKET]);
            }
            let case = format!("{operation} with {how}");
            let (status, code, message) = refusal(&emulator, operation, &body).await;
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (400, "ValidationException", expected),
                "case {case:?}: expected {expected:?}, got {status} {code} with {message:?}"
            );
            assert!(
                !message.contains(&arn),
                "case {case:?}: the refusal quotes nothing of the value, got {message:?}"
            );
        }
    }

    // The control: a WELL-FORMED recorder ARN that names no recorder of this account
    // reaches the lookup, which reports the recorder as absent — so the rows above are
    // refused for the form of the value and not because no recorder exists.
    let absent = state::recorder_arn("us-east-1", "other", "cr-abc123");
    for (operation, member, _) in surfaces {
        let mut body = json!({ member: &absent });
        if member == "ConfigurationRecorderArn" {
            body["ResourceTypes"] = json!([S3_BUCKET]);
        }
        let case = format!("{operation} with a well-formed ARN naming no recorder");
        let (status, code, message) = refusal(&emulator, operation, &body).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "NoSuchConfigurationRecorderException"),
            "case {case:?}: expected the recorder to be reported absent, got {status} {code} \
             with {message:?}"
        );
    }
}

#[tokio::test]
async fn a_service_principal_that_links_no_recorder_is_refused_about_the_principal() {
    let emulator = Emulator::new();
    // A recorder of this account, so the reads below have something to report and an
    // empty answer cannot pass for a filtered one.
    emulator
        .ok(
            "PutConfigurationRecorder",
            &recorder_request(json!({ "roleARN": ROLE_ARN })),
        )
        .await;

    // Rows differ along the service the principal names: another Amazon Web Services
    // service, a near-miss of a published principal carrying one label too many, a value
    // that is no service principal at all, and one of the characters the member's own
    // pattern admits. None of them names a service Config links a configuration recorder
    // to, so none of them resolves a recorder this account could be asked about.
    for principal in [
        "backup.amazonaws.com",
        "telemetry.observabilityadmin.amazonaws.com",
        "not-a-principal",
        "a+b=c,d.e@f-g",
    ] {
        for operation in [
            "DescribeConfigurationRecorders",
            "DescribeConfigurationRecorderStatus",
        ] {
            let case = format!("{operation} for {principal:?}");
            let (status, code, message) = refusal(
                &emulator,
                operation,
                &json!({ "ServicePrincipal": principal }),
            )
            .await;
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (400, "ValidationException", UNRESOLVABLE_PRINCIPAL),
                "case {case:?}: expected {UNRESOLVABLE_PRINCIPAL:?}, got {status} {code} with \
                 {message:?}"
            );
            assert!(
                !message.contains(principal),
                "case {case:?}: the refusal quotes nothing of the value, got {message:?}"
            );
        }
    }

    // The control: a principal Config DOES link a recorder for narrows the list instead —
    // empty while this account holds none of its recorders, and the recorder itself once
    // Config has created it.
    let linked = state::SERVICE_LINKED_PRINCIPALS[0];
    for operation in [
        "DescribeConfigurationRecorders",
        "DescribeConfigurationRecorderStatus",
    ] {
        let reported = emulator
            .ok(operation, &json!({ "ServicePrincipal": linked }))
            .await;
        let listed = reported
            .as_object()
            .and_then(|body| body.values().next())
            .and_then(Value::as_array)
            .map(Vec::len);
        assert_eq!(
            listed,
            Some(0),
            "case {operation:?}: a linkable principal with no recorder narrows to nothing, \
             got {reported}"
        );
    }
    emulator
        .ok(
            "PutServiceLinkedConfigurationRecorder",
            &json!({ "ServicePrincipal": linked }),
        )
        .await;
    for operation in [
        "DescribeConfigurationRecorders",
        "DescribeConfigurationRecorderStatus",
    ] {
        let reported = emulator
            .ok(operation, &json!({ "ServicePrincipal": linked }))
            .await;
        let listed = reported
            .as_object()
            .and_then(|body| body.values().next())
            .and_then(Value::as_array)
            .map(Vec::len);
        assert_eq!(
            listed,
            Some(1),
            "case {operation:?}: the recorder Config created for {linked:?} is reported, got \
             {reported}"
        );
    }
}
