// SPDX-License-Identifier: CC0-1.0

//! A request value the modelled member it is bound to cannot be READ from, end to end over
//! the wire.
//!
//! The rule pinned here: **reading a request into an input shape and WEIGHING the values it
//! read are two layers, and they refuse a request as two different error classes. A value
//! whose JSON class the modelled type of its member cannot be read from never became a value
//! at all, so it is the protocol's own marshalling failure — HTTP 400
//! `SerializationException`, whose sentence names the CLASS of value sent and what it could
//! not be read as, under the capitalized `Message` member. A value that WAS read and then
//! broke a rule the model declares is the constraint layer's `ValidationException`, in this
//! service's own wording, under the lowercase `message`.**
//!
//! The rows differ along what the rule generalises over: the CLASS of value sent (a quoted
//! literal, a flag, a fraction, a whole number past the member's width, an array, an
//! object), the modelled type of the member it is bound to (an integer, a string, a
//! structure), and the operation it is sent to — so the layer is in front of every modelled
//! operation rather than of the one a recording happened to cover.
//!
//! Every case drives the emulator the way a client does — an `awsJson1_1` `POST /` through
//! the same `MultiServiceRouter` the production router builds, using the `Emulator` harness
//! `config_setup_and_rule_loop` defines.

use serde_json::{json, Value};

use crate::config_setup_and_rule_loop::Emulator;

/// The error type the layer that READS a request into an input shape refuses it with. Not a
/// shape this service's model declares: it names the LAYER, which is how a client knows the
/// request never reached the operation.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// The error type the layer that WEIGHS the values refuses with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The `(status, error type, the sentence)` of a refusal, with the sentence read from the
/// capitalized `Message` a serialization refusal carries it under and from the lowercase
/// `message` every other refusal of this service carries it under.
async fn answered(emulator: &Emulator, operation: &str, body: &Value) -> (u16, String, String) {
    let (status, parsed) = emulator.call(operation, body).await;
    let code = parsed["__type"]
        .as_str()
        .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
        .unwrap_or_else(|| format!("<no __type in {parsed}>"));
    let message = parsed["Message"]
        .as_str()
        .or_else(|| parsed["message"].as_str())
        .unwrap_or_default()
        .to_string();
    (status, code, message)
}

#[tokio::test]
async fn a_value_no_member_could_be_read_from_is_the_protocols_own_refusal() {
    let emulator = Emulator::new();

    // (case, the operation, the body, the sentence the refusal states)
    let rows: [(&str, &str, Value, &str); 9] = [
        (
            "a quoted literal bound to an integer member",
            "DescribePendingAggregationRequests",
            json!({ "Limit": "20" }),
            "STRING_VALUE can not be converted to an Integer",
        ),
        (
            "a flag bound to an integer member",
            "DescribePendingAggregationRequests",
            json!({ "Limit": true }),
            "BOOLEAN_VALUE can not be converted to an Integer",
        ),
        (
            "a fraction bound to an integer member",
            "DescribePendingAggregationRequests",
            json!({ "Limit": 20.5 }),
            "NUMBER_VALUE can not be converted to an Integer",
        ),
        (
            "a whole number past the member's width",
            "DescribePendingAggregationRequests",
            json!({ "Limit": 2_147_483_648_i64 }),
            "NUMBER_VALUE can not be converted to an Integer",
        ),
        (
            "an array bound to an integer member",
            "DescribePendingAggregationRequests",
            json!({ "Limit": [20] }),
            "ARRAY_VALUE can not be converted to an Integer",
        ),
        (
            "a quoted literal bound to an integer member of another operation",
            "SelectResourceConfig",
            json!({ "Expression": "SELECT resourceId", "Limit": "10" }),
            "STRING_VALUE can not be converted to an Integer",
        ),
        (
            "a number bound to a string member",
            "DeletePendingAggregationRequest",
            json!({ "RequesterAccountId": 210_987_654_321_i64, "RequesterAwsRegion": "us-east-1" }),
            "NUMBER_VALUE can not be converted to a String",
        ),
        (
            "an object bound to a string member",
            "DeletePendingAggregationRequest",
            json!({ "RequesterAccountId": "210987654321", "RequesterAwsRegion": { "name": "us-east-1" } }),
            "OBJECT_VALUE can not be converted to a String",
        ),
        (
            "a flag bound to a string member of a read",
            "DescribeConformancePackCompliance",
            json!({ "ConformancePackName": true }),
            "BOOLEAN_VALUE can not be converted to a String",
        ),
    ];

    for (case, operation, body, sentence) in rows {
        let (status, code, message) = answered(&emulator, operation, &body).await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, SERIALIZATION_EXCEPTION, sentence),
            "case {case:?} at {operation}: expected HTTP 400 {SERIALIZATION_EXCEPTION} and \
             {sentence:?}, got {status} {code} with {message:?}"
        );
    }
}

#[tokio::test]
async fn the_sentence_arrives_under_the_capitalized_message_member_alone() {
    let emulator = Emulator::new();
    let (status, parsed) = emulator
        .call(
            "DescribePendingAggregationRequests",
            &json!({ "Limit": "20" }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case \"a quoted literal bound to an integer member\": expected HTTP 400, got {status} \
         with {parsed}"
    );
    assert_eq!(
        parsed["Message"].as_str(),
        Some("STRING_VALUE can not be converted to an Integer"),
        "case \"a quoted literal bound to an integer member\": the sentence arrives under \
         Message, got {parsed}"
    );
    assert!(
        parsed.get("message").is_none(),
        "case \"a quoted literal bound to an integer member\": a serialization refusal states \
         nothing under the lowercase member, got {parsed}"
    );
}

#[tokio::test]
async fn a_value_that_was_read_and_then_broke_a_rule_stays_the_constraint_refusal() {
    let emulator = Emulator::new();

    // Rows differ along WHICH rule of the model the value broke, each with a value of the
    // class its member IS read from: a `@range`, a `@pattern`, a `@length` and an absent
    // required member.
    let rows: [(&str, &str, Value); 4] = [
        (
            "a limit outside the modelled range",
            "DescribePendingAggregationRequests",
            json!({ "Limit": 1_000 }),
        ),
        (
            "an account id outside the modelled pattern",
            "DeletePendingAggregationRequest",
            json!({ "RequesterAccountId": "not-an-acct", "RequesterAwsRegion": "us-east-1" }),
        ),
        (
            "a Region outside the modelled length",
            "DeletePendingAggregationRequest",
            json!({ "RequesterAccountId": "210987654321", "RequesterAwsRegion": "" }),
        ),
        (
            "a required member the request does not carry",
            "DeletePendingAggregationRequest",
            json!({ "RequesterAwsRegion": "us-east-1" }),
        ),
    ];

    for (case, operation, body) in rows {
        let (status, code, message) = answered(&emulator, operation, &body).await;
        assert_eq!(
            (status, code.as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?} at {operation}: a value that was read and then broke a rule stays \
             the constraint refusal, got {status} {code} with {message:?}"
        );
    }
}

#[tokio::test]
async fn a_body_whose_every_value_reads_is_served() {
    let emulator = Emulator::new();

    // Rows differ along the class of value the member IS read from: a whole number into an
    // integer member, text into a string member, and a list of text into a list member.
    let rows: [(&str, &str, Value); 3] = [
        (
            "a whole number into an integer member",
            "DescribePendingAggregationRequests",
            json!({ "Limit": 20 }),
        ),
        (
            "text into a string member",
            "SelectResourceConfig",
            json!({ "Expression": "SELECT resourceId" }),
        ),
        (
            "a list of text into a list member",
            "DescribeComplianceByConfigRule",
            json!({ "ConfigRuleNames": [] }),
        ),
    ];

    for (case, operation, body) in rows {
        let (status, parsed) = emulator.call(operation, &body).await;
        assert_eq!(
            status, 200,
            "case {case:?} at {operation}: a body whose every value reads is served, got \
             {status} with {parsed}"
        );
    }
}
