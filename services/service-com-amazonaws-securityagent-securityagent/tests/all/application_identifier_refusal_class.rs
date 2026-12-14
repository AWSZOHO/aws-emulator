// SPDX-License-Identifier: CC0-1.0

//! WHICH error class the SecurityAgent emulator names a refusal with, end to end over the
//! wire: the one a value that is no IDENTIFIER earns, and the one every other refusal of the
//! same operations keeps.
//!
//! The rule under test: a value outside the grammar an `applicationId` takes is refused,
//! ahead of any lookup, under the class this service's own input check raises
//! (`InvalidInputException`), named in the `x-amzn-errortype` header a `restJson1` client
//! resolves the error shape from and in the error body's own discriminator — while a refusal
//! the framework's CONSTRAINT walk raises, and one the service raises about the state a
//! request names, keep the `ValidationException` this model declares. Neither the status nor
//! the sentence moves with the class.
//!
//! Each case asserts that rule over a TABLE: the rows differ along the way a value misses the
//! grammar, which operation of the resource the request reaches, and which refusal channel
//! answered — the dimensions the rule generalises over. `crate::application_identity` owns
//! the status and the sentence of the same refusal; this suite owns the class.

use serde_json::{json, Value};
use service_com_amazonaws_securityagent_securityagent::service::identifier_refusal::INVALID_INPUT_EXCEPTION;
use service_com_amazonaws_securityagent_securityagent::state::{
    APPLICATION_ID_PATTERN, APPLICATION_ID_PREFIX, PROVISIONED_APPLICATION_ID_PREFIX,
};

use crate::support::{call, emulator, member, ok, Answer};

/// The class this model declares for a value its CONSTRAINT walk refuses
/// (`smithy_query(query="shape",shape="ValidationException")`: `@error client`, `@httpError
/// 400`), and so the one every refusal this rule does not own keeps.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The class a resource the account does not hold is reported under, the other refusal every
/// operation of this resource answers.
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";

/// Every operation that takes an `applicationId`, so the rule is asserted wherever the check
/// it governs runs (source: this crate's `OPERATIONS.md`, the `applicationId` member of
/// `GetApplication`, `UpdateApplication` and `DeleteApplication`).
const APPLICATION_ID_OPERATIONS: [&str; 3] =
    ["GetApplication", "UpdateApplication", "DeleteApplication"];

/// The ways a value misses the grammar the service publishes ([`APPLICATION_ID_PATTERN`]),
/// one row each: free text, the body with no class prefix, another class's prefix, a prefix
/// whose body is no uuid, the wrong case, a group of the wrong length, text around a
/// well-formed id, and no value at all.
fn values_outside_the_grammar() -> Vec<(&'static str, String)> {
    // A body carrying hexadecimal LETTERS, so the wrong-case row is a different value from
    // the well-formed one.
    let body = "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee";
    vec![
        ("free text", "not-an-application".to_string()),
        ("a bare uuid body", body.to_string()),
        (
            "the 32-hex form with neither prefix nor grouping",
            "e74b9fe8f93bf1510000000000000001".to_string(),
        ),
        ("another resource class's prefix", format!("as-{body}")),
        (
            "the class prefix with a body that is no uuid",
            format!("{APPLICATION_ID_PREFIX}not-a-uuid"),
        ),
        (
            "an uppercase body",
            format!("{APPLICATION_ID_PREFIX}{}", body.to_uppercase()),
        ),
        (
            "a first group one digit short",
            format!("{APPLICATION_ID_PREFIX}aaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee"),
        ),
        (
            "a well-formed id inside an ARN",
            format!(
                "arn:aws:securityagent:us-east-1:000000000000:application/\
                 {APPLICATION_ID_PREFIX}{body}"
            ),
        ),
        ("no value at all", String::new()),
    ]
}

/// The error class an answer names in the body's own discriminator, reduced to the bare shape
/// name the way a client resolves one.
fn class_in_body(answer: &Answer) -> String {
    answer
        .body
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// RULE: a value outside the grammar an `applicationId` takes is refused under the class this
/// service's own input check raises — 400 `InvalidInputException`, in the header and in the
/// body alike — on every operation that takes one, with the sentence that publishes the
/// pattern unchanged.
#[tokio::test]
async fn a_value_that_is_no_application_identifier_is_refused_as_bad_input() {
    let router = emulator();

    for (row, value) in values_outside_the_grammar() {
        for operation in APPLICATION_ID_OPERATIONS {
            let answer = call(&router, operation, &json!({"applicationId": &value})).await;
            let case = format!("{operation}, {row}");
            assert_eq!(
                answer.status, 400,
                "case {case:?}: expected HTTP 400, got {} ({}) with {}",
                answer.status, answer.error_code, answer.body
            );
            assert_eq!(
                answer.error_code, INVALID_INPUT_EXCEPTION,
                "case {case:?}: expected x-amzn-errortype to name \
                 {INVALID_INPUT_EXCEPTION:?}, got {:?} with {}",
                answer.error_code, answer.body
            );
            assert_eq!(
                class_in_body(&answer),
                INVALID_INPUT_EXCEPTION,
                "case {case:?}: expected the body to name {INVALID_INPUT_EXCEPTION:?}, got \
                 {:?} with {}",
                class_in_body(&answer),
                answer.body
            );
            assert_eq!(
                member(&answer.body, "message").as_deref(),
                Some(
                    format!(
                        "Application ID must follow pattern {APPLICATION_ID_PATTERN}, got: \
                         {value}"
                    )
                    .as_str()
                ),
                "case {case:?}: the sentence must not move with the class, got {}",
                answer.body
            );
        }
    }
}

/// RULE: only that refusal carries the class — a value the framework's constraint walk
/// refuses, a create the service refuses for the role it names, and a resource the account
/// does not hold each keep the class their own channel names, so a client that branches on
/// the error shape tells the two apart.
#[tokio::test]
async fn every_other_refusal_keeps_the_class_its_own_channel_names() {
    let router = emulator();

    // (case, operation, request, the status expected, the class expected)
    let rows: Vec<(&str, &str, Value, u16, &str)> = vec![
        (
            "a required member the request does not carry",
            "GetApplication",
            json!({}),
            400,
            VALIDATION_EXCEPTION,
        ),
        (
            "an update carrying no application id",
            "UpdateApplication",
            json!({"roleArn": "arn:aws:iam::000000000000:role/zwx"}),
            400,
            VALIDATION_EXCEPTION,
        ),
        (
            "a create that names no role to run as",
            "CreateApplication",
            json!({"idcInstanceArn": "arn:aws:sso:::instance/ssoins-zwx"}),
            400,
            VALIDATION_EXCEPTION,
        ),
        (
            "an application of this class the account does not hold",
            "GetApplication",
            json!({
                "applicationId":
                    format!("{APPLICATION_ID_PREFIX}99999999-8888-4777-8666-555555555555"),
            }),
            404,
            RESOURCE_NOT_FOUND_EXCEPTION,
        ),
        (
            "an application of the other admitted class the account does not hold",
            "UpdateApplication",
            json!({
                "applicationId":
                    format!(
                        "{PROVISIONED_APPLICATION_ID_PREFIX}99999999-8888-4777-8666-555555555555"
                    ),
            }),
            404,
            RESOURCE_NOT_FOUND_EXCEPTION,
        ),
    ];

    for (case, operation, request, status, class) in rows {
        let answer = call(&router, operation, &request).await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected HTTP {status}, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        assert_eq!(
            answer.error_code, class,
            "case {case:?}: expected x-amzn-errortype to name {class:?}, got {:?} with {}",
            answer.error_code, answer.body
        );
    }
}

/// RULE: naming the class changes nothing a request that is SERVED answers — a create, the
/// update it makes and the read that proves the update come back as they did, with no error
/// class named at all.
#[tokio::test]
async fn a_served_request_is_answered_with_no_error_class_at_all() {
    let router = emulator();

    let created = ok(
        &router,
        "CreateApplication",
        &json!({"roleArn": "arn:aws:iam::000000000000:role/zwx-first"}),
        "the created application",
    )
    .await;
    let id = member(&created, "applicationId")
        .unwrap_or_else(|| panic!("CreateApplication minted no id: {created}"));

    // The update is served on the id the create minted, and the read proves it took.
    let role = "arn:aws:iam::000000000000:role/zwx-updated";
    let updated = call(
        &router,
        "UpdateApplication",
        &json!({"applicationId": &id, "roleArn": role}),
    )
    .await;
    assert_eq!(
        updated.status, 200,
        "case the update: expected 200, got {} ({}) with {}",
        updated.status, updated.error_code, updated.body
    );
    assert!(
        updated.error_code.is_empty(),
        "case the update: a success names no error class, got {:?}",
        updated.error_code
    );
    assert_eq!(
        member(&updated.body, "applicationId").as_deref(),
        Some(id.as_str()),
        "case the update: expected the application's own id back, got {}",
        updated.body
    );

    let read = ok(
        &router,
        "GetApplication",
        &json!({"applicationId": &id}),
        "the updated application",
    )
    .await;
    assert_eq!(
        member(&read, "roleArn").as_deref(),
        Some(role),
        "case the read back: expected the stored role {role:?}, got {read}"
    );
}
