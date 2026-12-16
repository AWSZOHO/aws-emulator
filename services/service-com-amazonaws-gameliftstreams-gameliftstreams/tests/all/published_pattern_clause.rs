// SPDX-License-Identifier: CC0-1.0

//! The two halves of a constraint clause that state something the model's text does not
//! say literally: the EXPRESSION a `@pattern` requirement quotes, and the VALUE a clause
//! echoes when the caller sent a long one.
//!
//! The rules under test, over the whole class of `@pattern` members rather than one
//! recorded request:
//!
//! 1. A value outside a member's `@pattern` is refused HTTP 400 `ValidationException`
//!    whose `Message` states `Member must satisfy regular expression pattern: ` followed
//!    by the expression the service PUBLISHES — the model's text with the `^`…`$` pair
//!    that wraps the whole expression dropped, and every control character inside it
//!    stated as one space. The CHECK is always the model's pattern as written: a value
//!    the model admits is never refused, whatever the clause quotes.
//! 2. The value half of a clause is the value the REQUEST carried, however long it was —
//!    never the framework's own elision of it (a 256-byte prefix plus `... [<n> bytes]`),
//!    which is wire text no caller ever sent and no AWS clause ever carries.
//!
//! Everything else in the message is the framework's own and is asserted exactly: the
//! envelope (`1 validation error detected: `), the lowerCamel member path and the
//! requirement sentence.
//!
//! The rows differ along the member and the shape behind it, along where the request
//! carries the value (a URI label, a query parameter, a JSON body member), along the
//! operation and HTTP method, and along the FORM of the model's expression (a top-level
//! alternation of two anchored branches, a plain anchored expression, one carrying an
//! escaped metacharacter, and one whose first branch is the empty-value anchor pair).
//! Every expression below is the model's own
//! (`smithy_query(query="shape", shape="Identifier,OutputUri,Description,ApplicationLogOutputUri")`).

use serde_json::{json, Value};

use super::stream_workflow::{as_label, call, emulator, ACCOUNT, REGION};

/// The wire error code of this service's input-validation refusal.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// `Identifier`'s `@pattern` as this service publishes it — the shape behind
/// `GetStreamGroup$Identifier`, `ListApplicationShaderCaches$Identifier`,
/// `TerminateStreamSession$Identifier` and `ListStreamUrls$StreamGroupIdentifier`.
///
/// The model declares
/// `^(^[a-zA-Z0-9-]+$)|(^arn:aws:gameliftstreams:([^:<LF>]*):([0-9]{12}):([^:<LF>]*)$)$`,
/// where `<LF>` is a literal line feed inside the ARN character class: the published form
/// drops the outer pair and states that line feed as a space.
const IDENTIFIER_PATTERN: &str =
    "(^[a-zA-Z0-9-]+$)|(^arn:aws:gameliftstreams:([^: ]*):([0-9]{12}):([^: ]*)$)";

/// `OutputUri`'s `@pattern` as this service publishes it (`ExportStreamSessionFiles`):
/// the model declares `^s3://.*(/|\.zip|\.ZIP)$`, whose escaped metacharacters survive the
/// drop of the outer pair untouched.
const OUTPUT_URI_PATTERN: &str = r"s3://.*(/|\.zip|\.ZIP)";

/// `Description`'s `@pattern` as this service publishes it: the model declares
/// `^[a-zA-Z0-9-_.!+@/][a-zA-Z0-9-_.!+@/ ]*$`, a plain anchored expression.
const DESCRIPTION_PATTERN: &str = "[a-zA-Z0-9-_.!+@/][a-zA-Z0-9-_.!+@/ ]*";

/// `ApplicationLogOutputUri`'s `@pattern` as this service publishes it: the model declares
/// `^$|^s3://([a-zA-Z0-9][a-zA-Z0-9._-]{1,61}[a-zA-Z0-9])(/[a-zA-Z0-9._-]+)*/?$`, whose
/// first branch is the pair that admits the empty value.
///
/// The drop is POSITIONAL — the leading `^` and the trailing `$`, the textual inverse of
/// the wrapping a model writes around a published expression — so an expression whose own
/// first branch opens with the pair keeps what is left of that branch. That is the stated
/// consequence of the tree's one implementation of the drop
/// (`service_common::validation::unanchored`), not a reading of this member: no recording
/// of this service quotes this member's expression.
const LOG_OUTPUT_URI_PATTERN: &str =
    "$|^s3://([a-zA-Z0-9][a-zA-Z0-9._-]{1,61}[a-zA-Z0-9])(/[a-zA-Z0-9._-]+)*/?";

/// An S3 URI the `OutputUri` pattern ADMITS, long enough that the framework's own clause
/// would elide it (its ceiling is 256 bytes) and still inside the member's `@length`
/// maximum of 1024.
fn long_admitted_output_uri() -> String {
    format!("s3://amzn-s3-demo-destination-bucket/{}/", "p".repeat(300))
}

/// An S3 URI the `OutputUri` pattern does NOT admit, past that same echo ceiling: the
/// clause states one requirement, the expression, and quotes the whole value.
fn long_refused_output_uri() -> String {
    format!("s3://amzn-s3-demo-destination-bucket/{}.tar", "p".repeat(300))
}

/// An S3 URI the pattern admits that is one character past `OutputUri`'s `@length`
/// maximum of 1024, so the only requirement it breaks is that bound.
fn over_long_output_uri() -> String {
    let prefix = "s3://amzn-s3-demo-destination-bucket/";
    let filler = "p".repeat(1025 - prefix.len() - 1);
    format!("{prefix}{filler}/")
}

/// Assert one answer is a 400 `ValidationException` and return the modelled `Message` it
/// carries.
fn validation_message(case: &str, status: u16, body: &Value) -> String {
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400, got {status} {body}"
    );
    assert_eq!(
        body.get("__type").and_then(Value::as_str),
        Some(VALIDATION_EXCEPTION),
        "case {case:?}: expected a {VALIDATION_EXCEPTION} body, got {body}"
    );
    body.get("Message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no modelled Message member in {body}"))
        .to_string()
}

/// The whole message a one-clause pattern refusal states.
fn pattern_refusal(value: &str, member: &str, pattern: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {pattern}"
    )
}

/// One pattern refusal: the case name, the request, the member the clause names, the value
/// it quotes and the expression it states.
type Row = (
    &'static str,
    &'static str,
    String,
    Option<Value>,
    &'static str,
    String,
    &'static str,
);

#[tokio::test]
async fn a_pattern_clause_quotes_the_expression_the_service_publishes() {
    let router = emulator();

    let rows: Vec<Row> = vec![
        // ---- a URI LABEL, on each operation that binds an identifier this way ----
        (
            "GetStreamGroup with an identifier outside its pattern",
            "GET",
            "/streamgroups/sg_bad.id".to_string(),
            None,
            "identifier",
            "sg_bad.id".to_string(),
            IDENTIFIER_PATTERN,
        ),
        (
            "ListApplicationShaderCaches with an identifier outside its pattern",
            "GET",
            "/applications/a_9ZY8X7Wv9/shadercaches".to_string(),
            None,
            "identifier",
            "a_9ZY8X7Wv9".to_string(),
            IDENTIFIER_PATTERN,
        ),
        (
            "TerminateStreamSession with an identifier outside its pattern",
            "DELETE",
            "/streamgroups/sg_9ZY8X7Wv6/streamsessions/ss-1".to_string(),
            None,
            "identifier",
            "sg_9ZY8X7Wv6".to_string(),
            IDENTIFIER_PATTERN,
        ),
        // ---- a QUERY parameter bound to the same shape ----
        (
            "ListStreamUrls with a stream group identifier outside its pattern",
            "GET",
            "/streamurls?StreamGroupIdentifier=sg_1AB2C3De9".to_string(),
            None,
            "streamGroupIdentifier",
            "sg_1AB2C3De9".to_string(),
            IDENTIFIER_PATTERN,
        ),
        // ---- JSON BODY members, on three other expressions ----
        (
            "ExportStreamSessionFiles with an output URI outside its pattern",
            "PUT",
            "/streamgroups/sg-1/streamsessions/ss-1/exportfiles".to_string(),
            Some(json!({"OutputUri": "s3://amzn-s3-demo-destination-bucket/session-files.tar"})),
            "outputUri",
            "s3://amzn-s3-demo-destination-bucket/session-files.tar".to_string(),
            OUTPUT_URI_PATTERN,
        ),
        (
            "UpdateApplication with a description outside its pattern",
            "PATCH",
            "/applications/a-1".to_string(),
            Some(json!({"Description": " leading space"})),
            "description",
            " leading space".to_string(),
            DESCRIPTION_PATTERN,
        ),
        (
            "UpdateApplication with a log output URI outside its pattern",
            "PATCH",
            "/applications/a-1".to_string(),
            Some(json!({"ApplicationLogOutputUri": "ftp://amzn-s3-demo-logs"})),
            "applicationLogOutputUri",
            "ftp://amzn-s3-demo-logs".to_string(),
            LOG_OUTPUT_URI_PATTERN,
        ),
        // ---- the value half, past the framework's own 256-byte echo ceiling ----
        (
            "ExportStreamSessionFiles with a long output URI outside its pattern",
            "PUT",
            "/streamgroups/sg-1/streamsessions/ss-1/exportfiles".to_string(),
            Some(json!({"OutputUri": long_refused_output_uri()})),
            "outputUri",
            long_refused_output_uri(),
            OUTPUT_URI_PATTERN,
        ),
    ];

    for (case, method, path, body, member, value, pattern) in &rows {
        let (status, got) = call(&router, method, path, body.clone()).await;
        let message = validation_message(case, status, &got);
        let expected = pattern_refusal(value, member, pattern);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert!(
            !message.contains('\n') && !message.contains('\r'),
            "case {case:?}: a published expression carries no control character, got \
             {message:?}"
        );
        assert!(
            !message.contains(&format!("pattern: ^{pattern}")),
            "case {case:?}: the model's outer anchor pair is not part of the published \
             expression, got {message:?}"
        );
    }
}

#[tokio::test]
async fn a_clause_quotes_the_whole_value_the_request_carried() {
    let router = emulator();
    // One element past `OutputUri`'s declared `@length` maximum of 1024, and inside the
    // expression the member publishes, so the only requirement it breaks is that bound —
    // and the value is far past the 256 bytes the framework's own clause elides at.
    let value = over_long_output_uri();
    let case = "ExportStreamSessionFiles one character past the OutputUri maximum";

    let (status, got) = call(
        &router,
        "PUT",
        "/streamgroups/sg-1/streamsessions/ss-1/exportfiles",
        Some(json!({"OutputUri": value.clone()})),
    )
    .await;
    let message = validation_message(case, status, &got);

    assert_eq!(
        message,
        format!(
            "1 validation error detected: Value '{value}' at 'outputUri' failed to satisfy \
             constraint: Member must have length less than or equal to 1024"
        ),
        "case {case:?}: expected the clause to quote the whole value, got {message:?}"
    );
    assert!(
        !message.contains("bytes]"),
        "case {case:?}: an elision marker is text no caller sent, got {message:?}"
    );
}

#[tokio::test]
async fn a_value_the_model_admits_is_never_refused_for_its_pattern() {
    let router = emulator();
    // The other side of the same rule: the CHECK runs the model's expression as written,
    // so a value it admits is served (or refused for a reason of its own) however the
    // clause would have quoted the expression. The rows span both branches of
    // `Identifier`'s alternation — a bare id and a full ARN — and an `OutputUri` whose
    // tail is each of the three the expression admits.
    let arn = format!("arn:aws:gameliftstreams:{REGION}:{ACCOUNT}:streamgroup/sg-1AB2C3De4");
    let rows: Vec<(&str, String, Option<Value>)> = vec![
        ("a bare identifier", "/streamgroups/sg-1AB2C3De4".to_string(), None),
        ("an ARN identifier", format!("/streamgroups/{}", as_label(&arn)), None),
        (
            "an output URI ending in a slash",
            "/streamgroups/sg-1/streamsessions/ss-1/exportfiles".to_string(),
            Some(json!({"OutputUri": "s3://amzn-s3-demo-destination-bucket/files/"})),
        ),
        (
            "an output URI ending in .zip",
            "/streamgroups/sg-1/streamsessions/ss-1/exportfiles".to_string(),
            Some(json!({"OutputUri": "s3://amzn-s3-demo-destination-bucket/files.zip"})),
        ),
        (
            "an output URI ending in .ZIP",
            "/streamgroups/sg-1/streamsessions/ss-1/exportfiles".to_string(),
            Some(json!({"OutputUri": "s3://amzn-s3-demo-destination-bucket/files.ZIP"})),
        ),
        (
            "a long output URI the expression admits",
            "/streamgroups/sg-1/streamsessions/ss-1/exportfiles".to_string(),
            Some(json!({"OutputUri": long_admitted_output_uri()})),
        ),
    ];

    for (case, path, body) in &rows {
        let method = if body.is_some() { "PUT" } else { "GET" };
        let (status, got) = call(&router, method, path, body.clone()).await;
        let stated = got
            .get("Message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            !stated.contains("regular expression pattern"),
            "case {case:?}: the model admits this value, got {status} {got}"
        );
    }
}
