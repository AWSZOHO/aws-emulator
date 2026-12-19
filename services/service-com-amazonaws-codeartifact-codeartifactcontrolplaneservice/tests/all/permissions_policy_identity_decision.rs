// SPDX-License-Identifier: CC0-1.0

//! What authorizes the two operations that SET a permissions policy.
//!
//! RULE: this service documents `PutDomainPermissionsPolicy` and
//! `PutRepositoryPermissionsPolicy` as ignoring the addressed resource's own resource policy
//! when it evaluates permissions — "so that the owner of a domain cannot lock themselves out
//! of the domain, which would prevent them from being able to update the resource policy"
//! (`smithy_query(query="doc",shape="PutDomainPermissionsPolicy")`, and the repository's own
//! wording for the other). So the document the call would REPLACE decides nothing about it:
//! neither an `Allow` in it grants the call nor a `Deny` in it refuses, and a principal the
//! call is to be authorized for needs the action allowed somewhere else — its own
//! identity-based policies, or a resource policy that is not the one being set (a
//! repository's put is still governed by the policy of the DOMAIN holding it). A principal
//! allowed by none of them is refused the modelled `AccessDeniedException` (HTTP 403,
//! `smithy_query(query="operation",operation="PutDomainPermissionsPolicy")`) and nothing is
//! stored.
//!
//! Every case drives the production front door with this service mounted beside IAM and STS
//! on ONE engine, and the role, its identity policy and the session are created through
//! THOSE services' own operations (`iam:CreateRole`, `iam:PutRolePolicy`,
//! `iam:DeleteRolePolicy`, `sts:AssumeRole`), so what the decision reads is what a client
//! would have written.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, call_as, create_domain, Answer, ACCOUNT, REGION};

/// The domain and the repository inside it every case addresses.
const DOMAIN: &str = "policy-writes";
const REPOSITORY: &str = "releases";

/// The role every session below is assumed from, and the name of its one inline policy.
const ROLE: &str = "CaPolicyWriter";
const INLINE_POLICY: &str = "identity";

/// The `RoleSessionName` the session is assumed under — the last segment of the
/// assumed-role ARN a refusal names.
const SESSION_NAME: &str = "policy-writer";

/// The long-term key the fixtures are created with: the account's own published
/// credential, which no identity policy governs.
const AMBIENT_KEY: &str = "AKIDEXAMPLE";

/// A trust policy letting the account root assume the role.
const TRUST_POLICY: &str = concat!(
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","#,
    r#""Principal":{"AWS":"arn:aws:iam::000000000000:root"},"Action":"sts:AssumeRole"}]}"#
);

/// Which permissions policy a case sets, which is the resource its decision is reached
/// against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Put {
    Domain,
    Repository,
}

impl Put {
    /// The operation name, which is also the `codeartifact:` action a statement names it by.
    fn operation(self) -> &'static str {
        match self {
            Put::Domain => "PutDomainPermissionsPolicy",
            Put::Repository => "PutRepositoryPermissionsPolicy",
        }
    }

    /// The ARN the decision is reached against: the domain's for the domain's policy, the
    /// repository's for the repository's.
    fn resource_arn(self) -> String {
        let prefix = format!("arn:aws:codeartifact:{REGION}:{ACCOUNT}");
        match self {
            Put::Domain => format!("{prefix}:domain/{DOMAIN}"),
            Put::Repository => format!("{prefix}:repository/{DOMAIN}/{REPOSITORY}"),
        }
    }
}

/// CodeArtifact, IAM and STS over ONE engine, as `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_codeartifact_codeartifactcontrolplaneservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(engine),
    );
    router
}

/// Post one awsQuery form body to `signing_name`, presenting the account's own key.
async fn query(router: &MultiServiceRouter, signing_name: &str, body: String) -> (u16, String) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={AMBIENT_KEY}/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("the test request builds");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// The text of the first `<name>…</name>` element of an XML body.
fn xml_element(body: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = body.find(&open)? + open.len();
    let end = body[start..].find(&close)? + start;
    Some(body[start..end].to_string())
}

/// One IAM action, as the account's own credential.
async fn iam(router: &MultiServiceRouter, case: &str, body: String) -> String {
    let (status, answered) = query(router, "iam", format!("Version=2010-05-08&{body}")).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the IAM call {body:?} must succeed, got {status}: {answered}"
    );
    answered
}

/// Hold the role, with no identity policy of its own yet.
async fn given_role(router: &MultiServiceRouter) {
    iam(
        router,
        "given_role",
        format!("Action=CreateRole&RoleName={ROLE}&AssumeRolePolicyDocument={TRUST_POLICY}"),
    )
    .await;
}

/// Embed `document` in the role as its one inline policy, as `iam:PutRolePolicy` does, or
/// take it off again as `iam:DeleteRolePolicy` does.
async fn given_identity_policy(router: &MultiServiceRouter, case: &str, document: Option<&Value>) {
    let body = match document {
        Some(document) => format!(
            "Action=PutRolePolicy&RoleName={ROLE}&PolicyName={INLINE_POLICY}&PolicyDocument={}",
            document
        ),
        None => format!("Action=DeleteRolePolicy&RoleName={ROLE}&PolicyName={INLINE_POLICY}"),
    };
    // Taking off a policy the role does not carry is not part of what a case sets up: the
    // IAM refusal for it is not this suite's business, so only a present policy is deleted.
    if document.is_none() && !role_carries_a_policy(router).await {
        return;
    }
    iam(router, case, body).await;
}

/// Whether the role currently embeds the inline policy, read through IAM's own listing.
async fn role_carries_a_policy(router: &MultiServiceRouter) -> bool {
    let (status, listed) = query(
        router,
        "iam",
        format!("Version=2010-05-08&Action=ListRolePolicies&RoleName={ROLE}"),
    )
    .await;
    assert_eq!(status, 200, "ListRolePolicies must succeed, got {listed}");
    listed.contains(&format!("<member>{INLINE_POLICY}</member>"))
}

/// Assume the role and answer the access key id of the session STS minted.
async fn given_session(router: &MultiServiceRouter) -> String {
    let role_arn = format!("arn:aws:iam::{ACCOUNT}:role/{ROLE}");
    let (status, body) = query(
        router,
        "sts",
        format!(
            "Action=AssumeRole&Version=2011-06-15&RoleArn={role_arn}\
             &RoleSessionName={SESSION_NAME}"
        ),
    )
    .await;
    assert_eq!(status, 200, "AssumeRole must succeed, got {status}: {body}");
    xml_element(&body, "AccessKeyId").unwrap_or_else(|| panic!("no <AccessKeyId> in {body}"))
}

/// The ARN `sts:AssumeRole` reports for the session, which a refusal names as the principal.
fn session_arn() -> String {
    format!("arn:aws:sts::{ACCOUNT}:assumed-role/{ROLE}/{SESSION_NAME}")
}

/// A statement of `effect` on `actions`, with no `Principal` — an identity-based document.
fn identity_policy(effect: &str, actions: Value) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": effect, "Action": actions, "Resource": "*" }]
    })
}

/// A statement of `effect` naming the ROLE as its principal — a resource-based document.
fn resource_policy(effect: &str, actions: Value) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": effect,
            "Principal": { "AWS": format!("arn:aws:iam::{ACCOUNT}:role/{ROLE}") },
            "Action": actions,
            "Resource": "*"
        }]
    })
}

/// Set (or, for `None`, delete) the domain's permissions policy as the account's own
/// credential.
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

/// Set (or, for `None`, delete) the repository's permissions policy as the account's own
/// credential. `DeleteRepositoryPermissionsPolicy` is bound to the PLURAL path.
async fn given_repository_policy(
    router: &MultiServiceRouter,
    case: &str,
    document: Option<&Value>,
) {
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

/// Set one permissions policy as the session `access_key_id` speaks for.
async fn put_as(
    router: &MultiServiceRouter,
    access_key_id: &str,
    put: Put,
    document: &Value,
) -> Answer {
    match put {
        Put::Domain => {
            call_as(
                router,
                access_key_id,
                "PUT",
                "/v1/domain/permissions/policy",
                Some(json!({ "domain": DOMAIN, "policyDocument": document.to_string() })),
            )
            .await
        }
        Put::Repository => {
            call_as(
                router,
                access_key_id,
                "PUT",
                &format!(
                    "/v1/repository/permissions/policy?domain={DOMAIN}&repository={REPOSITORY}"
                ),
                Some(json!({ "policyDocument": document.to_string() })),
            )
            .await
        }
    }
}

/// The document currently attached to what `put` addresses, read back as the account's own
/// credential — `None` when nothing is attached.
async fn attached_document(router: &MultiServiceRouter, put: Put) -> Option<String> {
    let uri = match put {
        Put::Domain => format!("/v1/domain/permissions/policy?domain={DOMAIN}"),
        Put::Repository => {
            format!("/v1/repository/permissions/policy?domain={DOMAIN}&repository={REPOSITORY}")
        }
    };
    let answer = call(router, "GET", &uri, None).await;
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

/// The emulator every case runs against: the domain, the repository, the role and one
/// session of it, with no policy anywhere yet. Answers the session's access key id.
async fn given_emulator() -> (MultiServiceRouter, String) {
    let router = build_router();
    let created = create_domain(&router, DOMAIN, None).await;
    assert_eq!(created.status, 200, "CreateDomain, got {created:?}");
    let created = call(
        &router,
        "POST",
        &format!("/v1/repository?domain={DOMAIN}&repository={REPOSITORY}"),
        Some(json!({})),
    )
    .await;
    assert_eq!(created.status, 200, "CreateRepository, got {created:?}");
    given_role(&router).await;
    let session_key = given_session(&router).await;
    (router, session_key)
}

/// One row: what each document in play says, and whether the put is served.
struct Row {
    case: &'static str,
    /// The role's own inline policy.
    identity: Option<Value>,
    /// The domain's permissions policy.
    domain: Option<Value>,
    /// The repository's permissions policy — seeded only for the repository's put.
    repository: Option<Value>,
    served: bool,
    /// For a refused row, whether the refusal is explained by an explicit `Deny` in a
    /// resource policy that is in force (one the call does not replace) rather than by
    /// nothing allowing the action.
    denied_by_resource_policy: bool,
}

/// The rows for one `put`: what the rule generalises over is WHICH document carries the
/// statement (the caller's identity policy, the policy the call would replace, the policy of
/// the domain holding the repository) and what it says (the action, another action, a deny).
fn rows(put: Put) -> Vec<Row> {
    let action = format!("codeartifact:{}", put.operation());
    let allows_the_action = identity_policy("Allow", json!([action.clone()]));
    let allows_another_action = identity_policy("Allow", json!(["codeartifact:DescribeDomain"]));
    let grants_the_action = resource_policy("Allow", json!([action.clone()]));
    let grants_another_action = resource_policy(
        "Allow",
        json!(["codeartifact:DescribeDomain", "codeartifact:ListRepositoriesInDomain"]),
    );
    let denies_everything = resource_policy("Deny", json!("codeartifact:*"));

    // The policy the put would REPLACE: the domain's own for the domain's put, the
    // repository's own for the repository's.
    let own = |document: Option<&Value>| -> (Option<Value>, Option<Value>) {
        match put {
            Put::Domain => (document.cloned(), None),
            Put::Repository => (None, document.cloned()),
        }
    };

    let mut rows = vec![
        Row {
            case: "no policy anywhere",
            identity: None,
            domain: None,
            repository: None,
            served: false,
            denied_by_resource_policy: false,
        },
        Row {
            case: "the policy being replaced grants the action, and nothing else does",
            identity: None,
            domain: own(Some(&grants_the_action)).0,
            repository: own(Some(&grants_the_action)).1,
            served: false,
            denied_by_resource_policy: false,
        },
        Row {
            case: "the policy being replaced grants another action only",
            identity: None,
            domain: own(Some(&grants_another_action)).0,
            repository: own(Some(&grants_another_action)).1,
            served: false,
            denied_by_resource_policy: false,
        },
        Row {
            case: "the identity policy allows the action",
            identity: Some(allows_the_action.clone()),
            domain: None,
            repository: None,
            served: true,
            denied_by_resource_policy: false,
        },
        Row {
            case: "the identity policy allows another action only",
            identity: Some(allows_another_action),
            domain: None,
            repository: None,
            served: false,
            denied_by_resource_policy: false,
        },
        Row {
            case: "the identity policy allows the action while the policy being replaced \
                   denies everything",
            identity: Some(allows_the_action.clone()),
            domain: own(Some(&denies_everything)).0,
            repository: own(Some(&denies_everything)).1,
            served: true,
            denied_by_resource_policy: false,
        },
    ];
    if put == Put::Repository {
        // The policy of the DOMAIN holding the repository is not the document this call
        // replaces, so it decides the call as it decides every other one inside the domain.
        rows.push(Row {
            case: "the domain's policy grants the action",
            identity: None,
            domain: Some(grants_the_action),
            repository: None,
            served: true,
            denied_by_resource_policy: false,
        });
        rows.push(Row {
            case: "the identity policy allows the action while the domain's policy denies \
                   everything",
            identity: Some(allows_the_action),
            domain: Some(denies_everything),
            repository: None,
            served: false,
            denied_by_resource_policy: true,
        });
    }
    rows
}

/// Drive every row of `put` and assert the decision, the refusal sentence, and that a
/// refused call stored nothing.
async fn assert_rows(put: Put) {
    let (router, session_key) = given_emulator().await;
    let written = resource_policy("Allow", json!(["codeartifact:DescribePackage"]));
    for row in rows(put) {
        let case = row.case;
        given_identity_policy(&router, case, row.identity.as_ref()).await;
        given_domain_policy(&router, case, row.domain.as_ref()).await;
        if put == Put::Repository || row.repository.is_some() {
            given_repository_policy(&router, case, row.repository.as_ref()).await;
        }
        let before = attached_document(&router, put).await;

        let answer = put_as(&router, &session_key, put, &written).await;
        if row.served {
            assert_eq!(
                answer.status, 200,
                "case {case:?} on {}: expected the call to be served, got {answer:?}",
                put.operation()
            );
            // The document the answer reports is the one that was STORED (a one-element
            // `Action` array comes back as the scalar `crate::state::stored_policy_document`
            // collapses it to), so the read-back is compared against that rather than
            // against the bytes the request carried.
            let stored = answer.body["policy"]["document"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no policy.document in {answer:?}"))
                .to_string();
            assert_ne!(
                Some(stored.clone()),
                before,
                "case {case:?} on {}: the row must write a document the resource did not \
                 already carry",
                put.operation()
            );
            assert_eq!(
                attached_document(&router, put).await,
                Some(stored),
                "case {case:?} on {}: the served put must have stored the document it \
                 answered with",
                put.operation()
            );
        } else {
            assert_eq!(
                (answer.status, answer.code().as_str()),
                (403, "AccessDeniedException"),
                "case {case:?} on {}: expected the modelled refusal, got {answer:?}",
                put.operation()
            );
            let action = format!("codeartifact:{}", put.operation());
            let because = if row.denied_by_resource_policy {
                " with an explicit deny in a resource-based policy".to_string()
            } else {
                format!(" because no identity-based policy allows the {action} action")
            };
            let expected = format!(
                "User: {} is not authorized to perform: {action} on resource: {}{because}",
                session_arn(),
                put.resource_arn()
            );
            assert_eq!(
                answer.message(),
                expected,
                "case {case:?} on {}: expected IAM's refusal sentence, got {:?}",
                put.operation(),
                answer.message()
            );
            assert_eq!(
                attached_document(&router, put).await,
                before,
                "case {case:?} on {}: a refused put must store nothing",
                put.operation()
            );
        }
    }
}

/// RULE: the domain's own permissions policy is ignored when `PutDomainPermissionsPolicy` is
/// authorized, so only a grant from elsewhere — the caller's identity-based policies —
/// serves the call, and a deny in the document being replaced refuses nothing.
#[tokio::test]
async fn the_domain_policy_being_replaced_does_not_decide_its_own_put() {
    assert_rows(Put::Domain).await;
}

/// RULE: the repository's own permissions policy is ignored when
/// `PutRepositoryPermissionsPolicy` is authorized, while the policy of the DOMAIN holding it
/// still decides the call.
#[tokio::test]
async fn the_repository_policy_being_replaced_does_not_decide_its_own_put() {
    assert_rows(Put::Repository).await;
}
