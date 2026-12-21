// SPDX-License-Identifier: CC0-1.0

//! What a statement's resource element has to LOOK like for IAM to store the document, end to
//! end over the awsQuery wire.
//!
//! RULE pinned here: **an identity-based policy's `Resource`/`NotResource` value names a
//! resource when it is the wildcard `*` or is written in the ARN FORM — six colon-delimited
//! fields — whatever its LEADING field says. IAM stores such a document verbatim, so a read
//! reports the value exactly as it was written, and the grant it describes then matches only a
//! request whose resource is spelled that way: a six-field value whose prefix is not `arn`
//! matches nothing and grants nothing. A value with FEWER fields names no resource at all, and
//! the write is refused `MalformedPolicyDocumentException` (awsQuery code
//! `MalformedPolicyDocument`, HTTP 400) worded `Resource <value> must be in ARN format or
//! "*".` with nothing embedded.**
//!
//! SOURCE for the form: the IAM user guide's ARN reference —
//! `arn:partition:service:region:account-id:resource-id` — whose resource field may itself
//! carry colons, so the form is six fields read as a minimum. The wildcard the policy language
//! admits in place of an ARN is the `Resource` element's own reference.
//!
//! The rows differ along what the rule generalises over: how many fields the value is written
//! with, what its leading field says (`arn`, another word, another case of `arn`, nothing at
//! all), whether the resource field carries colons of its own, which spelling of the element
//! carries the value (`Resource`, `NotResource`), the form the element takes (a string, a
//! list), and which statement of a two-statement document carries it.
//!
//! The awsQuery harness is the one `tests/all/user_lifecycle.rs` owns and the simulation
//! helpers are `tests/all/policy_simulation.rs`'s, so a request a row drives is built exactly
//! one way.

use crate::policy_simulation::{reported, simulate, ALLOWED, IMPLICIT_DENY};
use crate::user_lifecycle::{account_id, call, document_element, element, error_code, router};

/// The awsQuery error code the model fixes for `MalformedPolicyDocumentException`
/// (`awsQueryError` on the error shape), which is what a client branches on.
const MALFORMED: &str = "MalformedPolicyDocument";

/// The awsQuery error code a read of an inline policy that was never embedded answers with.
const NO_SUCH_ENTITY: &str = "NoSuchEntity";

/// A trust policy every role here is created with; the trust document is not under test.
const TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"dlm.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The role the inline writes below are addressed to.
const ROLE_NAME: &str = "resource-form-role";

/// One document, the resource value it is written about, and whether the language reads that
/// value as naming a resource — `None` for a value it does, and the sentence's subject for one
/// it does not.
struct Row {
    case: &'static str,
    document: &'static str,
    /// The value a refusal must name, or `None` for a document IAM stores.
    refused: Option<&'static str>,
}

/// Every row: the accepted forms first, then the ones that name no resource.
const ROWS: &[Row] = &[
    Row {
        case: "the ARN form with the arn prefix",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"dynamodb:GetItem","Resource":"arn:aws:dynamodb:us-east-1:000000000000:table/catalog"}]}"#,
        refused: None,
    },
    Row {
        case: "the wildcard in place of an ARN",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"dynamodb:GetItem","Resource":"*"}]}"#,
        refused: None,
    },
    Row {
        case: "six fields whose leading field is another word",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"dynamodb:GetItem","Resource":"arnx:aws:dynamodb:us-east-1:000000000000:table/catalog"}]}"#,
        refused: None,
    },
    Row {
        case: "six fields whose leading field is arn in another case",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"ARN:aws:s3:::reports/quarterly"}]}"#,
        refused: None,
    },
    Row {
        case: "six fields whose leading field is empty",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":":aws:s3:::reports/quarterly"}]}"#,
        refused: None,
    },
    Row {
        case: "six fields whose resource field carries colons of its own",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"logs:PutLogEvents","Resource":"arnx:aws:logs:us-east-1:000000000000:log-group:audit:*"}]}"#,
        refused: None,
    },
    Row {
        case: "six fields under NotResource",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Deny","Action":"s3:DeleteObject","NotResource":"arnx:aws:s3:::public/safe"}]}"#,
        refused: None,
    },
    Row {
        case: "six fields listed beside an arn-prefixed value",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"dynamodb:GetItem","Resource":["arn:aws:dynamodb:us-east-1:000000000000:table/one","arnx:aws:dynamodb:us-east-1:000000000000:table/two"]}]}"#,
        refused: None,
    },
    Row {
        case: "six fields in the second statement of a document",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"dynamodb:GetItem","Resource":"*"},{"Effect":"Allow","Action":"dynamodb:PutItem","Resource":"arnx:aws:dynamodb:us-east-1:000000000000:table/two"}]}"#,
        refused: None,
    },
    // Fewer fields than the form takes: the value names no resource, whatever its leading
    // field says.
    Row {
        case: "five fields, one short of the form",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"dynamodb:GetItem","Resource":"arnx:aws:dynamodb:us-east-1:000000000000"}]}"#,
        refused: Some("arnx:aws:dynamodb:us-east-1:000000000000"),
    },
    Row {
        case: "a bare resource path",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"dynamodb:GetItem","Resource":"table/catalog"}]}"#,
        refused: Some("table/catalog"),
    },
    Row {
        case: "a five-field value under NotResource",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Deny","Action":"s3:DeleteObject","NotResource":"arnx:aws:s3::000000000000"}]}"#,
        refused: Some("arnx:aws:s3::000000000000"),
    },
    Row {
        case: "a short value listed after one of the ARN form",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"dynamodb:GetItem","Resource":["arnx:aws:dynamodb:us-east-1:000000000000:table/one","table/two"]}]}"#,
        refused: Some("table/two"),
    },
];

/// The sentence IAM refuses a resource value that names no resource with.
fn must_be_an_arn(value: &str) -> String {
    format!("Resource {value} must be in ARN format or \"*\".")
}

/// RULE: see the module docs — the ARN FORM, not the leading field, is what the language reads,
/// and a document whose every resource value takes that form (or is the wildcard) is stored
/// verbatim while one naming a value of fewer fields is refused and embeds nothing.
#[tokio::test]
async fn a_resource_value_is_read_by_its_arn_form_and_stored_as_written() {
    let router = router();
    let (status, created) = call(
        &router,
        "CreateRole",
        &[
            ("RoleName", ROLE_NAME),
            ("AssumeRolePolicyDocument", TRUST_POLICY),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture CreateRole must succeed, got {status}: {created}"
    );

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let policy_name = format!("resource-form-{index:02}");
        let (status, body) = call(
            &router,
            "PutRolePolicy",
            &[
                ("RoleName", ROLE_NAME),
                ("PolicyName", policy_name.as_str()),
                ("PolicyDocument", row.document),
            ],
        )
        .await;
        let (read_status, read_body) = call(
            &router,
            "GetRolePolicy",
            &[
                ("RoleName", ROLE_NAME),
                ("PolicyName", policy_name.as_str()),
            ],
        )
        .await;

        match row.refused {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the document {:?} to be stored, got {status}: {body}",
                    row.document
                );
                assert_eq!(
                    read_status, 200,
                    "case {case:?}: the embedded policy must be readable, got {read_status}: \
                     {read_body}"
                );
                let stored = document_element(&read_body, "PolicyDocument");
                assert_eq!(
                    stored, row.document,
                    "case {case:?}: expected the document reported exactly as written, got \
                     {stored:?}"
                );
            }
            Some(value) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400 for {:?}, got {status}: {body}",
                    row.document
                );
                let code = error_code(&body);
                assert_eq!(
                    code, MALFORMED,
                    "case {case:?}: expected the modelled awsQuery code {MALFORMED}, got {code:?}: \
                     {body}"
                );
                let message = element(&body, "Message");
                let expected = must_be_an_arn(value);
                assert_eq!(
                    message, expected,
                    "case {case:?}: expected the refusal worded {expected:?}, got {message:?}"
                );
                assert_eq!(
                    read_status, 404,
                    "case {case:?}: a refused write must embed nothing, got {read_status}: \
                     {read_body}"
                );
                let read_code = error_code(&read_body);
                assert_eq!(
                    read_code, NO_SUCH_ENTITY,
                    "case {case:?}: expected {NO_SUCH_ENTITY} from GetRolePolicy, got \
                     {read_code:?}: {read_body}"
                );
            }
        }
    }
}

/// RULE: see the module docs — a stored grant whose resource is written in the ARN form but
/// with another leading field matches NO request, so the decision over the resource the caller
/// really addresses is the implicit deny, while the same grant written with the `arn` prefix
/// allows it. The mismatch is decided at authorization time, which is what makes the write's
/// acceptance a report of the document rather than of the permission.
#[tokio::test]
async fn a_grant_whose_resource_prefix_is_not_arn_matches_no_request() {
    let router = router();
    let table = format!(
        "arn:aws:dynamodb:us-east-1:{}:table/catalog",
        account_id()
    );
    let unprefixed = table
        .strip_prefix("arn")
        .map(|tail| format!("arnx{tail}"))
        .expect("the table ARN carries the arn prefix");

    // Each row: the value one user's grant names, and the decision the simulation must then
    // report for `dynamodb:GetItem` on the table the caller addresses.
    let rows = [
        ("the grant written with the arn prefix", table.clone(), ALLOWED),
        (
            "the same grant with another leading field",
            unprefixed.clone(),
            IMPLICIT_DENY,
        ),
        ("the wildcard, which names every resource", "*".to_string(), ALLOWED),
    ];

    for (index, (case, resource, expected)) in rows.iter().enumerate() {
        let user = format!("resource-form-user-{index:02}");
        let (status, created) = call(&router, "CreateUser", &[("UserName", user.as_str())]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateUser must succeed, got {status}: {created}"
        );
        let arn = element(&created, "Arn");
        let document = format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"dynamodb:GetItem","Resource":"{resource}"}}]}}"#
        );
        let (status, put) = call(
            &router,
            "PutUserPolicy",
            &[
                ("UserName", user.as_str()),
                ("PolicyName", "reads"),
                ("PolicyDocument", document.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the document {document:?} must be stored, got {status}: {put}"
        );

        let (status, simulated) =
            simulate(&router, &arn, &["dynamodb:GetItem"], &[table.as_str()], &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the simulation must answer 200, got {status}: {simulated}"
        );
        let decisions = reported(&simulated);
        assert_eq!(
            decisions,
            vec![("dynamodb:GetItem".to_string(), (*expected).to_string())],
            "case {case:?}: expected {expected} for a grant on {resource:?}, got {decisions:?}"
        );
    }
}
