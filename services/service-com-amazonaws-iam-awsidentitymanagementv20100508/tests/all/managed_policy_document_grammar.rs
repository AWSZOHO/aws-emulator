// SPDX-License-Identifier: CC0-1.0

//! The clauses of the IAM JSON policy GRAMMAR a managed policy's document is held to, end
//! to end over the awsQuery wire.
//!
//! The rule under test: **a managed policy's document is read by IAM's policy parser, which
//! accepts only a document whose elements are carried under names the language defines, no
//! statement of which carries an element beside the complement that negates it, whose every
//! `Sid` is written in the characters the language permits there and is unique within the
//! document, and whose every `Condition` block is a map of condition operators over maps of
//! condition keys** — a document breaking any of those clauses could not be read as a
//! policy, so it is refused with the modelled `MalformedPolicyDocumentException` (awsQuery
//! code `MalformedPolicyDocument`, HTTP 400) and the sentence that clause is worded by — the
//! one sentence IAM words an unreadable policy with, except for the two clauses a document
//! that parses can break, a statement identifier outside the permitted characters and one two
//! statements share, whose refusals state those clauses — and NOTHING is
//! stored: the policy name it named is still free afterwards, so the caller's corrected
//! document is created under it.
//!
//! The rows differ along what the rule generalises over: which clause is broken, which
//! element or spelling breaks it, the level the offending name sits at (the document, a
//! statement), the form `Statement` takes (a list, the single object), the position of the
//! offending statement, and the form the offending value takes (a punctuated string, a
//! number, an empty list, a value that is no map).
//!
//! Everything goes over the wire IAM speaks, through the `MultiServiceRouter` harness
//! `tests/all/user_lifecycle.rs` owns, so what is under test is the HTTP behaviour a client
//! on the socket sees.

use smithy_server_runtime::MultiServiceRouter;

use crate::user_lifecycle::{account_id, call, element, error_code, router};

/// The awsQuery error code the model fixes for `MalformedPolicyDocumentException`
/// (`awsQueryError` on the error shape), which is what a client branches on.
const MALFORMED: &str = "MalformedPolicyDocument";

/// The sentence IAM words a document its policy parser could not read with: fixed text,
/// carrying nothing of the document.
const SYNTAX_ERRORS: &str = "Syntax errors in policy.";

/// The sentence IAM words a document two of whose statements carry one `Sid` with: the
/// document reads as a policy, so the refusal states the clause it broke.
const REPEATED_SID: &str = "Statement IDs (SID) in a single policy must be unique.";

/// The sentence IAM words a statement identifier carrying characters the language does not
/// permit in one with — that clause, quoting the expression the permitted characters are
/// published as.
const SID_CHARACTERS: &str = "Statement IDs (SID) must be alpha-numeric. Check that your input satisfies the regular expression [0-9A-Za-z]*";

/// A document whose one statement breaks none of the clauses: the shape every refused row
/// below is a variation of, and the document a refused name is then created under.
const COMPLETE: &str = r#"{"Version":"2012-10-17","Statement":[{"Sid":"Read1","Effect":"Allow","Action":"s3:GetObject","Resource":"arn:aws:s3:::reports/*"}]}"#;

/// Every document that breaks one of the clauses, with the clause it breaks and the sentence
/// IAM refuses it with.
const REFUSED: &[(&str, &str, &str)] = &[
    // An element beside the complement that negates it: the pair the language defines for
    // actions, for resources, and the pair an identity policy may not carry at all.
    (
        "an action beside its complement",
        r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","NotAction":"s3:PutObject","Resource":"*"}]}"#,
        SYNTAX_ERRORS,
    ),
    (
        "an action beside a complement naming nothing",
        r#"{"Statement":[{"Effect":"Allow","Action":"s3:GetObject","NotAction":[],"Resource":"*"}]}"#,
        SYNTAX_ERRORS,
    ),
    (
        "a resource beside its complement",
        r#"{"Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*","NotResource":"arn:aws:s3:::a/*"}]}"#,
        SYNTAX_ERRORS,
    ),
    (
        "the complemented pair in the single statement object",
        r#"{"Statement":{"Effect":"Allow","NotAction":"iam:*","Action":"s3:*","Resource":"*"}}"#,
        SYNTAX_ERRORS,
    ),
    (
        "the complemented pair in the second statement",
        r#"{"Statement":[{"Effect":"Allow","Action":"s3:Get*","Resource":"*"},{"Effect":"Deny","Action":"s3:Put*","NotAction":"s3:Delete*","Resource":"*"}]}"#,
        SYNTAX_ERRORS,
    ),
    // A `Sid` outside the characters the language permits there.
    (
        "a Sid carrying a hyphen",
        r#"{"Statement":[{"Sid":"read-objects","Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
        SID_CHARACTERS,
    ),
    (
        "a Sid carrying a space",
        r#"{"Statement":[{"Sid":"read objects","Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
        SID_CHARACTERS,
    ),
    (
        "a Sid that is a number",
        r#"{"Statement":[{"Sid":7,"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
        SYNTAX_ERRORS,
    ),
    // The same `Sid` on two statements of one document: the one clause whose refusal states
    // the clause rather than reporting the document unreadable.
    (
        "the same Sid twice",
        r#"{"Statement":[{"Sid":"same","Effect":"Allow","Action":"s3:Get*","Resource":"*"},{"Sid":"same","Effect":"Deny","Action":"s3:Put*","Resource":"*"}]}"#,
        REPEATED_SID,
    ),
    (
        "the same Sid in the second and third statements",
        r#"{"Statement":[{"Sid":"a","Effect":"Allow","Action":"s3:Get*","Resource":"*"},{"Sid":"b","Effect":"Allow","Action":"s3:Put*","Resource":"*"},{"Sid":"b","Effect":"Deny","Action":"s3:Delete*","Resource":"*"}]}"#,
        REPEATED_SID,
    ),
    // A name the language does not define, at either level it enumerates.
    (
        "an unknown top-level element",
        r#"{"Version":"2012-10-17","Statements":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
        SYNTAX_ERRORS,
    ),
    (
        "a top-level element differing only in case",
        r#"{"version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
        SYNTAX_ERRORS,
    ),
    (
        "an unknown statement element",
        r#"{"Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*","Principals":"*"}]}"#,
        SYNTAX_ERRORS,
    ),
    (
        "an unknown element in the second statement",
        r#"{"Statement":[{"Effect":"Allow","Action":"s3:Get*","Resource":"*"},{"Effect":"Deny","Action":"s3:Put*","Resource":"*","Expires":"2030-01-01"}]}"#,
        SYNTAX_ERRORS,
    ),
    // A condition block that is no map of condition operators over condition keys.
    (
        "a condition block that is not a map",
        r#"{"Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*","Condition":"aws:SecureTransport"}]}"#,
        SYNTAX_ERRORS,
    ),
    (
        "a condition block written as a list",
        r#"{"Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*","Condition":[{"StringEquals":{"aws:username":"alice"}}]}]}"#,
        SYNTAX_ERRORS,
    ),
    (
        "a condition clause naming no operator",
        r#"{"Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*","Condition":{"StringEqual":{"aws:username":"alice"}}}]}"#,
        SYNTAX_ERRORS,
    ),
    (
        "a condition clause holding no map of keys",
        r#"{"Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*","Condition":{"StringEquals":"aws:username"}}]}"#,
        SYNTAX_ERRORS,
    ),
    (
        "a condition key compared against nothing",
        r#"{"Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*","Condition":{"StringEquals":{"aws:username":[]}}}]}"#,
        SYNTAX_ERRORS,
    ),
];

/// Every document whose elements, statement ids and condition blocks the language reads —
/// the rows that keep the refusals above from being a blanket refusal.
const ACCEPTED: &[(&str, &str)] = &[
    ("a complete statement", COMPLETE),
    (
        "every element the language defines, in one statement",
        r#"{"Version":"2012-10-17","Id":"doc","Statement":[{"Sid":"a1","Effect":"Allow","NotAction":"iam:*","NotResource":"arn:aws:s3:::a/*","Condition":{"Bool":{"aws:SecureTransport":"true"}}}]}"#,
    ),
    (
        "two statements with distinct Sids",
        r#"{"Statement":[{"Sid":"one","Effect":"Allow","Action":"s3:Get*","Resource":"*"},{"Sid":"two","Effect":"Deny","Action":"s3:Put*","Resource":"*"}]}"#,
    ),
    (
        "statements naming no Sid at all",
        r#"{"Statement":[{"Effect":"Allow","Action":"s3:Get*","Resource":"*"},{"Effect":"Deny","Action":"s3:Put*","Resource":"*"}]}"#,
    ),
    (
        "a condition under a qualified operator with the existence suffix",
        r#"{"Statement":[{"Sid":"Q1","Effect":"Allow","Action":"s3:ListBucket","Resource":"*","Condition":{"ForAnyValue:StringEqualsIfExists":{"aws:PrincipalTag/team":["eng","ops"]}}}]}"#,
    ),
    (
        "a condition under the existence operator",
        r#"{"Statement":[{"Effect":"Deny","Action":"s3:ListBucket","Resource":"*","Condition":{"Null":{"aws:TokenIssueTime":"true"}}}]}"#,
    ),
];

/// A managed policy ARN is `arn:aws:iam::<account>:policy<path><name>` — IAM is global, so
/// the region segment is EMPTY.
fn policy_arn(policy_name: &str) -> String {
    format!("arn:aws:iam::{}:policy/{policy_name}", account_id())
}

/// One `CreatePolicy` call.
async fn create_policy(
    router: &MultiServiceRouter,
    policy_name: &str,
    document: &str,
) -> (u16, String) {
    call(
        router,
        "CreatePolicy",
        &[("PolicyName", policy_name), ("PolicyDocument", document)],
    )
    .await
}

/// One `CreatePolicyVersion` call.
async fn create_version(
    router: &MultiServiceRouter,
    arn: &str,
    document: &str,
) -> (u16, String) {
    call(
        router,
        "CreatePolicyVersion",
        &[("PolicyArn", arn), ("PolicyDocument", document)],
    )
    .await
}

/// `CreatePolicy` refuses a document breaking a clause of the policy grammar with the one
/// sentence IAM words an unreadable policy with, stores nothing — and leaves the name free,
/// so the retry with a corrected document is created under it rather than colliding.
#[tokio::test]
async fn create_policy_refuses_a_document_the_policy_parser_cannot_read() {
    let router = router();
    for (index, (case, document, message)) in REFUSED.iter().enumerate() {
        let policy_name = format!("refused-{index:02}");
        let (status, body) = create_policy(&router, &policy_name, document).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for {document:?}, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            MALFORMED,
            "case {case:?}: expected the modelled awsQuery code {MALFORMED}, got {body}"
        );
        assert_eq!(
            element(&body, "Message"),
            *message,
            "case {case:?}: expected the refusal to be worded {message:?}, got {body}"
        );

        // Nothing a later caller can read was created for a refused document.
        let (get_status, got) = call(
            &router,
            "GetPolicy",
            &[("PolicyArn", policy_arn(&policy_name).as_str())],
        )
        .await;
        assert_eq!(
            get_status, 404,
            "case {case:?}: a refused create must persist nothing, got {get_status}: {got}"
        );

        // The refused call consumed no name: the SAME request is refused the same way
        // rather than colliding, and a corrected document is then created under it.
        let (again_status, again) = create_policy(&router, &policy_name, document).await;
        assert_eq!(
            again_status, 400,
            "case {case:?}: the repeated malformed create must be refused the same way, got {again_status}: {again}"
        );
        assert_eq!(
            error_code(&again),
            MALFORMED,
            "case {case:?}: the repeated create must keep the malformed-document code, got {again}"
        );
        let (fixed_status, fixed) = create_policy(&router, &policy_name, COMPLETE).await;
        assert_eq!(
            fixed_status, 200,
            "case {case:?}: the corrected document must be created under the free name, got {fixed_status}: {fixed}"
        );
        assert_eq!(
            element(&fixed, "Arn"),
            policy_arn(&policy_name),
            "case {case:?}: the created policy must carry its own ARN, got {fixed}"
        );
        assert_eq!(
            element(&fixed, "DefaultVersionId"),
            "v1",
            "case {case:?}: a created policy's first version is v1, got {fixed}"
        );
    }
}

/// A document breaking none of the clauses is created and reads back through `GetPolicy`,
/// which is what shows the refusals above are the rule and not a blanket refusal.
#[tokio::test]
async fn create_policy_stores_a_document_the_policy_parser_reads() {
    let router = router();
    for (index, (case, document)) in ACCEPTED.iter().enumerate() {
        let policy_name = format!("accepted-{index:02}");
        let (status, body) = create_policy(&router, &policy_name, document).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 for {document:?}, got {status}: {body}"
        );
        let arn = element(&body, "Arn");
        assert_eq!(
            arn,
            policy_arn(&policy_name),
            "case {case:?}: expected the policy's own ARN, got {arn:?}"
        );
        let (get_status, got) = call(&router, "GetPolicy", &[("PolicyArn", arn.as_str())]).await;
        assert_eq!(
            get_status, 200,
            "case {case:?}: the created policy must read back, got {get_status}: {got}"
        );
        let (version_status, version) = call(
            &router,
            "GetPolicyVersion",
            &[("PolicyArn", arn.as_str()), ("VersionId", "v1")],
        )
        .await;
        assert_eq!(
            version_status, 200,
            "case {case:?}: the stored version must be readable, got {version_status}: {version}"
        );
        let stored = crate::user_lifecycle::document_element(&version, "Document");
        assert_eq!(
            stored, *document,
            "case {case:?}: the stored document must be the one sent, got {stored:?}"
        );
    }
}

/// `CreatePolicyVersion` holds a new version's document to the same clauses: the refused
/// document mints no version, and the policy keeps the one it had.
#[tokio::test]
async fn create_policy_version_is_held_to_the_same_grammar() {
    let router = router();
    let (status, body) = create_policy(&router, "versioned", COMPLETE).await;
    assert_eq!(
        status, 200,
        "the fixture CreatePolicy must succeed, got {status}: {body}"
    );
    let arn = element(&body, "Arn");

    for (case, document, message) in REFUSED {
        let (status, body) = create_version(&router, &arn, document).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for {document:?}, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            MALFORMED,
            "case {case:?}: expected the modelled awsQuery code {MALFORMED}, got {body}"
        );
        assert_eq!(
            element(&body, "Message"),
            *message,
            "case {case:?}: expected the refusal to be worded {message:?}, got {body}"
        );
        let (version_status, got) = call(
            &router,
            "GetPolicyVersion",
            &[("PolicyArn", arn.as_str()), ("VersionId", "v2")],
        )
        .await;
        assert_eq!(
            version_status, 404,
            "case {case:?}: a refused version must not be stored, got {version_status}: {got}"
        );
    }

    let (status, body) = create_version(&router, &arn, ACCEPTED[2].1).await;
    assert_eq!(
        status, 200,
        "a readable document must be accepted as a new version, got {status}: {body}"
    );
    let (version_status, got) = call(
        &router,
        "GetPolicyVersion",
        &[("PolicyArn", arn.as_str()), ("VersionId", "v2")],
    )
    .await;
    assert_eq!(
        version_status, 200,
        "the accepted version must be readable, got {version_status}: {got}"
    );
    let stored = crate::user_lifecycle::document_element(&got, "Document");
    assert_eq!(
        stored, ACCEPTED[2].1,
        "the new version must serve the document it was created from, got {stored:?}"
    );
}
