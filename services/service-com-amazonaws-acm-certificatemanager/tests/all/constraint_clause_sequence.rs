// SPDX-License-Identifier: CC0-1.0

//! The SEQUENCE of the clauses a constraint refusal states, and the `@pattern` expression
//! each pattern clause states, over the wire (`POST /`,
//! `X-Amz-Target: CertificateManager.<Op>`, awsJson1_1).
//!
//! RULE 1 (the sequence): the clauses of a `ValidationException` name the input POSITIONS
//! in the order the request presents them, and the several clauses about ONE position are
//! stated — on the operations ACM serves its certificate and tag surface with — by what
//! each requirement is about: the bound the value went PAST, then the FORM it had to have,
//! then the bound it fell SHORT of. The layer in front of the ACME operations, whose
//! clauses quote the value instead of withholding it, keeps the order it checked the
//! requirements in, which is the length bound before the expression; so the sequence is a
//! property of the layer that worded the refusal, not of the member or of the constraint.
//!
//! RULE 2 (the expression): a pattern clause states the expression the value has to match
//! END TO END. A model expression anchored at both ends is that expression with its `^`
//! and `$` dropped; one anchored at its HEAD alone describes a valid PREFIX and admits any
//! tail after it, so the clause states that tail too.
//!
//! The tables below span what the rules generalise over rather than one recorded request:
//! the constraint classes a single value can break at once (a length maximum with an
//! expression, a length minimum with an expression), the member DEPTHS this service
//! validates (a top-level identifier or token, and a tag pair's key inside a list
//! element), a refusal naming TWO positions as well as one, both wording layers, and
//! members whose modelled expression is anchored at both ends beside the one anchored only
//! at its head.

use serde_json::{json, Value};

use crate::certificate_lifecycle::{call, error_code, error_message, router, ACCOUNT, REGION};

/// How a clause of the certificate and tag surface names the subject of a position the
/// request carried a value at: the position alone.
const WITHHELD_SUBJECT: &str = "Value of the input at";

/// The `@pattern` of `com.amazonaws.acm#Arn`, anchored at both ends, so the clause states
/// it with the anchors dropped and nothing added
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#Arn")`).
const ARN_PATTERN: &str = r"arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*";

/// The `@pattern` of `com.amazonaws.acm#CertificateArn`, anchored at its HEAD alone, so
/// the clause states the modelled expression and the any-text tail it admits
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#CertificateArn")`).
const CERTIFICATE_ARN_PATTERN: &str =
    r"arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:certificate/[\w+=,.@-]+.*";

/// The `@pattern` of `com.amazonaws.acm#TagKey`
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#TagKey")`).
const TAG_KEY_PATTERN: &str = r"([\p{L}\p{Z}\p{N}_.:/=+\-@]*)";

/// The `@pattern` of `com.amazonaws.acm#IdempotencyToken`
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#IdempotencyToken")`).
const IDEMPOTENCY_TOKEN_PATTERN: &str = r"\w+";

/// The `@pattern` of `com.amazonaws.acm#RoleArn`, the ACME binding's role member
/// (`smithy_query(query="operation", operation="CreateAcmeExternalAccountBinding")`).
const ROLE_ARN_PATTERN: &str = r"arn:aws[a-z-]*:iam::[0-9]{12}:role/.+";

/// `com.amazonaws.acm#TagKey`'s modelled length maximum.
const TAG_KEY_MAX_LENGTH: usize = 128;

/// `com.amazonaws.acm#IdempotencyToken`'s modelled length maximum.
const IDEMPOTENCY_TOKEN_MAX_LENGTH: usize = 32;

/// `com.amazonaws.acm#Arn`'s and `com.amazonaws.acm#CertificateArn`'s modelled length
/// minimum.
const ARN_MIN_LENGTH: usize = 20;

/// The requirement a `@length` minimum violation states.
fn min_length(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The requirement a `@length` maximum violation states.
fn max_length(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// The requirement a `@pattern` violation states.
fn pattern(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// One clause of the certificate and tag surface: the position it names, with no part of
/// the value that arrived there, and the requirement it states.
fn withheld_clause(path: &str, requirement: &str) -> String {
    format!("{WITHHELD_SUBJECT} '{path}' failed to satisfy constraint: {requirement}")
}

/// One clause of the layer in front of the ACME operations: the position, the value the
/// request carried there, and the requirement it states.
fn quoted_clause(path: &str, value: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{path}' failed to satisfy constraint: {requirement}")
}

/// The AWS envelope over `clauses`, in the order they are stated.
fn envelope(clauses: &[String]) -> String {
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        n => format!("{n} validation errors detected: {}", clauses.join("; ")),
    }
}

/// A certificate ARN the model's `@length` and `@pattern` both admit, so a refusal of a
/// request carrying it is about the OTHER member the request names.
fn well_formed_arn() -> String {
    format!("arn:aws:acm:{REGION}:{ACCOUNT}:certificate/11111111-2222-3333-4444-555555555555")
}

/// One row of either table: what it exercises, the operation, the request body, and the
/// whole message the answer must state.
struct Row {
    what: &'static str,
    operation: &'static str,
    body: Value,
    message: String,
}

/// Assert every row's refusal: HTTP 400, `ValidationException`, and the exact message.
async fn assert_rows(rows: Vec<Row>) {
    let router = router();

    for Row {
        what,
        operation,
        body,
        message,
    } in rows
    {
        let (status, response) = call(&router, operation, &body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {what:?} ({operation}): expected 400 ValidationException, got {status} \
             {response}"
        );
        let stated = error_message(&response);
        assert_eq!(
            stated, message,
            "case {what:?} ({operation}): expected {message:?}, got {stated:?}"
        );
    }
}

/// RULE 1: several clauses about one position are stated by what each requirement is
/// about, and the positions keep the order the request presents them in.
#[tokio::test]
async fn clauses_about_one_position_are_stated_by_requirement_class() {
    let arn = well_formed_arn();
    let long_bad_key = format!("{}#", "k".repeat(TAG_KEY_MAX_LENGTH));
    let long_bad_token = "token-with-dashes-and-well-past-the-modelled-maximum".to_string();

    let rows = vec![
        // A value under a length MINIMUM and outside its expression: the form first.
        Row {
            what: "a certificateArn under its minimum length and outside its pattern",
            operation: "ListCertificateDomainValidations",
            body: json!({ "CertificateArn": "arn:aws:acm:us-w" }),
            message: envelope(&[
                withheld_clause("certificateArn", &pattern(CERTIFICATE_ARN_PATTERN)),
                withheld_clause("certificateArn", &min_length(ARN_MIN_LENGTH)),
            ]),
        },
        Row {
            what: "a resourceArn under its minimum length and outside its pattern",
            operation: "ListTagsForResource",
            body: json!({ "ResourceArn": "arn:aws:acm:x" }),
            message: envelope(&[
                withheld_clause("resourceArn", &pattern(ARN_PATTERN)),
                withheld_clause("resourceArn", &min_length(ARN_MIN_LENGTH)),
            ]),
        },
        Row {
            what: "an empty idempotencyToken, under its minimum and outside its pattern",
            operation: "PutAccountConfiguration",
            body: json!({ "IdempotencyToken": "" }),
            message: envelope(&[
                withheld_clause("idempotencyToken", &pattern(IDEMPOTENCY_TOKEN_PATTERN)),
                withheld_clause("idempotencyToken", &min_length(1)),
            ]),
        },
        // A value over a length MAXIMUM and outside its expression: the bound first.
        Row {
            what: "an idempotencyToken over its maximum length and outside its pattern",
            operation: "PutAccountConfiguration",
            body: json!({ "IdempotencyToken": long_bad_token }),
            message: envelope(&[
                withheld_clause(
                    "idempotencyToken",
                    &max_length(IDEMPOTENCY_TOKEN_MAX_LENGTH),
                ),
                withheld_clause("idempotencyToken", &pattern(IDEMPOTENCY_TOKEN_PATTERN)),
            ]),
        },
        // The same pair one member DEEPER: a tag key inside a list element.
        Row {
            what: "a tag key over its maximum length and outside its pattern",
            operation: "AddTagsToCertificate",
            body: json!({
                "CertificateArn": arn,
                "Tags": [{ "Key": long_bad_key, "Value": "dev" }],
            }),
            message: envelope(&[
                withheld_clause("tags.1.member.key", &max_length(TAG_KEY_MAX_LENGTH)),
                withheld_clause("tags.1.member.key", &pattern(TAG_KEY_PATTERN)),
            ]),
        },
        // TWO positions, one of them with two clauses: the positions keep the order the
        // request presents them in, and a position's clauses stay together.
        Row {
            what: "a malformed certificateArn beside a tag key breaking two requirements",
            operation: "AddTagsToCertificate",
            body: json!({
                "CertificateArn": "not-an-acm-arn-0123456789",
                "Tags": [{ "Key": long_bad_key, "Value": "dev" }],
            }),
            message: envelope(&[
                withheld_clause("certificateArn", &pattern(ARN_PATTERN)),
                withheld_clause("tags.1.member.key", &max_length(TAG_KEY_MAX_LENGTH)),
                withheld_clause("tags.1.member.key", &pattern(TAG_KEY_PATTERN)),
            ]),
        },
        // The OTHER wording layer, on the same constraint pair as the third row: its
        // clauses quote the value, and it states them in the order it checked them.
        Row {
            what: "an empty roleArn on an ACME operation, the other layer's order",
            operation: "CreateAcmeExternalAccountBinding",
            body: json!({
                "AcmeEndpointArn":
                    format!("arn:aws:acm:{REGION}:{ACCOUNT}:acme-endpoint/11111111-2222-3333"),
                "RoleArn": "",
            }),
            message: envelope(&[
                quoted_clause("roleArn", "", &min_length(1)),
                quoted_clause("roleArn", "", &pattern(ROLE_ARN_PATTERN)),
            ]),
        },
    ];

    assert_rows(rows).await;
}

/// RULE 2: a pattern clause states the expression the value has to match end to end —
/// with the any-text tail for the one member whose modelled expression is anchored at its
/// head alone, and with nothing added for the members anchored at both ends.
#[tokio::test]
async fn a_pattern_clause_states_the_expression_end_to_end() {
    // A text long enough to satisfy every length minimum below, so the expression is the
    // only requirement each row fails.
    let malformed = "not-an-acm-arn-0123456789";

    let rows = vec![
        Row {
            what: "a member whose expression is anchored at its head alone",
            operation: "ListCertificateDomainValidations",
            body: json!({ "CertificateArn": malformed }),
            message: envelope(&[withheld_clause(
                "certificateArn",
                &pattern(CERTIFICATE_ARN_PATTERN),
            )]),
        },
        Row {
            what: "an identifier whose expression is anchored at both ends",
            operation: "DescribeCertificate",
            body: json!({ "CertificateArn": malformed }),
            message: envelope(&[withheld_clause("certificateArn", &pattern(ARN_PATTERN))]),
        },
        Row {
            what: "the generic resource identifier, anchored at both ends",
            operation: "ListTagsForResource",
            body: json!({ "ResourceArn": malformed }),
            message: envelope(&[withheld_clause("resourceArn", &pattern(ARN_PATTERN))]),
        },
        Row {
            what: "a token whose expression is anchored at both ends",
            operation: "PutAccountConfiguration",
            body: json!({ "IdempotencyToken": "token-with-dashes" }),
            message: envelope(&[withheld_clause(
                "idempotencyToken",
                &pattern(IDEMPOTENCY_TOKEN_PATTERN),
            )]),
        },
        // The same rule under the other wording layer: the tail is a property of the
        // MODEL's anchoring, not of the layer that worded the clause.
        Row {
            what: "an ACME role ARN, anchored at both ends, on the quoting layer",
            operation: "CreateAcmeExternalAccountBinding",
            body: json!({
                "AcmeEndpointArn":
                    format!("arn:aws:acm:{REGION}:{ACCOUNT}:acme-endpoint/11111111-2222-3333"),
                "RoleArn": malformed,
            }),
            message: envelope(&[quoted_clause(
                "roleArn",
                malformed,
                &pattern(ROLE_ARN_PATTERN),
            )]),
        },
    ];

    assert_rows(rows).await;
}
