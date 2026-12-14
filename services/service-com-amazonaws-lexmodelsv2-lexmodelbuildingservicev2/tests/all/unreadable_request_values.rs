// SPDX-License-Identifier: CC0-1.0

//! How this front door refuses a request body value the modelled member it is bound to cannot
//! be READ from, asserted end to end.
//!
//! RULE: a value whose JSON class the modelled type of its member admits no reading of never
//! becomes a value at all, so the request fails in the PROTOCOL's deserialization layer before
//! any operation runs: HTTP 400 under an error class of that layer rather than the modelled
//! `ValidationException`, with the sentence naming the CLASS of value sent and the modelled type
//! it could not be read into, carried in the capitalised `Message` member. A value that WAS read
//! and then broke a rule the model declares keeps the modelled `ValidationException` and the
//! counted constraint envelope — a client branches on the difference, because the two have
//! different remediations.
//!
//! The rows span that claim rather than one recorded request: every JSON class a caller can send
//! against the modelled kinds this service's inputs declare (integer, string, structure), several
//! operations and both a read and a write, plus the two control rows that hold the layers
//! apart — a value of the right class outside its modelled `@range`, which stays the modelled
//! constraint refusal, and a body whose every value reads, which reaches the operation.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{call, emulator, member, text, AUTHORIZATION};

/// The error class the request-deserialization layer answers under, which is not a shape this
/// service's model declares: no operation ran, so none of them answered.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// The modelled error class a value that WAS read and then broke a declared rule earns.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// Dispatch one request and return its status, the error type it names in `x-amzn-errortype`
/// and its parsed JSON body — the three things a client reads off a refusal, and the header is
/// how restJson1 resolves the error shape.
async fn refused(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Value,
) -> (u16, String, Value) {
    let payload = bytes::Bytes::from(serde_json::to_vec(&body).expect("serialize the body"));
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "models-v2-lex.us-east-1.amazonaws.com")
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(payload)
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, error_type, parsed)
}

#[tokio::test]
async fn an_unreadable_body_value_is_the_protocols_own_refusal() {
    let router = emulator();

    // (case, method, URI, request body, the sentence the refusal states)
    let cases: Vec<(&str, &str, &str, Value, &str)> = vec![
        (
            "a string where an integer is modelled",
            "POST",
            "/testexecutions",
            json!({ "maxResults": "ten" }),
            "STRING_VALUE can not be converted to an Integer",
        ),
        (
            "a flag where an integer is modelled",
            "POST",
            "/testexecutions",
            json!({ "maxResults": true }),
            "BOOLEAN_VALUE can not be converted to an Integer",
        ),
        (
            "a list where an integer is modelled",
            "POST",
            "/testexecutions",
            json!({ "maxResults": [10] }),
            "ARRAY_VALUE can not be converted to an Integer",
        ),
        (
            "a fraction where an integer is modelled",
            "POST",
            "/testexecutions",
            json!({ "maxResults": 1.5 }),
            "NUMBER_VALUE can not be converted to an Integer",
        ),
        (
            "a string where an integer is modelled, on another operation",
            "POST",
            "/bots/ABCDEFGHIJ/botversions/DRAFT/botlocales/en_US/slottypes",
            json!({ "maxResults": "ten" }),
            "STRING_VALUE can not be converted to an Integer",
        ),
        (
            "a number where a string is modelled",
            "POST",
            "/testexecutions",
            json!({ "nextToken": 7 }),
            "NUMBER_VALUE can not be converted to a String",
        ),
        (
            "a string where a structure is modelled",
            "POST",
            "/testexecutions",
            json!({ "sortBy": "CreationDateTime" }),
            "STRING_VALUE can not be converted to a Structure",
        ),
        (
            "an object where a string is modelled, on a write",
            "PUT",
            "/bots",
            json!({ "botName": { "name": "Order" } }),
            "OBJECT_VALUE can not be converted to a String",
        ),
    ];

    for (case, method, uri, body, sentence) in cases {
        let (status, error_type, answered) = refused(&router, method, uri, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400 refusal, got {status} {answered:?}"
        );
        assert_eq!(
            error_type, SERIALIZATION_EXCEPTION,
            "case {case:?}: expected the deserialization layer's error type, got \
             {error_type:?} {answered:?}"
        );
        assert_ne!(
            error_type, VALIDATION_EXCEPTION,
            "case {case:?}: a value that never became a value is not a constraint refusal"
        );
        assert_eq!(
            text(&answered, "Message"),
            sentence,
            "case {case:?}: expected the sentence {sentence:?}, got {answered:?}"
        );
        // The sentence is carried in the capitalised member alone: a client reading a
        // deserialization refusal finds nothing under the modelled errors' lowercase name.
        assert_eq!(
            member(&answered, "message"),
            Value::Null,
            "case {case:?}: expected no lowercase message member, got {answered:?}"
        );
    }
}

#[tokio::test]
async fn a_value_that_was_read_keeps_the_modelled_constraint_refusal() {
    let router = emulator();

    // (case, URI, request body, the requirement the clause states)
    let cases: Vec<(&str, &str, Value, &str)> = vec![
        (
            "an integer below its modelled range minimum",
            "/testexecutions",
            json!({ "maxResults": 0 }),
            "Member must have value greater than or equal to 1",
        ),
        (
            "an integer above its modelled range maximum",
            "/testexecutions",
            json!({ "maxResults": 1001 }),
            "Member must have value less than or equal to 1000",
        ),
        (
            "a value outside a modelled enum",
            "/testexecutions",
            json!({ "sortBy": { "attribute": "NotAnAttribute", "order": "Ascending" } }),
            "Member must satisfy enum value set: [CreationDateTime, TestSetName]",
        ),
    ];

    for (case, uri, body, requirement) in cases {
        let (status, error_type, answered) = refused(&router, "POST", uri, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400 refusal, got {status} {answered:?}"
        );
        assert_eq!(
            error_type, VALIDATION_EXCEPTION,
            "case {case:?}: a value that was read and then broke a rule is the modelled \
             refusal, got {error_type:?} {answered:?}"
        );
        let message = text(&answered, "message");
        assert!(
            message.contains(requirement),
            "case {case:?}: expected a clause stating {requirement:?}, got {message:?}"
        );
        assert!(
            !message.contains("can not be converted"),
            "case {case:?}: a constraint refusal is not a coercion failure, got {message:?}"
        );
    }
}

#[tokio::test]
async fn a_readable_body_reaches_the_operation_and_an_unreadable_one_stores_nothing() {
    let router = emulator();

    // A body whose every value is of a class its member can be read from reaches the
    // operation, which answers it from the store.
    let (status, listed) = call(&router, "POST", "/testexecutions", Some(json!({ "maxResults": 10 })))
        .await;
    assert_eq!(
        status, 200,
        "a readable body must reach the operation, got {status} {listed:?}"
    );

    // A write whose body carries an unreadable value never becomes an input, so nothing is
    // recorded for it: the listing that would report the bot reports none.
    let (status, answer, _) = refused(
        &router,
        "PUT",
        "/bots",
        json!({
            "botName": 7,
            "roleArn": "arn:aws:iam::123456789012:role/lex-demo",
            "dataPrivacy": { "childDirected": false },
            "idleSessionTTLInSeconds": 300,
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "an unreadable value must be refused, got {status} {answer:?}"
    );
    let (status, bots) = call(&router, "POST", "/bots", Some(json!({}))).await;
    assert_eq!(status, 200, "ListBots must answer 200, got {bots:?}");
    assert_eq!(
        member(&bots, "botSummaries"),
        json!([]),
        "a refused write must store nothing, got {bots:?}"
    );
}
