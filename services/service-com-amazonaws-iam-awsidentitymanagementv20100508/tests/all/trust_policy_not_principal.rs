// SPDX-License-Identifier: CC0-1.0

//! The principal-EXCLUDING element a role's trust policy may not carry, end to end over the
//! awsQuery wire.
//!
//! RULE under test: a role's trust policy says who may TAKE ON the role, so it may not state
//! who may NOT — a statement carrying the policy language's complement of `Principal` describes
//! a trust IAM does not hold. Both writers of the member (`CreateRole` and
//! `UpdateAssumeRolePolicy`) refuse such a document with the modelled
//! `MalformedPolicyDocumentException` (HTTP 400, awsQuery code `MalformedPolicyDocument`), and
//! IAM words the refusal by the statement's `Effect`: the policy language's own rule about an
//! allow written that way for an `Allow` statement, and the document class's rule — an
//! AssumeRole policy does not carry the element at all — for every other statement. Both
//! sentences are entirely fixed text. A refused `CreateRole` mints no role and a refused
//! `UpdateAssumeRolePolicy` leaves the document the role already held; the SAME document
//! written with `Principal` instead is stored, which is what keeps the refusal about the
//! element rather than about the principals it names.
//!
//! No single recorded request is the specification, so each suite is a TABLE whose rows differ
//! along what the rule generalises over: the `Effect` the statement declares (the allow, the
//! deny, and a statement declaring none), the principal TYPE the element is keyed by (a
//! service, an account, the wildcard), the form `Statement` takes (a list and the single
//! object the grammar admits), WHICH statement of a list carries the element, and the
//! operation that writes the member.
//!
//! The awsQuery harness (router, call, document_element, element, error_code) is the one
//! `tests/all/user_lifecycle.rs` owns and every suite in this crate shares.

use smithy_server_runtime::MultiServiceRouter;

use crate::user_lifecycle::{account_id, call, document_element, element, error_code, router};

/// The two sentences, written out here rather than read off the implementation's constants,
/// because what this suite pins is the text on the WIRE.
const ALLOW_WITH_NOT_PRINCIPAL: &str = "Allow with NotPrincipal is not allowed.";
const ASSUME_ROLE_POLICY_NOT_PRINCIPAL: &str =
    "AssumeRole policy must not contain NotPrincipal field.";

/// The trust policy a role of this suite is created with, and the one a refused update must
/// leave in place.
const HELD_TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// One row: a document carrying the complement element, and the sentence IAM refuses it with.
struct Refused {
    case: &'static str,
    document: String,
    refused_with: &'static str,
}

/// The documents the rule refuses, spanning the forms it generalises over.
fn refused_documents() -> Vec<Refused> {
    let root = format!("arn:aws:iam::{}:root", account_id());
    vec![
        Refused {
            case: "an Allow statement excluding a service principal",
            document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","NotPrincipal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#
                .to_string(),
            refused_with: ALLOW_WITH_NOT_PRINCIPAL,
        },
        Refused {
            case: "an Allow statement excluding this account's root user",
            document: format!(
                r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","NotPrincipal":{{"AWS":"{root}"}},"Action":"sts:AssumeRole"}}]}}"#
            ),
            refused_with: ALLOW_WITH_NOT_PRINCIPAL,
        },
        Refused {
            case: "an Allow statement excluding every principal by the wildcard",
            document: r#"{"Statement":[{"Effect":"Allow","NotPrincipal":"*","Action":"sts:AssumeRole"}]}"#
                .to_string(),
            refused_with: ALLOW_WITH_NOT_PRINCIPAL,
        },
        Refused {
            case: "an Allow statement written as the single statement object the grammar admits",
            document: r#"{"Statement":{"Effect":"Allow","NotPrincipal":{"Service":"lambda.amazonaws.com"},"Action":"sts:AssumeRole"}}"#
                .to_string(),
            refused_with: ALLOW_WITH_NOT_PRINCIPAL,
        },
        Refused {
            case: "an Allow statement second in a list, after one IAM accepts",
            document: r#"{"Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"},{"Effect":"Allow","NotPrincipal":{"Service":"lambda.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#
                .to_string(),
            refused_with: ALLOW_WITH_NOT_PRINCIPAL,
        },
        Refused {
            case: "a Deny statement excluding a service principal",
            document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Deny","NotPrincipal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#
                .to_string(),
            refused_with: ASSUME_ROLE_POLICY_NOT_PRINCIPAL,
        },
        Refused {
            case: "a Deny statement excluding this account's root user",
            document: format!(
                r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Deny","NotPrincipal":{{"AWS":"{root}"}},"Action":"sts:AssumeRole"}}]}}"#
            ),
            refused_with: ASSUME_ROLE_POLICY_NOT_PRINCIPAL,
        },
        Refused {
            case: "a Deny statement written as the single statement object the grammar admits",
            document: r#"{"Statement":{"Effect":"Deny","NotPrincipal":{"Service":"lambda.amazonaws.com"},"Action":"sts:AssumeRole"}}"#
                .to_string(),
            refused_with: ASSUME_ROLE_POLICY_NOT_PRINCIPAL,
        },
        Refused {
            case: "a Deny statement second in a list, after one IAM accepts",
            document: r#"{"Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"},{"Effect":"Deny","NotPrincipal":{"Service":"lambda.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#
                .to_string(),
            refused_with: ASSUME_ROLE_POLICY_NOT_PRINCIPAL,
        },
        Refused {
            case: "a statement declaring no Effect at all, which is not the allow",
            document: r#"{"Statement":[{"NotPrincipal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#
                .to_string(),
            refused_with: ASSUME_ROLE_POLICY_NOT_PRINCIPAL,
        },
    ]
}

/// The same documents written with `Principal` in place of the complement: what IAM stores,
/// which is what says the refusal is about the ELEMENT and not about the principals.
fn accepted_documents() -> Vec<(&'static str, String)> {
    vec![
        (
            "an Allow statement naming a service principal",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#
                .to_string(),
        ),
        (
            "a Deny statement naming a service principal",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Deny","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#
                .to_string(),
        ),
        (
            "an Allow statement naming every principal by the wildcard",
            r#"{"Statement":[{"Effect":"Allow","Principal":"*","Action":"sts:AssumeRole"}]}"#
                .to_string(),
        ),
        (
            "the single statement object the grammar admits",
            r#"{"Statement":{"Effect":"Allow","Principal":{"Service":"lambda.amazonaws.com"},"Action":"sts:AssumeRole"}}"#
                .to_string(),
        ),
    ]
}

/// One `CreateRole` call carrying `document`.
async fn create_role(
    router: &MultiServiceRouter,
    role_name: &str,
    document: &str,
) -> (u16, String) {
    call(
        router,
        "CreateRole",
        &[
            ("RoleName", role_name),
            ("AssumeRolePolicyDocument", document),
        ],
    )
    .await
}

/// One `UpdateAssumeRolePolicy` call carrying `document`.
async fn update_trust_policy(
    router: &MultiServiceRouter,
    role_name: &str,
    document: &str,
) -> (u16, String) {
    call(
        router,
        "UpdateAssumeRolePolicy",
        &[("RoleName", role_name), ("PolicyDocument", document)],
    )
    .await
}

/// The trust policy `GetRole` reports, percent-decoded back to plain JSON as IAM's contract
/// tells a caller to read a policy document.
async fn reported_trust_policy(router: &MultiServiceRouter, role_name: &str) -> String {
    let (status, body) = call(router, "GetRole", &[("RoleName", role_name)]).await;
    assert_eq!(
        status, 200,
        "case {role_name:?}: GetRole must succeed, got {status}: {body}"
    );
    document_element(&body, "AssumeRolePolicyDocument")
}

/// Assert `body` is the modelled malformed-document refusal carrying `expected`.
fn assert_malformed(case: &str, status: u16, body: &str, expected: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400, got {status}: {body}"
    );
    let code = error_code(body);
    assert_eq!(
        code, "MalformedPolicyDocument",
        "case {case:?}: expected the modelled awsQuery code, got {code:?}: {body}"
    );
    let message = element(body, "Message");
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
}

/// RULE: `CreateRole` refuses a trust policy whose statement excludes principals — the
/// per-effect sentence above — and mints no role.
#[tokio::test]
async fn creating_a_role_whose_trust_policy_excludes_principals_is_refused() {
    let router = router();
    for (index, row) in refused_documents().into_iter().enumerate() {
        let role_name = format!("excluding-{index:02}");
        let (status, body) = create_role(&router, &role_name, &row.document).await;
        assert_malformed(row.case, status, &body, row.refused_with);

        let (status, got) = call(&router, "GetRole", &[("RoleName", &role_name)]).await;
        assert_eq!(
            status, 404,
            "case {:?}: a refused create must persist nothing, got {status}: {got}",
            row.case
        );
    }
}

/// RULE: `UpdateAssumeRolePolicy` writes the same member, so it refuses the same documents —
/// and a refused update leaves the role with the document it already held.
#[tokio::test]
async fn replacing_a_trust_policy_with_one_that_excludes_principals_is_refused() {
    let router = router();
    let role_name = "ExclusionTarget";
    let (status, body) = create_role(&router, role_name, HELD_TRUST_POLICY).await;
    assert_eq!(status, 200, "the role must be created, got {status}: {body}");

    for row in refused_documents() {
        let (status, body) = update_trust_policy(&router, role_name, &row.document).await;
        assert_malformed(row.case, status, &body, row.refused_with);
        let reported = reported_trust_policy(&router, role_name).await;
        assert_eq!(
            reported, HELD_TRUST_POLICY,
            "case {:?}: a refused update must leave the held policy alone, got {reported:?}",
            row.case
        );
    }
}

/// RULE: the refusal is about the EXCLUDING element — the same documents written with
/// `Principal` are stored by both writers of the member and read back.
#[tokio::test]
async fn naming_the_principals_instead_of_excluding_them_is_stored_by_both_writers() {
    let router = router();
    let updated = "NamingTarget";
    let (status, body) = create_role(&router, updated, HELD_TRUST_POLICY).await;
    assert_eq!(status, 200, "the role must be created, got {status}: {body}");

    for (index, (case, document)) in accepted_documents().into_iter().enumerate() {
        let role_name = format!("naming-{index:02}");
        let (status, body) = create_role(&router, &role_name, &document).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the create must be served, got {status}: {body}"
        );
        let reported = reported_trust_policy(&router, &role_name).await;
        assert_eq!(
            reported, document,
            "case {case:?}: expected the stored document to read back, got {reported:?}"
        );

        let (status, body) = update_trust_policy(&router, updated, &document).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the update must be served, got {status}: {body}"
        );
        let reported = reported_trust_policy(&router, updated).await;
        assert_eq!(
            reported, document,
            "case {case:?}: expected the replaced document to read back, got {reported:?}"
        );
    }
}
