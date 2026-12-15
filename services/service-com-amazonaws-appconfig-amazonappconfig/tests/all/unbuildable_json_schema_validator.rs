// SPDX-License-Identifier: CC0-1.0

//! A `JSON_SCHEMA` validator whose `Content` is no JSON Schema document does not ADMIT a
//! configuration: the call it gates is refused.
//!
//! The rule under test, in one sentence: a `Validator`'s `Content` is "either the JSON Schema
//! content or the Amazon Resource Name (ARN) of an Lambda function"
//! (`smithy_query(query="doc",shape="Validator",member="Content")`) according to its `Type`,
//! so a `JSON_SCHEMA` entry holding text no JSON Schema can be built from leaves the
//! candidate configuration unchecked — and an operation AppConfig documents as validating a
//! configuration ("the configuration deployment or update can only proceed when the
//! configuration data is valid", `smithy_query(query="doc",shape="Validator")`) refuses that
//! call with `BadRequestException` (HTTP 400) instead of reporting the configuration valid.
//!
//! The table spans what the rule generalises over rather than the one recorded `Content`: the
//! FORM the unbuildable content takes — an ARN, prose, an empty document, truncated JSON, and
//! each JSON type that is not a schema (array, string, number), plus a well-formed schema that
//! names a resource outside its own document — beside the two controls that must stay as they
//! were: a schema that admits the candidate still answers the modelled 204, and a schema that
//! refuses it still answers the violation report.
//!
//! Every row drives real HTTP requests through the router the emulator's front door uses.

use serde_json::{json, Value};

use crate::appconfig_workflow::{
    account, create_application, create_environment, instant_deployment_strategy, json_call,
    router, Answer,
};
use crate::validate_configuration_verdict::{given_profile, given_version, validate_configuration};

/// The candidate configuration every row of the table is validated against: a well-formed
/// JSON document, so a refusal is about the validator's content and not about this.
const CANDIDATE: &[u8] = br#"{"enabled":true}"#;

/// A schema that admits any JSON document at all: the control that must keep answering 204.
const ANY_SCHEMA: &str = "{}";

/// A schema the candidate above does not satisfy: the control that must keep answering the
/// violation report rather than this suite's refusal.
const REFUSING_SCHEMA: &str = r#"{"type":"object","properties":{"enabled":{"type":"integer"}}}"#;

/// What a row expects of the `ValidateConfiguration` call its validator gates.
enum Expect {
    /// The validator is a schema and the candidate satisfies it.
    Admitted,
    /// The validator is no schema at all, so nothing checked the candidate.
    Unbuildable,
    /// The validator is a schema and the candidate violates it, which is reported as the
    /// bracketed finding about the violating node.
    Violation,
}

/// One row: the `Content` of the profile's single `JSON_SCHEMA` validator, and the verdict
/// the gated call must report for it.
struct Row {
    case: &'static str,
    content: String,
    expect: Expect,
}

/// The preamble AppConfig refuses with when it could not build a JSON schema from the
/// validator's content, carrying that content back to the caller that stored it.
fn unbuildable_opening(content: &str) -> String {
    format!("Could not build JSON schema from invalid input:\n {content}.")
}

/// Assert `answer` is the modelled empty 204.
fn assert_admitted(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status,
        204,
        "case {case:?}: the schema admits this candidate, so ValidateConfiguration must answer \
         the modelled 204, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
}

/// Assert `answer` is the modelled 400 refusal, carrying the content that gave the verdict.
/// `bracketed` says which reading of "invalid input" the message must carry: the bracketed
/// node report of a candidate the schema refused, or the account of what could not be built.
fn assert_refused(case: &str, answer: &Answer, content: &str, bracketed: bool) {
    assert_eq!(
        answer.status,
        400,
        "case {case:?}: ValidateConfiguration must answer the modelled 400, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    assert!(
        answer.error_code().contains("BadRequestException"),
        "case {case:?}: ValidateConfiguration must answer BadRequestException, got {:?}",
        answer.error_code()
    );
    let message = answer.string("Message").unwrap_or_default();
    let opening = unbuildable_opening(content);
    assert!(
        message.starts_with(&opening),
        "case {case:?}: the refusal must open with the preamble and the content that gave the \
         verdict, got {message:?}"
    );
    assert!(
        message.contains("Original error message:\n"),
        "case {case:?}: the refusal must carry the original error message, got {message:?}"
    );
    // The two readings of "invalid input" are told apart by what follows: a candidate the
    // schema REFUSED is reported as the bracketed finding about the violating node, and
    // content that is no schema carries the account of what could not be built instead.
    assert_eq!(
        message.ends_with(']') && message.contains("- parent node: "),
        bracketed,
        "case {case:?}: expected a bracketed node report: {bracketed}, got {message:?}"
    );
}

/// The verdict every call a profile's validators gate must report for content no JSON Schema
/// can be built from.
#[tokio::test]
async fn a_json_schema_validator_that_is_no_schema_refuses_the_configuration() {
    let router = router();
    let application = create_application(&router, "unbuildable").await;

    let rows = [
        Row {
            // The form the recording holds: a function ARN, which is what the OTHER
            // `ValidatorType` takes, pasted into a `JSON_SCHEMA` entry.
            case: "a Lambda function ARN where a schema belongs",
            content: format!("arn:aws:lambda:us-east-1:{}:function:validator", account()),
            expect: Expect::Unbuildable,
        },
        Row {
            case: "prose where a schema belongs",
            content: "enabled must be a boolean".to_string(),
            expect: Expect::Unbuildable,
        },
        Row {
            // `Validator$Content` is `length 0..32768`, so an empty document is a `Content`
            // the request may carry and no schema at all.
            case: "an empty document",
            content: String::new(),
            expect: Expect::Unbuildable,
        },
        Row {
            case: "truncated JSON",
            content: r#"{"type":"object""#.to_string(),
            expect: Expect::Unbuildable,
        },
        Row {
            case: "a JSON array",
            content: r#"["type","object"]"#.to_string(),
            expect: Expect::Unbuildable,
        },
        Row {
            case: "a JSON string",
            content: r#""object""#.to_string(),
            expect: Expect::Unbuildable,
        },
        Row {
            case: "a JSON number",
            content: "42".to_string(),
            expect: Expect::Unbuildable,
        },
        Row {
            case: "a schema naming a resource outside its own document",
            content: r#"{"$ref":"https://json-schema.invalid/replicas.json"}"#.to_string(),
            expect: Expect::Unbuildable,
        },
        Row {
            case: "a schema that admits the candidate",
            content: ANY_SCHEMA.to_string(),
            expect: Expect::Admitted,
        },
        Row {
            case: "a schema the candidate violates",
            content: REFUSING_SCHEMA.to_string(),
            expect: Expect::Violation,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        // One profile per row, so every row validates the first version of its own profile.
        // Resources are named by the row's index, because `Name` is `length 1..64`.
        let profile = given_profile(
            &router,
            case,
            &application,
            &format!("unbuildable-{index}"),
            &[row.content.as_str()],
        )
        .await;
        let version = given_version(&router, case, &application, &profile, CANDIDATE, None).await;

        let reported = validate_configuration(&router, &application, &profile, &version).await;
        match row.expect {
            Expect::Admitted => assert_admitted(case, &reported),
            Expect::Unbuildable => assert_refused(case, &reported, &row.content, false),
            Expect::Violation => assert_refused(case, &reported, &row.content, true),
        }
    }
}

/// The same validator gates the call that puts the configuration INTO SERVICE: a deployment
/// of a version no schema was applied to is refused too, and nothing is left behind.
#[tokio::test]
async fn a_json_schema_validator_that_is_no_schema_refuses_a_deployment() {
    let router = router();
    let application = create_application(&router, "unbuildable-deploy").await;
    let environment = create_environment(&router, &application, "production").await;
    let strategy = instant_deployment_strategy(&router, "unbuildable-now").await;
    let case = "a Lambda function ARN where a schema belongs";
    let content = format!("arn:aws:lambda:us-east-1:{}:function:validator", account());
    let profile = given_profile(
        &router,
        case,
        &application,
        "unbuildable-deployed",
        &[content.as_str()],
    )
    .await;
    let version = given_version(&router, case, &application, &profile, CANDIDATE, None).await;

    let started = json_call(
        &router,
        "POST",
        &format!("/applications/{application}/environments/{environment}/deployments"),
        &json!({
            "DeploymentStrategyId": strategy,
            "ConfigurationProfileId": profile,
            "ConfigurationVersion": version,
        }),
    )
    .await;
    assert_refused(case, &started, &content, false);

    let history = json_call(
        &router,
        "GET",
        &format!("/applications/{application}/environments/{environment}/deployments"),
        &Value::Null,
    )
    .await
    .json()["Items"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        history.is_empty(),
        "case {case:?}: a refused deployment must leave no deployment behind, got {history:?}"
    );
}
