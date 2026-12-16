// SPDX-License-Identifier: CC0-1.0

//! How a QUERY value that cannot be converted to the modelled type of the member it is
//! bound to is refused, end to end.
//!
//! The rule under test, over the whole class of query-bound scalar members rather than one
//! recorded request: a value that cannot BECOME the member's modelled type never reaches a
//! constraint at all. It fails in the request-deserialization layer and is answered HTTP
//! 400 under the protocol-level error code `SerializationException` — NOT the modelled
//! `ValidationException`, which is the code for a value that was read and then broke a
//! rule the model declares — with the body carrying `Message`
//! `'<the value sent>' can not be converted to <the modelled type>`.
//!
//! Both facts matter to a caller: the error CODE is the branch it takes (fix the
//! serializer, or fix a value), and the `Message` is the only machine-readable statement of
//! which value could not be read. An empty body under the modelled validation code is
//! neither — and is not even a serialisable instance of `ValidationException`, whose
//! `Message` member the model declares `@required`
//! (`smithy_query(query="shape", shape="ValidationException")`).
//!
//! The rows differ along the KIND of unconvertible value (a word, a fraction, a signed and
//! an unsigned value past the modelled width's bound, an empty value, a bare parameter with
//! no value at all), along the operation and the member bound, and along the companion
//! parameters the same request carries. The second table is the other side of the rule: a
//! value that DOES convert is never answered this way — it is judged by the model's
//! constraints, in the modelled error — and the third pins the ORDER of the two layers.
//!
//! `MaxResults` is modelled an integer with `@range 1..100`
//! (`smithy_query(query="operation", operation="ListStreamGroups")`), so every row below
//! that converts is also outside or inside that range on purpose.

use std::collections::HashMap;

use serde_json::Value;

use super::stream_workflow::{call_with_headers, emulator};

/// The error code a query value that cannot be converted to its modelled type is refused
/// with: the protocol's own, not a modelled shape of this service.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// The error code a value that WAS read and then broke a modelled constraint is refused
/// with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The sentence a failed conversion states.
fn unconvertible(value: &str, named: &str) -> String {
    format!("'{value}' can not be converted to {named}")
}

/// The `Message` member of one answer, whatever error it carries.
fn message(case: &str, body: &Value) -> String {
    body.get("Message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no Message member in {body}"))
        .to_string()
}

/// Assert the three facts a client resolves an error from: the status, the `__type`
/// discriminator and the `x-amzn-errortype` header restJson1 reads the error shape from.
fn assert_error_shape(
    case: &str,
    status: u16,
    headers: &HashMap<String, String>,
    body: &Value,
    code: &str,
) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400, got {status} {body}"
    );
    assert_eq!(
        body.get("__type").and_then(Value::as_str),
        Some(code),
        "case {case:?}: expected a {code} body, got {body}"
    );
    assert_eq!(
        headers.get("x-amzn-errortype").map(String::as_str),
        Some(code),
        "case {case:?}: restJson1 resolves the error shape from x-amzn-errortype, got \
         {headers:?}"
    );
}

#[tokio::test]
async fn a_query_value_that_cannot_be_converted_is_refused_as_a_serialization_fault() {
    let router = emulator();
    // (case, path and query, the value the sentence quotes, the modelled type it names)
    let rows: Vec<(&str, String, &str, &str)> = vec![
        (
            "ListStreamGroups with a word where MaxResults is bound",
            "/streamgroups?MaxResults=ten".to_string(),
            "ten",
            "Integer",
        ),
        (
            "ListApplications with a fraction where MaxResults is bound",
            "/applications?MaxResults=2.5".to_string(),
            "2.5",
            "Integer",
        ),
        (
            "ListStreamSessionsByAccount one past the modelled integer width",
            "/streamsessions?MaxResults=2147483648".to_string(),
            "2147483648",
            "Integer",
        ),
        (
            "ListStreamUrls one below the modelled integer width",
            "/streamurls?MaxResults=-2147483649".to_string(),
            "-2147483649",
            "Integer",
        ),
        (
            "ListStreamGroups with an empty MaxResults",
            "/streamgroups?MaxResults=".to_string(),
            "",
            "Integer",
        ),
        (
            "ListStreamGroups with a bare MaxResults parameter",
            "/streamgroups?MaxResults".to_string(),
            "",
            "Integer",
        ),
        (
            "ListStreamUrls with an unconvertible MaxResults beside other parameters",
            "/streamurls?StreamGroupIdentifier=sg-1&Status=ACTIVE&MaxResults=lots".to_string(),
            "lots",
            "Integer",
        ),
    ];

    for (case, path, value, named) in &rows {
        let (status, headers, got) = call_with_headers(&router, "GET", path, None).await;
        assert_error_shape(case, status, &headers, &got, SERIALIZATION_EXCEPTION);
        let stated = message(case, &got);
        assert_eq!(
            stated,
            unconvertible(value, named),
            "case {case:?}: expected the value it sent and the type it could not become, \
             got {stated:?}"
        );
    }
}

#[tokio::test]
async fn a_query_value_that_converts_is_judged_by_the_models_constraints() {
    let router = emulator();
    // The other side of the rule: a value the reader CAN convert is never a serialization
    // fault, whether or not it then satisfies the member's `@range`. The rows span both
    // declared bounds of `MaxResults`, one past each, and the negative form.
    // (case, path and query, the modelled requirement the clause states, if any)
    let rows: Vec<(&str, String, Option<&str>)> = vec![
        (
            "MaxResults at the declared minimum",
            "/streamgroups?MaxResults=1".to_string(),
            None,
        ),
        (
            "MaxResults at the declared maximum",
            "/streamgroups?MaxResults=100".to_string(),
            None,
        ),
        (
            "MaxResults one below the declared minimum",
            "/streamgroups?MaxResults=0".to_string(),
            Some("Member must have value greater than or equal to 1"),
        ),
        (
            "MaxResults one past the declared maximum",
            "/streamgroups?MaxResults=101".to_string(),
            Some("Member must have value less than or equal to 100"),
        ),
        (
            "a negative MaxResults",
            "/streamgroups?MaxResults=-5".to_string(),
            Some("Member must have value greater than or equal to 1"),
        ),
    ];

    for (case, path, requirement) in &rows {
        let (status, headers, got) = call_with_headers(&router, "GET", path, None).await;
        match requirement {
            None => assert_eq!(
                status, 200,
                "case {case:?}: the model admits this value, got {status} {got}"
            ),
            Some(requirement) => {
                assert_error_shape(case, status, &headers, &got, VALIDATION_EXCEPTION);
                let stated = message(case, &got);
                assert!(
                    stated.contains(requirement),
                    "case {case:?}: expected the clause to state {requirement:?}, got \
                     {stated:?}"
                );
                assert!(
                    !stated.contains("can not be converted"),
                    "case {case:?}: a value that was read is not a conversion failure, got \
                     {stated:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_value_that_cannot_be_read_is_answered_before_any_constraint() {
    let router = emulator();
    // The ORDER of the two layers, which is the order they can only run in: a value that
    // cannot be converted never becomes a value, so there is nothing for a constraint to
    // judge. This request breaks a modelled constraint as well (an identifier outside its
    // `@pattern`), and the answer is the conversion failure.
    let case = "ListStreamUrls with both an unreadable MaxResults and a bad identifier";
    let (status, headers, got) = call_with_headers(
        &router,
        "GET",
        "/streamurls?StreamGroupIdentifier=sg_bad.id&MaxResults=ten",
        None,
    )
    .await;

    assert_error_shape(case, status, &headers, &got, SERIALIZATION_EXCEPTION);
    let stated = message(case, &got);
    assert_eq!(
        stated,
        unconvertible("ten", "Integer"),
        "case {case:?}: expected the conversion failure, got {stated:?}"
    );
}
