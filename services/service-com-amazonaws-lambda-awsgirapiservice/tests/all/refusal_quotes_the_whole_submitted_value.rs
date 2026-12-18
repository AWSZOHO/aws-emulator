// SPDX-License-Identifier: CC0-1.0

//! What the VALUE half of a constraint refusal carries, however long the value is.
//!
//! The rule, one level above the recorded case (a resource policy a few times longer than
//! the member admits):
//!
//! > A validation refusal quotes the value the caller SUBMITTED, whole: `1 validation error
//! > detected: Value '<value>' at '<member>' failed to satisfy constraint: <requirement>`
//! > states the value as it was sent, whatever its length, and never a prefix of it with a
//! > marker standing for the rest.
//!
//! The rows differ along what the rule generalises over: how far past the member's own
//! maximum the value is — past what all clauses of one message carry by default — and which
//! member and operation carry it, so the rule is not one member's. The sizes at and just
//! past each member's own maximum are the rows of `refused_value_echo.rs`, which states the
//! same rule over the members whose maxima it spans.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, package_bytes, router_on, zip_file, Answer, ACCOUNT, REGION, ROLE,
};

/// The status a broken constraint is refused with, and the error shape it names.
const REFUSAL_STATUS: u16 = 400;
/// See [`REFUSAL_STATUS`].
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The modelled maximum of `PutResourcePolicyRequest$Policy`
/// (`smithy_query(query="operation", operation="PutResourcePolicy")`: `ResourcePolicy`,
/// length 1..20480).
const POLICY_MAXIMUM: usize = 20_480;

/// The modelled maximum of `AddPermissionRequest$StatementId`
/// (`smithy_query(query="operation", operation="AddPermission")`: `StatementId`, length
/// 1..100), the second member a row quotes an over-long value at.
const STATEMENT_ID_MAXIMUM: usize = 100;

/// The function every row addresses.
const FUNCTION: &str = "quoted-value-function";

/// The marker the framework's own shortened rendering carries, which an AWS message never
/// does: a clause that elides says how many bytes it dropped.
const ELISION_MARKER: &str = "... [";

/// The body text of an answer, for a failing assertion to report. A long value is the point
/// of these rows, so only the first part of a body is reported.
fn text(answer: &Answer) -> String {
    let body = String::from_utf8_lossy(&answer.body).to_string();
    match body.char_indices().nth(400) {
        Some((at, _)) => format!("{}…", &body[..at]),
        None => body,
    }
}

/// The `message` of a refusal, under either casing the JSON envelopes use.
fn message(answer: &Answer) -> String {
    answer
        .string("message")
        .or_else(|| answer.string("Message"))
        .unwrap_or_else(|| text(answer))
}

/// A value of exactly `length` bytes, made of the characters the members under test admit.
fn value_of(length: usize) -> String {
    "p".repeat(length)
}

/// The last characters of a message, which is what a failing assertion reports rather than a
/// value a row deliberately made long.
fn tail(message: &str) -> String {
    let kept = 80;
    match message.char_indices().nth(message.chars().count().saturating_sub(kept)) {
        Some((at, _)) => format!("…{}", &message[at..]),
        None => message.to_string(),
    }
}

/// Create the function every row addresses.
async fn given_function(router: &MultiServiceRouter) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup: the function must be created, got {} {}",
        created.status,
        text(&created)
    );
}

/// One refused write: how the value fails the member's maximum, and the request that carries
/// it.
struct Row {
    /// The case name.
    case: &'static str,
    /// The length of the value the request carries.
    length: usize,
    /// The member path the clause is stated at.
    member: &'static str,
    /// The maximum that member declares.
    maximum: usize,
    /// The method and URI of the request.
    method: &'static str,
    /// See [`Row::method`].
    uri: String,
    /// The body the value is carried in, built from the value.
    body: fn(&str) -> Value,
}

/// RULE: the clause quotes the submitted value whole, at every length and on every member.
#[tokio::test]
async fn a_constraint_refusal_quotes_the_whole_value_the_caller_sent() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router: MultiServiceRouter = router_on(&engine);
    given_function(&router).await;

    let function_arn = format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{FUNCTION}");
    let policy_uri = format!("/2026-07-09/resource-policy/{function_arn}");
    let permission_uri = format!("/2015-03-31/functions/{FUNCTION}/policy");

    let rows = [
        Row {
            // Exactly past what all clauses of one message carry together by default
            // (64 KiB), the second of the two shared ceilings a quoted value crosses.
            case: "a policy past the default per-message total",
            length: 64 * 1024 + 1,
            member: "policy",
            maximum: POLICY_MAXIMUM,
            method: "PUT",
            uri: policy_uri.clone(),
            body: |value| json!({ "Policy": value }),
        },
        Row {
            // The same rule on a member whose maximum is two orders of magnitude smaller,
            // and on another operation, so the sentence is not the policy member's own.
            case: "a statement id one byte past its maximum",
            length: STATEMENT_ID_MAXIMUM + 1,
            member: "statementId",
            maximum: STATEMENT_ID_MAXIMUM,
            method: "POST",
            uri: permission_uri.clone(),
            body: |value| {
                json!({
                    "StatementId": value,
                    "Action": "lambda:InvokeFunction",
                    "Principal": "s3.amazonaws.com",
                })
            },
        },
    ];

    for row in rows {
        let value = value_of(row.length);
        let answer = json_call(&router, row.method, &row.uri, &(row.body)(&value)).await;
        assert_eq!(
            answer.status,
            REFUSAL_STATUS,
            "case {:?}: expected {REFUSAL_STATUS}, got {} {}",
            row.case,
            answer.status,
            text(&answer)
        );
        assert!(
            answer.error_code().contains(VALIDATION_EXCEPTION),
            "case {:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
            row.case,
            answer.error_code()
        );
        let expected = format!(
            "1 validation error detected: Value '{value}' at '{}' failed to satisfy \
             constraint: Member must have length less than or equal to {}",
            row.member, row.maximum
        );
        let reported = message(&answer);
        assert!(
            reported == expected,
            "case {:?}: expected the clause to quote the whole {}-byte value at {:?}, got a \
             {}-byte message ending {:?}",
            row.case,
            row.length,
            row.member,
            reported.len(),
            tail(&reported)
        );
        assert!(
            !reported.contains(ELISION_MARKER),
            "case {:?}: the clause must not elide the value, got a message carrying {:?}",
            row.case,
            ELISION_MARKER
        );
    }
}
