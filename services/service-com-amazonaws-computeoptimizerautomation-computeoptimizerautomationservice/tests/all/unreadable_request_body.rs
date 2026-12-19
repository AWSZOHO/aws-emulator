// SPDX-License-Identifier: CC0-1.0

//! The refusal of a request whose BODY this service's wire could not READ.
//!
//! The rule under test: a request body this service's wire cannot read at all —
//! a member whose JSON (or CBOR) type is not one its modelled shape can hold, or
//! a document that is not the operation's input object — is refused HTTP 400
//! under the service's modelled `InvalidParameterValueException`, named the ONE
//! way this service's wire names that shape, carrying ONE fixed sentence that
//! interpolates nothing from the request. Nothing of such a body was built, so
//! there is no member to report and no value to echo.
//!
//! The rule is the SERVICE's and not any operation's: every operation of this API
//! is read off its own input schema by the one codec, so the rows span operations,
//! member types and both protocols the model declares (`awsJson1_0` and
//! `rpcv2Cbor`, `smithy_query(query="service_info")`) — the recorded case, a
//! string where `ListAccounts$maxResults` declares a number, being one row.
//!
//! And the BOUNDARY: a body that DOES read and then fails a modelled constraint
//! is a fault in the VALUE, which keeps the per-member validation report
//! [`crate::error_payloads`] asserts — the two classes are answered under the
//! same modelled error code and must not be answered with the same sentence.
//!
//! Every case drives the service through the same
//! [`MultiServiceRouter`](smithy_server_runtime::MultiServiceRouter) the emulator
//! binary mounts, using the harness `automation_rule_lifecycle` owns for the
//! awsJson1_0 wire and the one `denial_in_every_wire_protocol` owns for the CBOR
//! one.

use bytes::Bytes;
use serde_json::{json, Value};

use crate::automation_rule_lifecycle::{
    call, call_bytes, emulator, error_code, minimal_rule, shape_named,
};
use crate::denial_in_every_wire_protocol::{cbor_dispatch, cbor_envelope};
use crate::error_payloads::error_message;

/// The error class a body this service could not read is refused under, named as
/// this service's wire names that shape: the model's own
/// `InvalidParameterValueException`
/// (`smithy_query(query="shape",shape="InvalidParameterValueException")` —
/// `@error("client")` at `@httpError(400)`, "One or more parameter values are not
/// valid"), which is what an SDK resolves the typed exception from. Which SPELLING
/// this service's wire carries for a modelled error shape is
/// [`crate::wire_error_class_spelling`]'s rule; this suite reads the class the
/// same way a client does.
const UNREADABLE_BODY_CLASS: &str = "InvalidParameterValueException";

/// The ONE sentence that refusal carries. Fixed text for the whole class: it
/// names neither the operation, the member nor the value.
const UNREADABLE_BODY_MESSAGE: &str =
    "The request cannot be serialized. Please check the documentation for valid request \
     format.";

/// The opening of AWS's per-member validation report, which is what a body that
/// DID read and then failed a modelled rule is refused with instead.
const VALIDATION_REPORT_MARKER: &str = "validation error";

/// A well-formed `RuleArn` (`^arn:aws:compute-optimizer::[0-9]{12}:automation-rule/[a-zA-Z0-9_-]+$`)
/// that names no rule: enough to pass the authorization gate in front of the
/// modelled walk, so a row about another member of the same request is judged by
/// the codec rather than by that gate.
///
/// `pub(crate)` so the sibling suite about the spelling this service's wire names
/// an error class in reaches past the same gate instead of growing a copy of it.
pub(crate) fn well_formed_rule_arn() -> String {
    format!(
        "arn:aws:compute-optimizer::{}:automation-rule/0123456789abcdef",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// `minimal_rule` with one member replaced by a value of the wrong type — so the
/// only difference between the row and a request that is served is that one
/// value's TYPE.
fn rule_with(member: &str, value: Value) -> Value {
    let mut request = minimal_rule("readable-everywhere-else");
    request[member] = value;
    request
}

/// `minimal_rule` with one member of its NESTED `schedule` structure replaced.
fn rule_with_schedule_member(member: &str, value: Value) -> Value {
    let mut request = minimal_rule("readable-everywhere-else");
    request["schedule"][member] = value;
    request
}

/// Assert one answer is the refusal of a body the wire could not read: the
/// status, the modelled class as the wire names it, and the fixed sentence.
fn assert_unserializable((status, body): (u16, Value), case: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} and {body}"
    );
    let named = body
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert_eq!(
        named, UNREADABLE_BODY_CLASS,
        "case {case:?}: expected the modelled class as the wire names it, got {named:?} in \
         {body}"
    );
    let message = error_message(&body);
    assert_eq!(
        message, UNREADABLE_BODY_MESSAGE,
        "case {case:?}: expected the fixed sentence, got {message:?}"
    );
}

/// A member present with a value of a type its modelled shape cannot hold is
/// refused as an unserializable request, whichever operation and whichever pair
/// of types are at odds.
#[tokio::test]
async fn a_member_of_the_wrong_type_is_refused_as_unserializable() {
    let router = emulator();
    let rule_arn = well_formed_rule_arn();
    let cases: Vec<(&str, &str, Value)> = vec![
        // The recorded case: a string where the model declares a number.
        (
            "a string where a number is declared",
            "ListAccounts",
            json!({"maxResults": "ten"}),
        ),
        (
            "a boolean where a number is declared",
            "ListAccounts",
            json!({"maxResults": true}),
        ),
        (
            "a number where a string is declared",
            "ListAccounts",
            json!({"nextToken": 7}),
        ),
        (
            "a list where a string is declared",
            "ListAccounts",
            json!({"nextToken": ["QUJD"]}),
        ),
        (
            "a structure where a number is declared",
            "ListAutomationRules",
            json!({"maxResults": {"value": 1}}),
        ),
        (
            "a scalar where a list is declared",
            "ListAutomationRules",
            json!({"filters": "name"}),
        ),
        (
            "a string where a list is declared",
            "CreateAutomationRule",
            rule_with("recommendedActionTypes", json!("UpgradeEbsVolumeType")),
        ),
        (
            "a string where a structure is declared",
            "CreateAutomationRule",
            rule_with("schedule", json!("30 12 * * ? *")),
        ),
        (
            "a number where a string is declared",
            "CreateAutomationRule",
            rule_with("name", json!(17)),
        ),
        (
            "a structure where a string is declared",
            "CreateAutomationRule",
            rule_with("ruleType", json!({"kind": "AccountRule"})),
        ),
        (
            "a nested member of the wrong type",
            "CreateAutomationRule",
            rule_with_schedule_member("executionWindowInMinutes", json!("60")),
        ),
        // The resource member the authorization gate reads first: a value that
        // is no string names no resource that gate can judge, so the request
        // reaches the codec and is refused as the unreadable body it is.
        (
            "a number where the resource ARN is declared",
            "GetAutomationRule",
            json!({"ruleArn": 7}),
        ),
        (
            "a string where a long is declared",
            "TagResource",
            json!({"resourceArn": rule_arn, "ruleRevision": "one", "tags": []}),
        ),
        (
            "a string where a list of structures is declared",
            "TagResource",
            json!({"resourceArn": rule_arn, "ruleRevision": 0, "tags": "key=value"}),
        ),
    ];

    for (case, operation, body) in cases {
        let case = format!("{operation}: {case}");
        assert_unserializable(call(&router, operation, &body).await, &case);
    }
}

/// A document that is not the operation's input object at all is refused the same
/// way: there is no member to blame, so the refusal names none.
#[tokio::test]
async fn a_document_that_is_not_the_input_object_is_refused_as_unserializable() {
    let router = emulator();
    let cases: [(&str, &str); 5] = [
        ("an array where the input object is declared", "[]"),
        ("a scalar string as the whole document", "\"ListAccounts\""),
        ("a scalar number as the whole document", "42"),
        ("bytes that are not JSON at all", "{not json"),
        ("a document truncated mid-member", "{\"maxResults\":"),
    ];

    for (case, document) in cases {
        let answered = call_bytes(
            &router,
            "ListAccounts",
            Bytes::from_static(document.as_bytes()),
        )
        .await;
        assert_unserializable(answered, case);
    }
}

/// One CBOR map carrying `member` as TEXT: the body a CBOR client whose
/// serializer wrote the wrong type for a member sends.
///
/// `pub(crate)` so the sibling suite about the spelling this service's wire names
/// an error class in reaches the CBOR wire through the same encoder rather than
/// growing a copy of it.
pub(crate) fn cbor_text_member(member: &str, value: &str) -> Bytes {
    let mut encoder = aws_smithy_cbor::Encoder::new(Vec::new());
    encoder.map(1).str(member).str(value);
    Bytes::from(encoder.into_writer())
}

/// One CBOR document that is not a map at all.
fn cbor_text_document(value: &str) -> Bytes {
    let mut encoder = aws_smithy_cbor::Encoder::new(Vec::new());
    encoder.str(value);
    Bytes::from(encoder.into_writer())
}

/// The refusal does not depend on the WIRE: a client of the CBOR protocol this
/// service also declares is refused the same class with the same sentence, in its
/// own envelope.
#[tokio::test]
async fn the_refusal_is_the_same_in_every_declared_protocol() {
    let router = emulator();
    let cases: [(&str, &str, Bytes); 3] = [
        (
            "a text value where a number is declared",
            "ListAccounts",
            cbor_text_member("maxResults", "ten"),
        ),
        (
            "a text value where a list is declared",
            "ListAutomationRules",
            cbor_text_member("filters", "name"),
        ),
        (
            "a document that is not the input map",
            "ListAccounts",
            cbor_text_document("ListAccounts"),
        ),
    ];

    for (case, operation, document) in cases {
        let case = format!("rpcv2Cbor/{operation}: {case}");
        let (status, body) = cbor_dispatch(&router, operation, document).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} and {} bytes",
            body.len()
        );
        let (named, message) = cbor_envelope(&body);
        assert_eq!(
            named, UNREADABLE_BODY_CLASS,
            "case {case:?}: expected the modelled class as the wire names it, got {named:?}"
        );
        assert_eq!(
            message, UNREADABLE_BODY_MESSAGE,
            "case {case:?}: expected the fixed sentence, got {message:?}"
        );
    }
}

/// The boundary: a body the wire CAN read, carrying a value the model does not
/// accept, is refused under the same modelled code but with the per-member
/// validation report — never with the sentence for a body nothing could be read
/// from.
#[tokio::test]
async fn a_body_that_reads_keeps_the_per_member_validation_report() {
    let router = emulator();
    let cases: Vec<(&str, &str, Value, &str)> = vec![
        (
            "a number below the modelled minimum",
            "ListAccounts",
            json!({"maxResults": 0}),
            "maxResults",
        ),
        (
            "a number above the modelled maximum",
            "ListAccounts",
            json!({"maxResults": 1001}),
            "maxResults",
        ),
        (
            "a token outside the modelled pattern",
            "ListAccounts",
            json!({"nextToken": "not a token!"}),
            "nextToken",
        ),
        (
            "a create carrying none of its required members",
            "CreateAutomationRule",
            json!({}),
            "name",
        ),
        (
            "a name outside the modelled pattern",
            "CreateAutomationRule",
            rule_with("name", json!("not a rule name!")),
            "name",
        ),
    ];

    for (case, operation, body, member) in cases {
        let case = format!("{operation}: {case}");
        let (status, answered) = call(&router, operation, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} and {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "InvalidParameterValueException",
            "case {case:?}: expected the modelled client-input class, got {answered}"
        );
        let message = error_message(&answered);
        assert!(
            message.contains(VALIDATION_REPORT_MARKER) && message.contains(member),
            "case {case:?}: expected the validation report naming {member:?}, got {message:?}"
        );
        assert_ne!(
            message, UNREADABLE_BODY_MESSAGE,
            "case {case:?}: a body that reads must not be reported as unserializable"
        );
    }
}

/// And a request the wire can read is served, so the restatement above refuses
/// nothing a client sends correctly — including a body carrying a member the
/// model does not declare, which the codec skips.
#[tokio::test]
async fn a_request_the_wire_can_read_is_served() {
    let router = emulator();
    let cases: Vec<(&str, Value)> = vec![
        ("every member read as its modelled type", json!({"maxResults": 10})),
        ("no member at all", json!({})),
        (
            "a member the model does not declare",
            json!({"maxResults": 10, "notAModelledMember": "skipped"}),
        ),
    ];

    for (case, body) in cases {
        let (status, answered) = call(&router, "ListAccounts", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the listing to be served, got {status} and {answered}"
        );
        assert_eq!(
            shape_named(
                answered
                    .get("__type")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
            ),
            "",
            "case {case:?}: a served listing names no error class, got {answered}"
        );
    }
}
