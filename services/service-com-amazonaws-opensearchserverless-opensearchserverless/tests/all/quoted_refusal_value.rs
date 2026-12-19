// SPDX-License-Identifier: CC0-1.0

//! What the VALUE half of a constraint clause states, end to end over the wire.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` with `POST /`,
//! `X-Amz-Target: OpenSearchServerless.<Operation>` and an `awsJson1_0` body (the wire
//! contract in this crate's `OPERATIONS.md`) — so the boundary validator, the protocol codec
//! and this service's refusal wording all take part, exactly as they do for an SDK client.
//! The harness is the one `collection_lifecycle` owns; nothing is rebuilt here.
//!
//! The rule under test: a clause quotes the value the request carried, WHOLE, however long
//! that value was — `Value '<the whole submitted value>' at '<member>' failed to satisfy
//! constraint: …` — so a caller that reads the clause to recover what it sent finds its own
//! bytes there. The framework's own constraint walk quotes a long value through a ceiling of
//! its own instead, as a byte-bounded prefix followed by a `... [<n> bytes]` marker that names
//! the value's length, and neither the prefix nor the marker is text an AWS message carries.
//!
//! The table spans what the rule generalises over: three constrained string members on three
//! operations, a member whose maximum is far below the framework's echo ceiling and one far
//! above it, lengths from inside that ceiling to many times past it (and the ceiling itself,
//! and one byte past it), a value spelled with the characters the wire envelope itself is
//! punctuated with, and a value that breaks the expression beside the bound so that BOTH
//! clauses of one message have a value half to state.

use serde_json::{json, Value};

use crate::collection_lifecycle::{call, emulator, text, CLIENT_ERROR};

/// `CollectionGroupId`'s own published form, from `smithy_query(query="shape",
/// shape="CollectionGroupId")` -> `@length(min: 3, max: 40)`, `^[a-z0-9]{3,40}$`: a group id
/// every row below satisfies, so a row is refused for the member under test alone.
const GOOD_COLLECTION_GROUP_ID: &str = "abc123";

/// How long a value the framework's own constraint walk quotes before it elides one
/// (`vendor/smithy-schema-server/src/constraints.rs`'s `MAX_ECHOED_VALUE`). A value at or
/// under it is quoted by that walk as it is, so the rows around this length are where a
/// restored clause and the framework's own read alike, and every longer row is where they do
/// not.
const FRAMEWORK_ECHO_CEILING: usize = 256;

/// The whole sentence a one-violation refusal states.
fn one_clause(value: &str, path: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// The requirement clause for a `@length` ceiling.
fn at_most(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// The refusal `request` earns, as (the message, the whole answer).
async fn refusal(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    operation: &str,
    request: Value,
) -> String {
    let (status, code, answer) = call(router, operation, request).await;
    assert_eq!(
        (status, code.as_str()),
        (CLIENT_ERROR, "ValidationException"),
        "case {case:?}: expected {CLIENT_ERROR} ValidationException from {operation}, got {status} {code} with {answer}"
    );
    text(&answer, "message")
}

/// Everything a clause's value half must not carry: the marker the framework's own walk
/// appends to a value it elided, and the ellipsis in front of it.
const ELISION: [&str; 2] = ["... [", " bytes]"];

/// A value spelled with the characters the wire envelope is punctuated with — the quote and
/// the backslash a JSON string escapes, a control byte, a newline, a tab, the braces around an
/// object and the quote the clause itself puts around a value — repeated past a thousand
/// characters. A clause quoting it whole is also what pins that the message is still built by
/// the protocol's own serializer: a value that reached the body unescaped would not parse back
/// as this string.
fn envelope_punctuation() -> String {
    "a\"b\\c\u{1}d\ne\tf{g}h'".repeat(100)
}

#[tokio::test]
async fn a_length_clause_quotes_the_whole_value_the_request_carried() {
    let router = emulator();

    // (case, operation, the rest of the request, the member under test, its value, its
    // published maximum)
    let rows: Vec<(String, &str, Value, &str, String, usize)> = vec![
        (
            "a description one character past its maximum".to_string(),
            "UpdateCollectionGroup",
            json!({ "id": GOOD_COLLECTION_GROUP_ID }),
            "description",
            "d".repeat(1001),
            1000,
        ),
        (
            "a description twice its maximum".to_string(),
            "UpdateCollectionGroup",
            json!({ "id": GOOD_COLLECTION_GROUP_ID }),
            "description",
            "e".repeat(2000),
            1000,
        ),
        (
            "a description five times its maximum".to_string(),
            "UpdateCollectionGroup",
            json!({ "id": GOOD_COLLECTION_GROUP_ID }),
            "description",
            "f".repeat(5000),
            1000,
        ),
        (
            "a description spelled with the envelope's own punctuation".to_string(),
            "UpdateCollectionGroup",
            json!({ "id": GOOD_COLLECTION_GROUP_ID }),
            "description",
            envelope_punctuation(),
            1000,
        ),
        (
            "a collection name one character past its maximum, inside the echo ceiling"
                .to_string(),
            "CreateCollection",
            json!({}),
            "name",
            "a".repeat(65),
            64,
        ),
        (
            format!("a collection name of exactly the {FRAMEWORK_ECHO_CEILING}-byte ceiling"),
            "CreateCollection",
            json!({}),
            "name",
            "b".repeat(FRAMEWORK_ECHO_CEILING),
            64,
        ),
        (
            format!("a collection name one byte past the {FRAMEWORK_ECHO_CEILING}-byte ceiling"),
            "CreateCollection",
            json!({}),
            "name",
            "c".repeat(FRAMEWORK_ECHO_CEILING + 1),
            64,
        ),
        (
            "a collection name far past that ceiling".to_string(),
            "CreateCollection",
            json!({}),
            "name",
            "d".repeat(4000),
            64,
        ),
        (
            "a collection group name far past its own, smaller maximum".to_string(),
            "CreateCollectionGroup",
            json!({ "standbyReplicas": "DISABLED" }),
            "name",
            "e".repeat(2000),
            32,
        ),
    ];

    for (case, operation, request, member, value, maximum) in rows {
        let mut request = request;
        request[member] = json!(value);
        let stated = refusal(&router, &case, operation, request).await;
        assert_eq!(
            stated,
            one_clause(&value, member, &at_most(maximum)),
            "case {case:?}: expected the clause to quote all {} characters, got {stated:?}",
            value.len()
        );
        for marker in ELISION {
            assert!(
                !stated.contains(marker),
                "case {case:?}: the clause must carry no {marker:?} marker, got {stated:?}"
            );
        }
    }
}

#[tokio::test]
async fn every_clause_of_one_refusal_quotes_the_whole_value() {
    let router = emulator();

    // A collection name of uppercase letters, far past both the framework's echo ceiling and
    // `CollectionName`'s own maximum of 64 (`smithy_query(query="shape",
    // shape="CollectionName")`): it breaks the expression AND the bound, so the refusal
    // carries two clauses and each has a value half of its own to state.
    let value = "A".repeat(1000);
    let case = "a collection name outside its expression and past its maximum";
    let stated = refusal(
        &router,
        case,
        "CreateCollection",
        json!({ "name": value.clone() }),
    )
    .await;

    let expected = format!(
        "2 validation errors detected: Value '{value}' at 'name' failed to satisfy constraint: \
         Member must satisfy regular expression pattern: [a-z][a-z0-9_-]+; Value '{value}' at \
         'name' failed to satisfy constraint: {}",
        at_most(64)
    );
    assert_eq!(
        stated, expected,
        "case {case:?}: expected both clauses to quote all {} characters, got {stated:?}",
        value.len()
    );
    assert_eq!(
        stated.matches(value.as_str()).count(),
        2,
        "case {case:?}: expected the whole value in both clauses, got {stated:?}"
    );
    for marker in ELISION {
        assert!(
            !stated.contains(marker),
            "case {case:?}: no clause may carry a {marker:?} marker, got {stated:?}"
        );
    }
}
