// SPDX-License-Identifier: CC0-1.0

//! Whether a grant that lives in a REPOSITORY's own permissions policy can authorize
//! rewriting that very policy.
//!
//! RULE: the document an operation REPLACES decides nothing about that operation. This
//! service states it for the repository's policy — "when you call
//! `PutRepositoryPermissionsPolicy`, the resource policy on the repository is ignored when
//! evaluting permissions. This ensures that the owner of a repository cannot lock themselves
//! out of the repository, which would prevent them from being able to update the resource
//! policy" (`smithy_query(query="doc",shape="PutRepositoryPermissionsPolicy")`). So a
//! principal whose ONLY grant of `codeartifact:PutRepositoryPermissionsPolicy` is in that
//! repository's own policy is refused the modelled `AccessDeniedException` (HTTP 403,
//! `smithy_query(query="operation",operation="PutRepositoryPermissionsPolicy")`) and nothing
//! is written — however that document spells the principal, scopes its `Resource` or names
//! the action — while the action allowed by a document the call does NOT replace (the
//! caller's own identity-based policies, or the policy of the DOMAIN holding the repository)
//! serves it.
//!
//! The carve-out is confined to the operation that replaces the document: the SAME
//! repository policy still decides every other repository action it names, so each case below
//! drives a second, ordinary repository call under the identical document and asserts it is
//! served. A document that decided nothing at all would pass the refusal half of this suite
//! and fail that one.
//!
//! Each case drives the production front door, and the session, the role and its policies
//! live in the STS and IAM stores of the SAME shared engine, the stores those services' own
//! handlers write.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, call_as, create_domain, given_role, given_role_policy, given_session, role_arn,
    session_arn, Answer, ACCOUNT, REGION,
};

/// The role every session below is assumed from, and the access key id of its session's
/// credentials: an `ASIA` key, as STS mints for a session.
const ROLE: &str = "ca-policy-writer";
const SESSION_KEY_ID: &str = "ASIAEXAMPLESESSION40";
const SESSION_NAME: &str = "repo-writer";

/// The domain and the repository inside it every case addresses.
const DOMAIN: &str = "self-grant";
const REPOSITORY: &str = "releases";

/// The action every case is about — the one that REWRITES the repository's own policy — and
/// an ordinary repository action, which the same document still decides.
const PUT_ACTION: &str = "codeartifact:PutRepositoryPermissionsPolicy";
const READ_ACTION: &str = "codeartifact:DescribeRepository";

/// The ARN the decision is reached against: the repository the request named, as the IAM
/// Service Authorization Reference lists the resource type (`repository/<domain>/<name>`).
fn repository_arn() -> String {
    format!("arn:aws:codeartifact:{REGION}:{ACCOUNT}:repository/{DOMAIN}/{REPOSITORY}")
}

/// An emulator with this one service mounted on one shared engine: the domain and the
/// repository created by the account's own credential, the role held, one session of it
/// recorded, and no identity policy on it.
async fn given_repository() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_codeartifact_codeartifactcontrolplaneservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    assert_eq!(
        create_domain(&router, DOMAIN, None).await.status,
        200,
        "CreateDomain must succeed before anything is authorized"
    );
    let created = call(
        &router,
        "POST",
        &format!("/v1/repository?domain={DOMAIN}&repository={REPOSITORY}"),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "CreateRepository must succeed, got {created:?}"
    );
    given_role(&engine, ROLE);
    given_session(&engine, SESSION_KEY_ID, ROLE, SESSION_NAME, 3_600);
    given_role_policy(&engine, ROLE, None);
    (router, engine)
}

/// A resource-based statement: `effect` for `principal` on `actions`, over `resource`.
fn resource_policy(effect: &str, principal: &str, actions: Value, resource: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": effect,
            "Principal": { "AWS": principal },
            "Action": actions,
            "Resource": resource
        }]
    })
}

/// An identity-based statement, which states no `Principal`: the documents the IAM store
/// holds for the role the session speaks for.
fn identity_policy(actions: Value) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": "*" }]
    })
}

/// Attach `document` to the REPOSITORY, or detach whatever it carries when `None`, as the
/// account's own credential. `DeleteRepositoryPermissionsPolicy` is bound to the PLURAL path.
async fn given_repository_policy(router: &MultiServiceRouter, case: &str, document: Option<&Value>) {
    let query = format!("domain={DOMAIN}&repository={REPOSITORY}");
    let answer = match document {
        Some(document) => {
            call(
                router,
                "PUT",
                &format!("/v1/repository/permissions/policy?{query}"),
                Some(json!({ "policyDocument": document.to_string() })),
            )
            .await
        }
        None => {
            call(
                router,
                "DELETE",
                &format!("/v1/repository/permissions/policies?{query}"),
                None,
            )
            .await
        }
    };
    assert_eq!(
        answer.status, 200,
        "case {case:?}: seeding the repository policy must succeed, got {answer:?}"
    );
}

/// Attach `document` to the DOMAIN holding the repository, or detach whatever it carries
/// when `None`, as the account's own credential.
async fn given_domain_policy(router: &MultiServiceRouter, case: &str, document: Option<&Value>) {
    let answer = match document {
        Some(document) => {
            call(
                router,
                "PUT",
                "/v1/domain/permissions/policy",
                Some(json!({ "domain": DOMAIN, "policyDocument": document.to_string() })),
            )
            .await
        }
        None => {
            call(
                router,
                "DELETE",
                &format!("/v1/domain/permissions/policy?domain={DOMAIN}"),
                None,
            )
            .await
        }
    };
    assert_eq!(
        answer.status, 200,
        "case {case:?}: seeding the domain policy must succeed, got {answer:?}"
    );
}

/// The document currently attached to the repository, read back as the account's own
/// credential — `None` when nothing is attached.
async fn attached_document(router: &MultiServiceRouter) -> Option<String> {
    let answer = call(
        router,
        "GET",
        &format!("/v1/repository/permissions/policy?domain={DOMAIN}&repository={REPOSITORY}"),
        None,
    )
    .await;
    if answer.status == 404 {
        return None;
    }
    assert_eq!(
        answer.status, 200,
        "reading the attached policy must succeed, got {answer:?}"
    );
    answer.body["policy"]["document"]
        .as_str()
        .map(str::to_string)
}

/// `PutRepositoryPermissionsPolicy` as the session, writing `document`.
async fn put_as_session(router: &MultiServiceRouter, document: &Value) -> Answer {
    call_as(
        router,
        SESSION_KEY_ID,
        "PUT",
        &format!("/v1/repository/permissions/policy?domain={DOMAIN}&repository={REPOSITORY}"),
        Some(json!({ "policyDocument": document.to_string() })),
    )
    .await
}

/// `DescribeRepository` as the session — the ordinary repository call the repository's own
/// policy still decides.
async fn describe_as_session(router: &MultiServiceRouter) -> Answer {
    call_as(
        router,
        SESSION_KEY_ID,
        "GET",
        &format!("/v1/repository?domain={DOMAIN}&repository={REPOSITORY}"),
        None,
    )
    .await
}

/// The sentence a refusal of the policy write states: IAM's own, naming the session the
/// request speaks for, the action and the repository the action acts on.
fn expected_refusal() -> String {
    format!(
        "User: {} is not authorized to perform: {PUT_ACTION} on resource: {} because no \
         identity-based policy allows the {PUT_ACTION} action",
        session_arn(ROLE, SESSION_NAME),
        repository_arn()
    )
}

/// Assert `answer` is the modelled refusal of the policy write, with IAM's whole sentence.
fn assert_refused(case: &str, answer: &Answer) {
    assert_eq!(
        (answer.status, answer.code().as_str()),
        (403, "AccessDeniedException"),
        "case {case:?}: expected the modelled refusal of the policy write, got {answer:?}"
    );
    assert_eq!(
        answer.message(),
        expected_refusal(),
        "case {case:?}: expected IAM's refusal sentence, got {:?}",
        answer.message()
    );
}

/// RULE: a grant of `codeartifact:PutRepositoryPermissionsPolicy` that exists only in the
/// repository's OWN permissions policy never authorizes the call that replaces that policy,
/// whichever way the document spells the principal, scopes its `Resource` or names the
/// action — while the same document still serves the ordinary repository action it names.
#[tokio::test]
async fn a_repository_policy_grant_of_the_policy_write_never_authorizes_it() {
    let (router, _engine) = given_repository().await;
    given_domain_policy(&router, "no domain policy", None).await;
    let written = resource_policy(
        "Allow",
        &role_arn(ROLE),
        json!(["codeartifact:DescribePackage"]),
        "*",
    );
    let role = role_arn(ROLE);
    let session = session_arn(ROLE, SESSION_NAME);
    let repository = repository_arn();

    // The rows differ along the SPELLING of the grant the repository's own policy carries:
    // which principal form names the caller, what the statement's `Resource` is scoped to,
    // and whether the action is named outright or reached through one of the wildcards the
    // IAM policy language admits in an action element. Each row names the policy-write
    // action AND an ordinary repository action, so one document decides both calls.
    let rows: &[(&str, &str, Value, &str)] = &[
        (
            "the role ARN, over every resource",
            role.as_str(),
            json!([PUT_ACTION, READ_ACTION]),
            "*",
        ),
        (
            "the assumed-role session ARN",
            session.as_str(),
            json!([PUT_ACTION, READ_ACTION]),
            "*",
        ),
        (
            "scoped to the repository's own ARN",
            role.as_str(),
            json!([PUT_ACTION, READ_ACTION]),
            repository.as_str(),
        ),
        (
            "every action of the service through a wildcard",
            role.as_str(),
            json!("codeartifact:*"),
            "*",
        ),
        (
            "prefix wildcards over the action names",
            role.as_str(),
            json!(["codeartifact:Put*", "codeartifact:Describe*"]),
            repository.as_str(),
        ),
    ];

    for (case, principal, actions, resource) in rows {
        let granting = resource_policy("Allow", principal, actions.clone(), resource);
        given_repository_policy(&router, case, Some(&granting)).await;
        let before = attached_document(&router).await;
        assert!(
            before.is_some(),
            "case {case:?}: the repository must carry the granting document before the call"
        );

        let answer = put_as_session(&router, &written).await;
        assert_refused(case, &answer);
        assert_eq!(
            attached_document(&router).await,
            before,
            "case {case:?}: a refused policy write must store nothing"
        );

        // The same document, the same principal, the other action it names: the carve-out
        // is the operation that replaces this document, not the document itself.
        let read = describe_as_session(&router).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the same repository policy must still serve {READ_ACTION}, got \
             {read:?}"
        );
    }
}

/// RULE: the identical policy write is served once a document the call does NOT replace
/// allows the action — the caller's own identity-based policies, or the policy of the DOMAIN
/// holding the repository — and what it answers with is what the repository then carries.
#[tokio::test]
async fn a_document_the_policy_write_does_not_replace_authorizes_it() {
    let (router, engine) = given_repository().await;
    // The repository's own policy grants the caller the ordinary read throughout, so no row
    // is decided by the absence of a document, only by which document names the write.
    let own = resource_policy("Allow", &role_arn(ROLE), json!([READ_ACTION]), "*");
    let allows_the_write = identity_policy(json!([PUT_ACTION]));
    let allows_the_read_only = identity_policy(json!([READ_ACTION]));
    let domain_grants_the_write =
        resource_policy("Allow", &role_arn(ROLE), json!([PUT_ACTION]), "*");
    let domain_grants_the_read_only =
        resource_policy("Allow", &role_arn(ROLE), json!([READ_ACTION]), "*");

    // (case, the role's identity policy, the holding domain's policy, served)
    let rows: &[(&str, Option<&Value>, Option<&Value>, bool)] = &[
        ("no document outside the one being replaced", None, None, false),
        (
            "the caller's identity policy allows the write",
            Some(&allows_the_write),
            None,
            true,
        ),
        (
            "the holding domain's policy grants the write",
            None,
            Some(&domain_grants_the_write),
            true,
        ),
        (
            "the caller's identity policy allows another action only",
            Some(&allows_the_read_only),
            None,
            false,
        ),
        (
            "the holding domain's policy grants another action only",
            None,
            Some(&domain_grants_the_read_only),
            false,
        ),
    ];

    for (index, (case, identity, domain, served)) in rows.iter().enumerate() {
        given_role_policy(&engine, ROLE, *identity);
        given_domain_policy(&router, case, *domain).await;
        given_repository_policy(&router, case, Some(&own)).await;
        let before = attached_document(&router).await;

        // A document no other row writes, so a stored one cannot be mistaken for the row
        // before it: each row grants a different repository action
        // (`smithy_query(query="digest")` names the operations these actions belong to).
        let granted = [
            "codeartifact:DescribePackage",
            "codeartifact:ListPackages",
            "codeartifact:DescribePackageVersion",
            "codeartifact:ListPackageVersions",
            "codeartifact:GetRepositoryEndpoint",
        ][index];
        let written = resource_policy("Allow", &role_arn(ROLE), json!([granted]), "*");
        let answer = put_as_session(&router, &written).await;
        if *served {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the policy write to be served, got {answer:?}"
            );
            assert_eq!(
                answer.body["policy"]["resourceArn"].as_str(),
                Some(repository_arn().as_str()),
                "case {case:?}: the answered policy must name the repository, got {answer:?}"
            );
            let stored = answer.body["policy"]["document"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no policy.document in {answer:?}"))
                .to_string();
            assert_ne!(
                Some(stored.clone()),
                before,
                "case {case:?}: the row must write a document the repository did not already \
                 carry"
            );
            assert_eq!(
                attached_document(&router).await,
                Some(stored),
                "case {case:?}: the served write must have stored the document it answered with"
            );
        } else {
            assert_refused(case, &answer);
            assert_eq!(
                attached_document(&router).await,
                before,
                "case {case:?}: a refused policy write must store nothing"
            );
        }
    }
}
