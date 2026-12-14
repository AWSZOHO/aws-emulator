// SPDX-License-Identifier: CC0-1.0

//! What a `@pattern` refusal of an IDENTIFIER member states, over the wire (`POST /`,
//! `X-Amz-Target: CertificateManager.<Op>`, awsJson1_1).
//!
//! RULE: on the operations ACM serves its certificate and tag surface with, a constraint
//! violation is reported as `N validation error(s) detected: ` over one clause per
//! violation, each clause naming the input POSITION that failed and the requirement it
//! failed — `Value of the input at '<lowerCamel member path>' failed to satisfy constraint:
//! Member must satisfy regular expression pattern: <the member's modelled expression with
//! the model's `^` / `$` anchors stripped>` — and never the text the request carried at
//! that position.
//!
//! The tables below span what the rule generalises over rather than the one request a trace
//! recorded:
//!
//! * every operation of that surface whose input declares an ARN-typed member, so the
//!   subject is the rule's rather than one operation's: the reads, the writes, the
//!   certificate tag pair, the generic resource trio, and the paginated
//!   `ListCertificateDomainValidations`, whose member targets a DIFFERENT shape, with a
//!   pattern the model anchors only at its head — so the requirement is read off the
//!   member and not off one expression;
//! * the text classes an ARN pattern excludes (a non-ARN, another service's ARN, the
//!   private-CA service's, an uppercase scheme, a non-numeric account id, a missing
//!   resource id, a long text well inside the length bound, a space, and an emoji whose
//!   echo would be unrenderable);
//! * both member DEPTHS the surface validates — a top-level identifier and a tag pair's
//!   key or value inside a list element — and the one- and many-clause envelopes, so the
//!   count `N` and the clause joining are exercised too.
//!
//! The subject a position with no text rendering reads with (a blob, a `@sensitive`
//! member) is [`crate::constraint_clause_value_forms`]'s rule, and the whole tag-position
//! table is [`crate::tag_surface_refusal_subject`]'s; neither is restated here.

use serde_json::{json, Value};

use crate::certificate_lifecycle::{call, error_code, error_message, router, ACCOUNT, REGION};

/// How a clause of this surface names the subject of a position the request carried a
/// value at: the position, and nothing of the text that arrived there.
const WITHHOLDING_SUBJECT: &str = "Value of the input at";

/// The `@pattern` of `com.amazonaws.acm#Arn` as a clause reports it — the modelled
/// expression without the `^` / `$` the model anchors it with
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#Arn")`).
const ARN_PATTERN: &str = r"arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*";

/// The `@pattern` of `com.amazonaws.acm#CertificateArn` as a clause reports it. The model
/// anchors this one at its HEAD only, so the expression describes a valid PREFIX and the
/// clause states it end to end — the modelled expression followed by the any-text tail the
/// model left implicit
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#CertificateArn")`).
const CERTIFICATE_ARN_PATTERN: &str =
    r"arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:certificate/[\w+=,.@-]+.*";

/// The `@pattern` both tag shapes declare, as a clause reports it
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#TagKey,com.amazonaws.acm#TagValue")`).
const TAG_PATTERN: &str = r"([\p{L}\p{Z}\p{N}_.:/=+\-@]*)";

/// `com.amazonaws.acm#Arn`'s modelled minimum length (`len 20..2048`).
const ARN_MIN_LENGTH: usize = 20;

/// The requirement a `@pattern` violation states.
fn pattern_requirement(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// The requirement a `@length` minimum violation states.
fn min_length_requirement(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// One clause: the position it names and the requirement it states.
fn clause(path: &str, requirement: &str) -> String {
    format!("{WITHHOLDING_SUBJECT} '{path}' failed to satisfy constraint: {requirement}")
}

/// The AWS envelope over `clauses`, in the order they are stated.
fn envelope(clauses: &[String]) -> String {
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        n => format!("{n} validation errors detected: {}", clauses.join("; ")),
    }
}

/// An operation of this surface that takes an identifier: what it exercises, the member
/// the request spells the identifier with, the path a clause names it by, the expression
/// that member's shape declares, whether that expression is anchored at its TAIL (an
/// unanchored tail admits any text a valid identifier is a prefix of), and the operation's
/// other required members, each valid so the identifier is the only thing refused.
struct Target {
    operation: &'static str,
    member: &'static str,
    path: &'static str,
    expression: &'static str,
    anchored_tail: bool,
    extra: Value,
}

/// A base64 blob of `text`, for the one operation that requires a passphrase.
fn blob(text: &str) -> Value {
    json!(aws_smithy_types::base64::encode(text.as_bytes()))
}

/// Every operation of the certificate and tag surface whose input declares an ARN-typed
/// member (`smithy_query(query="digest")` over this service, then
/// `smithy_query(query="operation", operation=...)` for each one's required members).
fn targets() -> Vec<Target> {
    let one_pair = json!({ "Tags": [{ "Key": "env", "Value": "dev" }] });
    vec![
        // The reads.
        Target {
            operation: "DescribeCertificate",
            member: "CertificateArn",
            path: "certificateArn",
            expression: ARN_PATTERN,
            anchored_tail: true,
            extra: json!({}),
        },
        Target {
            operation: "ListTagsForCertificate",
            member: "CertificateArn",
            path: "certificateArn",
            expression: ARN_PATTERN,
            anchored_tail: true,
            extra: json!({}),
        },
        Target {
            operation: "GetCertificate",
            member: "CertificateArn",
            path: "certificateArn",
            expression: ARN_PATTERN,
            anchored_tail: true,
            extra: json!({}),
        },
        Target {
            operation: "ListTagsForResource",
            member: "ResourceArn",
            path: "resourceArn",
            expression: ARN_PATTERN,
            anchored_tail: true,
            extra: json!({}),
        },
        // The writes.
        Target {
            operation: "DeleteCertificate",
            member: "CertificateArn",
            path: "certificateArn",
            expression: ARN_PATTERN,
            anchored_tail: true,
            extra: json!({}),
        },
        Target {
            operation: "RenewCertificate",
            member: "CertificateArn",
            path: "certificateArn",
            expression: ARN_PATTERN,
            anchored_tail: true,
            extra: json!({}),
        },
        Target {
            operation: "ExportCertificate",
            member: "CertificateArn",
            path: "certificateArn",
            expression: ARN_PATTERN,
            anchored_tail: true,
            extra: json!({ "Passphrase": blob("passphrase") }),
        },
        Target {
            operation: "RevokeCertificate",
            member: "CertificateArn",
            path: "certificateArn",
            expression: ARN_PATTERN,
            anchored_tail: true,
            extra: json!({ "RevocationReason": "UNSPECIFIED" }),
        },
        Target {
            operation: "UpdateCertificateOptions",
            member: "CertificateArn",
            path: "certificateArn",
            expression: ARN_PATTERN,
            anchored_tail: true,
            extra: json!({ "Options": { "ValidationMethod": "DNS" } }),
        },
        Target {
            operation: "ResendValidationEmail",
            member: "CertificateArn",
            path: "certificateArn",
            expression: ARN_PATTERN,
            anchored_tail: true,
            extra: json!({ "Domain": "example.com", "ValidationDomain": "example.com" }),
        },
        // The certificate tag pair and the generic resource pair, whose identifier is a
        // member of another name.
        Target {
            operation: "AddTagsToCertificate",
            member: "CertificateArn",
            path: "certificateArn",
            expression: ARN_PATTERN,
            anchored_tail: true,
            extra: one_pair.clone(),
        },
        Target {
            operation: "RemoveTagsFromCertificate",
            member: "CertificateArn",
            path: "certificateArn",
            expression: ARN_PATTERN,
            anchored_tail: true,
            extra: json!({ "Tags": [{ "Key": "env" }] }),
        },
        Target {
            operation: "TagResource",
            member: "ResourceArn",
            path: "resourceArn",
            expression: ARN_PATTERN,
            anchored_tail: true,
            extra: one_pair,
        },
        Target {
            operation: "UntagResource",
            member: "ResourceArn",
            path: "resourceArn",
            expression: ARN_PATTERN,
            anchored_tail: true,
            extra: json!({ "TagKeys": ["env"] }),
        },
        // The member targeting the OTHER ARN shape, whose expression the model anchors at
        // its head alone.
        Target {
            operation: "ListCertificateDomainValidations",
            member: "CertificateArn",
            path: "certificateArn",
            expression: CERTIFICATE_ARN_PATTERN,
            anchored_tail: false,
            extra: json!({}),
        },
    ]
}

/// One rejected identifier: what it exercises, the text, and whether a valid certificate
/// ARN is a PREFIX of it — such a text satisfies an expression anchored only at its head,
/// so it is a case for the members whose pattern is anchored at both ends.
struct Rejected {
    what: &'static str,
    text: String,
    prefixed_by_a_valid_arn: bool,
}

/// The texts the rule is asserted over: the classes an ACM ARN pattern excludes. None is
/// shorter than the modelled minimum length, so the pattern is the only requirement each
/// one fails.
fn rejected_identifiers() -> Vec<Rejected> {
    let valid_prefix = format!("arn:aws:acm:{REGION}:{ACCOUNT}:certificate/abcdef");
    vec![
        Rejected {
            what: "a text that is no ARN at all",
            text: "not-an-acm-arn-0123456789".to_string(),
            prefixed_by_a_valid_arn: false,
        },
        Rejected {
            what: "an ARN of another service",
            text: format!("arn:aws:iam::{ACCOUNT}:user/alice"),
            prefixed_by_a_valid_arn: false,
        },
        Rejected {
            what: "an ARN of the private-CA service",
            text: format!("arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/abcdef"),
            prefixed_by_a_valid_arn: false,
        },
        Rejected {
            what: "an uppercase scheme",
            text: format!("ARN:AWS:ACM:{REGION}:{ACCOUNT}:certificate/abcdef"),
            prefixed_by_a_valid_arn: false,
        },
        Rejected {
            what: "a non-numeric account id",
            text: format!("arn:aws:acm:{REGION}:12345678901x:certificate/abcdef"),
            prefixed_by_a_valid_arn: false,
        },
        Rejected {
            what: "a missing resource id",
            text: format!("arn:aws:acm:{REGION}:{ACCOUNT}:certificate/"),
            prefixed_by_a_valid_arn: false,
        },
        Rejected {
            what: "a long text well inside the length maximum",
            text: "x".repeat(300),
            prefixed_by_a_valid_arn: false,
        },
        Rejected {
            what: "a space in the resource id",
            text: format!("{valid_prefix} and more"),
            prefixed_by_a_valid_arn: true,
        },
        Rejected {
            what: "an emoji in the resource id, whose echo would be unrenderable",
            text: format!("{valid_prefix}-\u{1F680}"),
            prefixed_by_a_valid_arn: true,
        },
    ]
}

/// RULE: a `@pattern` refusal of an identifier member names the position and the member's
/// unanchored expression, and states nothing of the text the request carried there — on
/// every operation of this surface that takes an identifier, for every text class the
/// pattern excludes.
#[tokio::test]
async fn an_identifier_pattern_clause_names_the_position_and_states_no_value() {
    let router = router();

    for target in targets() {
        for rejected in rejected_identifiers() {
            if rejected.prefixed_by_a_valid_arn && !target.anchored_tail {
                // A valid identifier is a prefix of this text, which an expression
                // anchored only at its head admits: there is no refusal to word.
                continue;
            }
            let case = format!(
                "{} on {} ({})",
                rejected.what, target.operation, target.member
            );
            let mut body = target.extra.clone();
            body[target.member] = json!(rejected.text);

            let (status, response) = call(&router, target.operation, &body).await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected 400 ValidationException, got {status} {response}"
            );
            let stated = error_message(&response);
            assert_eq!(
                stated,
                envelope(&[clause(target.path, &pattern_requirement(target.expression))]),
                "case {case:?}: expected the position-only pattern clause, got {stated:?}"
            );
            let rendered = response.to_string();
            assert!(
                !rendered.contains(&rejected.text),
                "case {case:?}: the rejected text {:?} must appear nowhere in the answer, got \
                 {rendered}",
                rejected.text
            );
        }
    }
}

/// One many-clause row: what it exercises, the operation, the body, the texts the request
/// carries at the refused positions, and the clauses the answer states.
struct ManyClause {
    what: &'static str,
    operation: &'static str,
    body: Value,
    submitted: Vec<String>,
    clauses: Vec<String>,
}

/// RULE (the same wording over a many-clause envelope): every clause of a refusal that
/// found more than one violation names its own position and states nothing of the text at
/// it — across the constraint kinds one member can fail at once and across both member
/// depths this surface validates.
#[tokio::test]
async fn every_clause_of_a_many_clause_envelope_withholds_its_value() {
    let router = router();
    let malformed = "not-an-acm-arn-0123456789";

    let rows: Vec<ManyClause> = vec![
        ManyClause {
            what: "an identifier that is both under its minimum length and outside its pattern",
            operation: "DescribeCertificate",
            body: json!({ "CertificateArn": "" }),
            submitted: vec![],
            clauses: vec![
                clause("certificateArn", &min_length_requirement(ARN_MIN_LENGTH)),
                clause("certificateArn", &pattern_requirement(ARN_PATTERN)),
            ],
        },
        ManyClause {
            what: "a malformed identifier and a tag key outside the tag pattern",
            operation: "AddTagsToCertificate",
            body: json!({
                "CertificateArn": malformed,
                "Tags": [{ "Key": "invalid#key!", "Value": "dev" }],
            }),
            submitted: vec![malformed.to_string(), "invalid#key!".to_string()],
            clauses: vec![
                clause("certificateArn", &pattern_requirement(ARN_PATTERN)),
                clause("tags.1.member.key", &pattern_requirement(TAG_PATTERN)),
            ],
        },
        ManyClause {
            what: "a malformed identifier and a tag value outside the tag pattern",
            operation: "TagResource",
            body: json!({
                "ResourceArn": malformed,
                "Tags": [{ "Key": "env", "Value": "rocket-\u{1F680}-emoji" }],
            }),
            submitted: vec![malformed.to_string(), "rocket-\u{1F680}-emoji".to_string()],
            clauses: vec![
                clause("resourceArn", &pattern_requirement(ARN_PATTERN)),
                clause("tags.1.member.value", &pattern_requirement(TAG_PATTERN)),
            ],
        },
    ];

    for ManyClause {
        what: case,
        operation,
        body,
        submitted,
        clauses,
    } in rows
    {
        let (status, response) = call(&router, operation, &body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {response}"
        );
        let stated = error_message(&response);
        let expected_prefix = format!("{} validation errors detected: ", clauses.len());
        let Some(body_of_the_envelope) = stated.strip_prefix(&expected_prefix) else {
            panic!("case {case:?}: expected the envelope {expected_prefix:?}, got {stated:?}");
        };
        // The clause SET is asserted rather than its order: the order is the validating
        // walk's, the wording of each clause is this service's.
        let mut found: Vec<&str> = body_of_the_envelope.split("; ").collect();
        found.sort_unstable();
        let mut expected: Vec<&str> = clauses.iter().map(String::as_str).collect();
        expected.sort_unstable();
        assert_eq!(
            found, expected,
            "case {case:?}: expected one position-only clause per violation, got {stated:?}"
        );
        let rendered = response.to_string();
        for text in &submitted {
            assert!(
                !rendered.contains(text),
                "case {case:?}: the rejected text {text:?} must appear nowhere in the answer, \
                 got {rendered}"
            );
        }
    }
}

/// RULE (the other half): an identifier the pattern ADMITS is past the constraint gate, so
/// the refusals above are the modelled pattern's doing rather than a member this emulator
/// turns away — a well-formed ARN of a certificate that does not exist is answered on the
/// STORE instead, with no constraint clause at all.
#[tokio::test]
async fn a_well_formed_identifier_is_past_the_pattern_gate() {
    let router = router();
    let absent = format!("arn:aws:acm:{REGION}:{ACCOUNT}:certificate/{}", "a".repeat(32));

    for operation in ["DescribeCertificate", "ListTagsForCertificate"] {
        let (status, response) = call(
            &router,
            operation,
            &json!({ "CertificateArn": absent.clone() }),
        )
        .await;
        let stated = error_message(&response);
        assert!(
            !stated.contains("failed to satisfy constraint"),
            "case a well-formed ARN on {operation}: the pattern gate must admit it, got \
             {status} {response}"
        );
    }
}
