// SPDX-License-Identifier: CC0-1.0

//! What a constraint refusal of this service QUOTES, and WHICH member it blames, end to end
//! over the wire.
//!
//! Every case drives the real wire path — an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the `restJson1` protocol and the boundary constraint
//! validation both run — and asserts the whole `message` of the 400, not just its status.
//!
//! The rules under test, each one rule about every member of every operation:
//!
//! * a clause about a COLLECTION member quotes the collection that member HELD, rendered the
//!   way a list renders — `[]` for an empty one, `[<element>, …]` for a populated one, with a
//!   structure element printed over every member its shape declares and an unset member as
//!   `null` — never a count of the items it carried;
//! * a constraint broken by a collection's ELEMENTS is reported ONCE, against the COLLECTION
//!   MEMBER, with the element shape's whole declared constraint set nested inside
//!   `Member must satisfy constraint: [ … ]` — never one violation per element position;
//! * the value a clause quotes is the one the request carried, WHOLE, however long it was;
//! * a member INSIDE a structure element is not a collection element: it keeps its own
//!   member path and its own single requirement.
//!
//! ```text
//! <N> validation error(s) detected: Value '<value>' at '<member path>' failed to satisfy
//! constraint: <requirement>
//! ```
//!
//! The rows differ along everything the rules generalise over: the operation, the binding the
//! collection arrived in (a body member, a query-bound list), the element type (a structure, a
//! string), which bound was broken (a minimum, a maximum), the size submitted (empty, one
//! element, one past a maximum) and the constraint class the elements broke (a `@pattern`, a
//! `@length`).
//!
//! Sources for the values written by hand here: the model —
//! `smithy_query(query="operation", operation="CreateApp,CreateDeployment,
//! DeleteEnvironmentVariables,StartCacheRevalidation,CreateNetworkConnector,UntagResource")`
//! and `smithy_query(query="shape", shape="DefaultEnvironmentsConfiguration,
//! DefaultEnvironmentConfiguration,EnvironmentPermissionsConfigRequest,CacheTagList,
//! EnvironmentVariableKeyList,TagKeyList,SecurityGroupIdList,Description")`.

use serde_json::{json, Value};

use crate::git_repository_file_read::{percent_encoded, Emulator};

/// A resource ARN this service's `ResourceArn` accepts (`@length` 20..512, no `@pattern`),
/// carrying no `/`, which a non-greedy `@httpLabel` could not.
const TAGGED_RESOURCE_ARN: &str = "arn:aws:amplifygen3:us-east-1:000000000000:app";

/// An execution role ARN inside `EnvironmentPermissionsConfigRequest`'s `@length` 20..2048.
const EXECUTION_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/amplify-demo";

/// A deployment id matching `DeploymentId`'s `@length` 10..10 and `^[a-z0-9]{10}$`.
const DEPLOYMENT_ID: &str = "d1e2p3l4o5";

/// The whole constraint set `EnvironmentVariableKey` declares, in the order a clause states
/// one: the `@length` maximum, its minimum, then the `@pattern` without the whole-value
/// anchors this service drops (`smithy_query(query="shape",
/// shape="EnvironmentVariableKeyList")`).
const ENVIRONMENT_VARIABLE_KEY_SET: &str = "Member must satisfy constraint: [Member must have \
                                            length less than or equal to 128, Member must have \
                                            length greater than or equal to 1, Member must \
                                            satisfy regular expression pattern: \
                                            [a-zA-Z]([a-zA-Z0-9_])*]";

/// The same, for `TagKey` (`smithy_query(query="shape", shape="TagKeyList")`).
const TAG_KEY_SET: &str = r"Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\p{L}\p{Z}\p{N}_.:/=+\-@]*]";

/// One case: a request carrying exactly one offending value.
struct Case {
    /// What the case is, for an assertion to name.
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// The value the clause quotes.
    value: String,
    /// The member path the clause names.
    at: &'static str,
    /// The requirement the clause states.
    requirement: String,
}

/// The whole message AWS words for ONE violated constraint.
fn expected_message(value: &str, at: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{at}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// One `DefaultEnvironmentsConfiguration` entry, and its rendering inside a quoted
/// collection: the shape's name over every member the shape declares, in declaration order,
/// with the ones this request leaves unset stated as `null`.
fn default_environment(environment_type: &str) -> (Value, String) {
    (
        json!({
            "EnvironmentType": environment_type,
            "EnvironmentPermissionsConfig": {"ExecutionRoleArn": EXECUTION_ROLE_ARN},
        }),
        format!(
            "DefaultEnvironmentConfiguration(environmentType={environment_type}, \
             environmentPermissionsConfig=EnvironmentPermissionsConfigRequest(\
             executionRoleArn={EXECUTION_ROLE_ARN}, permissionMode=null), \
             environmentNetworkConfig=null, backend=null)"
        ),
    )
}

/// Every collection binding and every constraint class this suite drives.
fn cases() -> Vec<Case> {
    let (production, rendered_production) = default_environment("PRODUCTION");
    vec![
        Case {
            case: "CreateApp: one structure element under the list's @length minimum of 2",
            method: "POST",
            path: "/apps".to_string(),
            body: Some(json!({
                "AppName": "demo",
                "DefaultEnvironmentsConfiguration": [production],
            })),
            value: format!("[{rendered_production}]"),
            at: "defaultEnvironmentsConfiguration",
            requirement: "Member must have length greater than or equal to 2".to_string(),
        },
        Case {
            case: "StartCacheRevalidation: an EMPTY list under its @length minimum of 1",
            method: "POST",
            path: "/runtime/start-cache-revalidation".to_string(),
            body: Some(json!({
                "AppName": "demo",
                "EnvironmentName": "production",
                "DeploymentId": DEPLOYMENT_ID,
                "CacheTags": [],
            })),
            value: "[]".to_string(),
            at: "cacheTags",
            requirement: "Member must have length greater than or equal to 1".to_string(),
        },
        Case {
            case: "CreateNetworkConnector: a list of strings one past its @length maximum of 5",
            method: "POST",
            path: "/network-connectors".to_string(),
            body: Some(json!({
                "NetworkConnectorName": "connector-one",
                "SubnetIds": ["subnet-00000000001"],
                "SecurityGroupIds": [
                    "sg-00000000001",
                    "sg-00000000002",
                    "sg-00000000003",
                    "sg-00000000004",
                    "sg-00000000005",
                    "sg-00000000006",
                ],
                "NetworkConnectorRoleArn": "arn:aws:iam::000000000000:role/connector",
            })),
            value: "[sg-00000000001, sg-00000000002, sg-00000000003, sg-00000000004, \
                    sg-00000000005, sg-00000000006]"
                .to_string(),
            at: "securityGroupIds",
            requirement: "Member must have length less than or equal to 5".to_string(),
        },
        Case {
            case: "DeleteEnvironmentVariables: an element of a query-bound list breaking its \
                   @pattern",
            method: "DELETE",
            path: format!(
                "/apps/demo/environments/production/environment-variables?keys={}",
                percent_encoded("9_STARTS_WITH_DIGIT")
            ),
            body: None,
            value: "[9_STARTS_WITH_DIGIT]".to_string(),
            at: "keys",
            requirement: ENVIRONMENT_VARIABLE_KEY_SET.to_string(),
        },
        Case {
            case: "UntagResource: an element of another query-bound list, breaking another \
                   element shape's @pattern",
            method: "DELETE",
            path: format!(
                "/tags/{TAGGED_RESOURCE_ARN}?tagKeys={}",
                percent_encoded("theme#one")
            ),
            body: None,
            value: "[theme#one]".to_string(),
            at: "tagKeys",
            requirement: TAG_KEY_SET.to_string(),
        },
        Case {
            case: "DeleteEnvironmentVariables: an element of the same list breaking its \
                   @length maximum of 128",
            method: "DELETE",
            path: format!(
                "/apps/demo/environments/production/environment-variables?keys={}",
                percent_encoded(&"K".repeat(129))
            ),
            body: None,
            value: format!("[{}]", "K".repeat(129)),
            at: "keys",
            requirement: ENVIRONMENT_VARIABLE_KEY_SET.to_string(),
        },
        Case {
            case: "UpdateEnvironment: two structure elements past the list's @length maximum \
                   of 1, each printing the members of the structure it nests",
            method: "PATCH",
            path: "/apps/demo/environments/production".to_string(),
            body: Some(json!({
                "WafLogConfigs": [
                    {"CloudWatchLogsConfig": {"Status": "ENABLED"}},
                    {"S3Config": {"Status": "DISABLED", "Scope": "BLOCKED_ONLY"}},
                ],
            })),
            value: "[WafLogConfigRequest(cloudWatchLogsConfig=\
                    WafCloudWatchLogsDeliveryConfigRequest(status=ENABLED, samplingRate=null, \
                    scope=null), s3Config=null), WafLogConfigRequest(cloudWatchLogsConfig=null, \
                    s3Config=WafS3DeliveryConfigRequest(status=DISABLED, samplingRate=null, \
                    scope=BLOCKED_ONLY, bucketArn=null))]"
                .to_string(),
            at: "wafLogConfigs",
            requirement: "Member must have length less than or equal to 1".to_string(),
        },
        Case {
            case: "CreateDeployment: a string one character past its @length maximum of 256",
            method: "POST",
            path: "/apps/demo/environments/production/deployments".to_string(),
            body: Some(json!({"Description": "a".repeat(257)})),
            value: "a".repeat(257),
            at: "description",
            requirement: "Member must have length less than or equal to 256".to_string(),
        },
        Case {
            case: "PutEnvironmentVariables: a member INSIDE a structure element keeps its own \
                   path and its own requirement",
            method: "PUT",
            path: "/apps/demo/environments/production/environment-variables".to_string(),
            body: Some(json!({
                "EnvironmentVariables": [{
                    "Key": "9THEME",
                    "Value": "dark",
                    "Type": "PLAINTEXT",
                }],
            })),
            value: "9THEME".to_string(),
            at: "environmentVariables.1.member.key",
            requirement: "Member must satisfy regular expression pattern: \
                          [a-zA-Z]([a-zA-Z0-9_])*"
                .to_string(),
        },
    ]
}

/// RULE: the clause states the value the request carried — a collection as its bracketed
/// elements, a string whole — at the member AWS blames, with the requirement that member has
/// to satisfy.
#[tokio::test]
async fn a_constraint_refusal_quotes_the_submitted_value_at_the_member_it_blames() {
    let emulator = Emulator::new();
    for Case {
        case,
        method,
        path,
        body,
        value,
        at,
        requirement,
    } in cases()
    {
        let reply = emulator.send_with(method, &path, body.as_ref()).await;
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected HTTP 400 ValidationException, got {} {:?} {:?}",
            reply.status,
            reply.error_code,
            reply.body
        );
        let actual = reply.message();
        assert_eq!(
            actual,
            expected_message(&value, at, &requirement),
            "case {case:?}: expected the submitted value at {at:?}, got {actual:?}"
        );
    }
}

/// RULE, stated as what a message may NOT carry: neither the walk's own count of a
/// collection's items nor its elision of an over-long value is wire text this service emits,
/// and a constraint an element broke is never reported at an element position.
#[tokio::test]
async fn no_refusal_states_a_count_an_elision_or_an_element_position() {
    let emulator = Emulator::new();
    for Case {
        case,
        method,
        path,
        body,
        at,
        ..
    } in cases()
    {
        let reply = emulator.send_with(method, &path, body.as_ref()).await;
        let message = reply.message();
        for forbidden in [" items'", " entries'", " bytes]"] {
            assert!(
                !message.contains(forbidden),
                "case {case:?}: expected no {forbidden:?} in the message, got {message:?}"
            );
        }
        // Only the row about a member inside a structure element names a position at all.
        if !at.contains(".member.") {
            assert!(
                !message.contains(".member'"),
                "case {case:?}: expected the collection member to be blamed, got {message:?}"
            );
        }
    }
}

/// RULE: a member the model marks `@sensitive` is the one member a clause states no value
/// for — the value is a secret the caller sent, so the clause names the member and the
/// requirement and nothing else — and the collection holding one is not quoted either.
#[tokio::test]
async fn a_sensitive_members_value_is_never_quoted() {
    let emulator = Emulator::new();
    // `EnvironmentVariableInput$Value` is `@length` 1..4096 and `@sensitive`
    // (`smithy_query(query="shape", shape="EnvironmentVariableValue")`), so a value that
    // breaks the bound is refused without being echoed.
    let secret = "s".repeat(4097);
    let reply = emulator
        .send_with(
            "PUT",
            "/apps/demo/environments/production/environment-variables",
            Some(&json!({
                "EnvironmentVariables": [{
                    "Key": "THEME",
                    "Value": secret,
                    "Type": "PLAINTEXT",
                }],
            })),
        )
        .await;
    assert_eq!(
        (reply.status, reply.error_code.as_str()),
        (400, "ValidationException"),
        "case \"an over-long sensitive value\": expected HTTP 400 ValidationException, got {} {:?}",
        reply.status,
        reply.body
    );
    let message = reply.message();
    assert_eq!(
        message,
        "1 validation error detected: Value at 'environmentVariables.1.member.value' failed to \
         satisfy constraint: Member must have length less than or equal to 4096",
        "case \"an over-long sensitive value\": expected the member and the requirement alone, \
         got {message:?}"
    );
    assert!(
        !message.contains(&secret[..32]),
        "case \"an over-long sensitive value\": expected none of the value in the message, got \
         {message:?}"
    );
}

/// RULE: only the RENDERING of a refusal changed — what is ACCEPTED is still exactly what the
/// model declares. A collection at its bound, and a string at its `@length` maximum, pass
/// validation, so whatever answers them is never a `ValidationException`.
#[tokio::test]
async fn a_value_inside_its_bound_is_not_refused() {
    let emulator = Emulator::new();
    let (production, _) = default_environment("PRODUCTION");
    let (preview, _) = default_environment("PREVIEW");
    let accepted: [(&str, &str, &str, Option<Value>); 4] = [
        (
            "a list of exactly the two elements its @length admits",
            "POST",
            "/apps",
            Some(json!({
                "AppName": "demo",
                "DefaultEnvironmentsConfiguration": [production, preview],
            })),
        ),
        (
            "a string of exactly the 256 characters its @length admits",
            "POST",
            "/apps/demo/environments/production/deployments",
            Some(json!({"Description": "a".repeat(256)})),
        ),
        (
            "a list of exactly the five elements its @length admits",
            "POST",
            "/network-connectors",
            Some(json!({
                "NetworkConnectorName": "connector-one",
                "SubnetIds": ["subnet-00000000001"],
                "SecurityGroupIds": [
                    "sg-00000000001",
                    "sg-00000000002",
                    "sg-00000000003",
                    "sg-00000000004",
                    "sg-00000000005",
                ],
                "NetworkConnectorRoleArn": "arn:aws:iam::000000000000:role/connector",
            })),
        ),
        (
            "a query-bound list whose element satisfies every constraint of its shape",
            "DELETE",
            "/apps/demo/environments/production/environment-variables?keys=THEME",
            None,
        ),
    ];
    for (case, method, path, body) in accepted {
        let reply = emulator.send_with(method, path, body.as_ref()).await;
        assert_ne!(
            reply.error_code, "ValidationException",
            "case {case:?}: expected no constraint refusal, got {} {:?}",
            reply.status,
            reply.message()
        );
    }
}
