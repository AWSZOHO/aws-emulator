// SPDX-License-Identifier: CC0-1.0

//! How this service's input-validation plane STATES a refusal: the order a member's clauses
//! are listed in, and the value each of them quotes.
//!
//! The two rules every case here holds the service to:
//!
//! * **where one member's value breaks BOTH the expression its shape declares and a bound on
//!   that value's length, the clause about the EXPRESSION is stated first and the clause about
//!   the bound second** — the expression is the shape of the value and a bound is a measure of
//!   it, so a client that reads, logs or matches the first reported violation is told the same
//!   diagnosis AWS gives for the same request; and
//! * **the value a clause quotes is the value the REQUEST carried, byte for byte, however long
//!   it is** — no prefix, no elision and no byte-count placeholder — because the echoed value
//!   is how a caller tells WHICH of its inputs was rejected and it therefore has to round-trip.
//!
//! The rows differ along what the rules generalise over: which operation is called, which
//! member of its input carries the value, which BOUND the value broke (its floor or its
//! ceiling), how the value breaks the expression (a character the class excludes, a shape the
//! expression does not describe, no value at all), and how far past its ceiling the value
//! reaches — from one character past it to several times the ceiling the framework's own walk
//! elides a quoted value at.

use serde_json::{json, Value};

use super::emulator::{code, message, Emulator};

/// A type name inside everything `TypeName` declares, carried by every row that is not about
/// that member.
const TYPE_NAME: &str = "AWS::SQS::Queue";

/// An identifier inside everything `Identifier` declares, carried by every row that is not
/// about that member.
const IDENTIFIER: &str = "any-identifier";

/// The expression a client token and a request token declare, as this service publishes one:
/// without the `^` / `$` the model writes around it.
///
/// Source: `smithy_query(query="shape",shape="ClientToken,RequestToken")` —
/// `@pattern("^[-A-Za-z0-9+/=]+$")` on both.
const TOKEN_EXPRESSION: &str = "[-A-Za-z0-9+/=]+";

/// The expression a resource type name declares, published the same way.
///
/// Source: `smithy_query(query="shape",shape="TypeName")` —
/// `@pattern("^[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}$")`.
const TYPE_NAME_EXPRESSION: &str = "[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}";

/// Which bound of a member's `@length` a value broke, and what that bound is.
#[derive(Debug, Clone, Copy)]
enum Bound {
    /// The minimum the member declares: the value carries fewer characters than that.
    Floor(usize),
    /// The maximum the member declares: the value carries more.
    Ceiling(usize),
}

/// The clause stating that `value` at `member` is outside the expression `expression`.
fn pattern_clause(value: &str, member: &str, expression: &str) -> String {
    format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: Member must satisfy \
         regular expression pattern: {expression}"
    )
}

/// The clause stating that `value` at `member` is outside `bound`.
fn length_clause(value: &str, member: &str, bound: Bound) -> String {
    let requirement = match bound {
        Bound::Floor(min) => format!("Member must have length greater than or equal to {min}"),
        Bound::Ceiling(max) => format!("Member must have length less than or equal to {max}"),
    };
    format!("Value '{value}' at '{member}' failed to satisfy constraint: {requirement}")
}

/// The whole message `clauses` are reported in: the count, inflected, and the clauses joined
/// in the order they are stated.
fn envelope(clauses: &[String]) -> String {
    let plural = if clauses.len() == 1 { "" } else { "s" };
    format!(
        "{} validation error{plural} detected: {}",
        clauses.len(),
        clauses.join("; ")
    )
}

/// What the framework's own walk writes in place of the tail of a quoted value past its echo
/// ceiling, and which no AWS message carries: a clause of this service may contain neither
/// part of it.
const ELISION: [&str; 2] = ["... [", " bytes]"];

#[tokio::test]
async fn a_members_expression_clause_is_stated_before_its_length_clause() {
    let emulator = Emulator::new();

    // A type name whose first segment is one character past the 64 the expression admits, and
    // whose whole text is one character past the 196 the shape admits.
    let past_both = format!(
        "{}::{}::{}",
        "A".repeat(65),
        "B".repeat(64),
        "C".repeat(64)
    );
    // The same pair of broken requirements reached the other way round: three segments the
    // expression admits and a trailing character it does not.
    let trailing = format!(
        "{}::{}::{}X",
        "Edge".repeat(16),
        "Edge".repeat(16),
        "Edge".repeat(16)
    );
    // A client token past its ceiling every character of which the expression also excludes.
    let excluded = "!".repeat(130);

    // (case, operation, request, the rejected value, its member, the expression, the bound)
    let rows: Vec<(&str, &str, Value, &str, &str, &str, Bound)> = vec![
        (
            "a create whose client token carries nothing at all",
            "CreateResource",
            json!({ "TypeName": TYPE_NAME, "DesiredState": "{}", "ClientToken": "" }),
            "",
            "clientToken",
            TOKEN_EXPRESSION,
            Bound::Floor(1),
        ),
        (
            "a create whose client token is past its ceiling and outside its class",
            "CreateResource",
            json!({ "TypeName": TYPE_NAME, "DesiredState": "{}", "ClientToken": &excluded }),
            &excluded,
            "clientToken",
            TOKEN_EXPRESSION,
            Bound::Ceiling(128),
        ),
        (
            "a cancellation whose request token carries nothing at all",
            "CancelResourceRequest",
            json!({ "RequestToken": "" }),
            "",
            "requestToken",
            TOKEN_EXPRESSION,
            Bound::Floor(1),
        ),
        (
            "a read whose type name is past its ceiling with an over-long first segment",
            "GetResource",
            json!({ "TypeName": &past_both, "Identifier": IDENTIFIER }),
            &past_both,
            "typeName",
            TYPE_NAME_EXPRESSION,
            Bound::Ceiling(196),
        ),
        (
            "a listing whose type name is past its ceiling with a trailing character",
            "ListResources",
            json!({ "TypeName": &trailing }),
            &trailing,
            "typeName",
            TYPE_NAME_EXPRESSION,
            Bound::Ceiling(196),
        ),
        (
            "an update whose type name is past its ceiling with an over-long first segment",
            "UpdateResource",
            json!({
                "TypeName": &past_both,
                "Identifier": IDENTIFIER,
                "PatchDocument": "[]",
            }),
            &past_both,
            "typeName",
            TYPE_NAME_EXPRESSION,
            Bound::Ceiling(196),
        ),
        (
            "an update whose type name is under its floor and of the wrong shape",
            "UpdateResource",
            json!({ "TypeName": "A::B", "Identifier": IDENTIFIER, "PatchDocument": "[]" }),
            "A::B",
            "typeName",
            TYPE_NAME_EXPRESSION,
            Bound::Floor(10),
        ),
        (
            "a delete whose type name is under its floor and names two segments",
            "DeleteResource",
            json!({ "TypeName": "aws::logs", "Identifier": IDENTIFIER }),
            "aws::logs",
            "typeName",
            TYPE_NAME_EXPRESSION,
            Bound::Floor(10),
        ),
        (
            "a listing whose type name is under its floor and names one segment",
            "ListResources",
            json!({ "TypeName": "Queue" }),
            "Queue",
            "typeName",
            TYPE_NAME_EXPRESSION,
            Bound::Floor(10),
        ),
    ];

    for (case, operation, request, value, member, expression, bound) in rows {
        let (status, body) = emulator.cc(operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert_eq!(
            code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {:?}",
            code(&body)
        );
        let expected = envelope(&[
            pattern_clause(value, member, expression),
            length_clause(value, member, bound),
        ]);
        assert_eq!(
            message(&body),
            expected,
            "case {case:?}: expected the expression clause ahead of the {bound:?} clause, got \
             {:?}",
            message(&body)
        );
    }
}

#[tokio::test]
async fn a_rejected_value_is_quoted_in_full_however_long_it_is() {
    let emulator = Emulator::new();

    // One character past the identifier's ceiling, far past it, and past it with a prefix a
    // caller would recognise its own input by.
    let one_past = "x".repeat(1025);
    let far_past = format!("probe-{}", "w".repeat(1200));
    let furthest = "z".repeat(4096);
    // A continuation token past each of the two ceilings this model declares for one.
    let past_request_token = "K".repeat(2049);
    let past_handler_token = "n".repeat(4097);
    // A client token past its own ceiling and still inside the framework's echo ceiling, so a
    // quoted value is held whole on both sides of that ceiling.
    let short_past = "A".repeat(129);

    // (case, operation, request, the rejected value, its member, its declared ceiling)
    let rows: Vec<(&str, &str, Value, &str, &str, usize)> = vec![
        (
            "a delete whose identifier is one character past its ceiling",
            "DeleteResource",
            json!({ "TypeName": TYPE_NAME, "Identifier": &one_past }),
            &one_past,
            "identifier",
            1024,
        ),
        (
            "a delete whose identifier is far past its ceiling",
            "DeleteResource",
            json!({ "TypeName": TYPE_NAME, "Identifier": &far_past }),
            &far_past,
            "identifier",
            1024,
        ),
        (
            "a read whose identifier is four times its ceiling",
            "GetResource",
            json!({ "TypeName": TYPE_NAME, "Identifier": &furthest }),
            &furthest,
            "identifier",
            1024,
        ),
        (
            "an update whose identifier is past its ceiling",
            "UpdateResource",
            json!({
                "TypeName": TYPE_NAME,
                "Identifier": &far_past,
                "PatchDocument": "[]",
            }),
            &far_past,
            "identifier",
            1024,
        ),
        (
            "a request listing whose continuation token is one character past its ceiling",
            "ListResourceRequests",
            json!({ "NextToken": &past_request_token }),
            &past_request_token,
            "nextToken",
            2048,
        ),
        (
            "a resource listing whose continuation token is one character past its ceiling",
            "ListResources",
            json!({ "TypeName": TYPE_NAME, "NextToken": &past_handler_token }),
            &past_handler_token,
            "nextToken",
            4096,
        ),
        (
            "a create whose client token is past its ceiling inside the echoing ceiling",
            "CreateResource",
            json!({
                "TypeName": TYPE_NAME,
                "DesiredState": "{}",
                "ClientToken": &short_past,
            }),
            &short_past,
            "clientToken",
            128,
        ),
    ];

    for (case, operation, request, value, member, ceiling) in rows {
        let (status, body) = emulator.cc(operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert_eq!(
            code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {:?}",
            code(&body)
        );
        let stated = message(&body);
        let expected = envelope(&[length_clause(value, member, Bound::Ceiling(ceiling))]);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the whole {} characters of the rejected value quoted \
             back, got a {}-character message",
            value.chars().count(),
            stated.chars().count()
        );
        for marker in ELISION {
            assert!(
                !stated.contains(marker),
                "case {case:?}: expected no elision of the rejected value, got {marker:?} in a \
                 {}-character message",
                stated.chars().count()
            );
        }
    }
}
