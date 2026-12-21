// SPDX-License-Identifier: CC0-1.0

//! WHO may reach a Verified Permissions policy store, and what addressing it through a
//! POLICY STORE ALIAS does to that question.
//!
//! RULE: AWS decides a request at the IAM layer, ahead of the service, so a call is served
//! only where the identity-based policies in force on the principal its SigV4 credential
//! names ALLOW `verifiedpermissions:<OperationName>` on an ARN the action is performed ON —
//! the POLICY STORE for every action over a store and its contents, the ALIAS itself for an
//! operation whose subject is one alias — and, for a call addressed THROUGH an alias, only
//! where no readable document explicitly DENIES the caller the read of that alias
//! (`verifiedpermissions:GetPolicyStoreAlias` on the alias's own ARN), which is the access
//! the service performs when it resolves which store the alias points at. So an alias ARN is
//! no substitute for a grant on the store it points at, and a `Deny` naming an alias blocks
//! exactly the calls addressed through that alias and not the same call addressed to the
//! store directly. Every other call is refused `AccessDeniedException` at HTTP 403 with
//! IAM's own sentence — the principal, the action it refused, the resource and which of
//! IAM's rules withheld the grant — and performs nothing.
//!
//! Three crates have to agree for that to hold — IAM holds the role and the documents in
//! force on it, STS mints the session credential and names the principal a refusal blames,
//! and Verified Permissions takes the decision before its handler reads or writes anything —
//! so the suite lives here rather than in one of them.
//!
//! What the rows span: the document in force on the caller (nothing of this service, a
//! grant naming only the alias ARN, a grant naming the policy store, a grant over every
//! resource with an explicit deny on the alias ARN, and one denying only the alias's own
//! read), how that document is put in force (an inline policy, an attached customer-managed
//! one), how the call ADDRESSES the store (by its id, through its alias, by the alias alone,
//! and not at all), and the operation (an alias creation, an authorization decision, an
//! alias read, a store read and an account-wide listing).

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::iam_role_id_agrees_with_sts::{iam, sts, LONG_TERM_KEY};
use crate::query_wire::{block_of, element};

/// The Region every Verified Permissions call of this suite is signed for: an alias name is
/// unique within an account and REGION, so the alias ARN carries one.
const REGION: &str = "us-west-2";

/// The account this emulator serves, which every ARN and every session ARN carries.
const ACCOUNT: &str = ::engine::EMULATOR_ACCOUNT_ID;

/// This service's SigV4 signing name, which routes a request to it, and its IAM action
/// namespace (`smithy_query(query="service_info")` -> `sigv4Name` / `arnNamespace`).
const VERIFIED_PERMISSIONS: &str = "verifiedpermissions";

/// The `X-Amz-Target` prefix this `awsJson1_0` service's operations are named under (the
/// wire-protocol section of the service crate's `OPERATIONS.md`).
const TARGET_PREFIX: &str = "VerifiedPermissions";

/// The status and wire code AWS refuses a request IAM does not permit with.
const ACCESS_DENIED_STATUS: u16 = 403;
const ACCESS_DENIED: &str = "AccessDeniedException";

/// The session name every role of this suite is assumed under.
const SESSION: &str = "alias-gate-probe";

/// The alias the store under test is reached through, carrying the documented
/// `policy-store-alias/` prefix.
const ALIAS: &str = "policy-store-alias/gate-probe-store";

/// The operation whose action AWS authorizes the READ of an alias as — the access the
/// service performs when it resolves which store an alias points at.
const ALIAS_READ: &str = "GetPolicyStoreAlias";

/// The alias name the refused creation asks for, which no served call creates: after the
/// rows have run, no alias of that name may exist.
const REFUSED_ALIAS: &str = "policy-store-alias/gate-probe-refused";

/// The two alias names the served creations ask for.
const SECOND_ALIAS: &str = "policy-store-alias/gate-probe-second";
const THIRD_ALIAS: &str = "policy-store-alias/gate-probe-third";

/// The Cedar statement the store holds, so an authorization call that reaches the operation
/// answers `ALLOW` from a policy that really exists.
const PERMIT: &str =
    "permit(principal == User::\"alice\", action == Action::\"view\", resource == Photo::\"vacation\");";

/// The emulator as it is ASSEMBLED, on one engine, so the services under test are the ones
/// the router mounts.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    // The signature itself is not what this suite is about: the credential scope routes the
    // request and the access key id names the caller.
    router.set_request_authentication(false);
    router
}

/// A SigV4 `Authorization` header presenting `access_key_id`, scoped to this service in
/// [`REGION`] — the scope the service reads the Region an alias lives in from.
fn authorization(access_key_id: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/\
         {VERIFIED_PERMISSIONS}/aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
    )
}

/// What one Verified Permissions call answered: the status, the wire error code and the body.
#[derive(Debug)]
struct Answer {
    status: u16,
    code: String,
    body: Value,
}

impl Answer {
    /// The `message` the answer carries, or the empty string.
    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }
}

/// One Verified Permissions call over its `awsJson1_0` wire, signed as `access_key_id`.
async fn vp(
    router: &MultiServiceRouter,
    access_key_id: &str,
    operation: &str,
    body: &Value,
) -> Answer {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header(
            "host",
            format!("{VERIFIED_PERMISSIONS}.{REGION}.amazonaws.com"),
        )
        .header("content-type", "application/x-amz-json-1.0")
        .header("authorization", authorization(access_key_id))
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let header_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(ToString::to_string);
    let raw = response.into_body();
    let body: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    let code = header_code
        .or_else(|| {
            body.get("__type")
                .and_then(Value::as_str)
                .map(ToString::to_string)
        })
        .unwrap_or_default();
    // An awsJson code can arrive namespaced (`com.amazonaws…#Shape`); a client reads the
    // shape name out of it.
    let code = code.split('#').next_back().unwrap_or_default().to_string();
    Answer { status, code, body }
}

/// The same call made with the emulator's own published credential, which carries no
/// identity-based restriction: how this suite SEEDS and READS state.
async fn as_the_account(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let answer = vp(router, LONG_TERM_KEY, operation, body).await;
    assert_eq!(
        answer.status, 200,
        "setup: {operation} must succeed, got {} {:?} with {}",
        answer.status, answer.code, answer.body
    );
    answer.body
}

/// The ARN of the policy store `id`: AWS publishes policy-store ARNs without a Region.
fn store_arn(id: &str) -> String {
    format!("arn:aws:{VERIFIED_PERMISSIONS}::{ACCOUNT}:policy-store/{id}")
}

/// The ARN of the policy store alias `name`, which names the Region it lives in.
fn alias_arn(name: &str) -> String {
    format!("arn:aws:{VERIFIED_PERMISSIONS}:{REGION}:{ACCOUNT}:{name}")
}

/// The trust policy a role this suite assumes carries.
fn trust_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{ACCOUNT}:root")},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// A policy document carrying `statements`.
fn document(statements: Vec<Value>) -> String {
    json!({"Version": "2012-10-17", "Statement": statements}).to_string()
}

/// One statement over every action of this service, scoped to `resource`.
fn statement(effect: &str, resource: &str) -> Value {
    json!({
        "Effect": effect,
        "Action": format!("{VERIFIED_PERMISSIONS}:*"),
        "Resource": resource,
    })
}

/// How the document the decision is made from is PUT in force on the role: IAM holds an
/// identity's own permissions as the inline policies embedded in it plus the default version
/// of each managed policy attached to it, and the decision is the same either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Attachment {
    /// Embedded in the role, as `iam:PutRolePolicy` does.
    Inline,
    /// A customer-managed policy attached to it, as `iam:CreatePolicy` plus
    /// `iam:AttachRolePolicy` do.
    Managed,
}

/// One role of this suite, and the session that speaks for it.
struct Caller {
    access_key_id: String,
    principal: String,
}

/// Create a role carrying `statements` as its `attachment` document, assume it, and answer
/// the session's access key id with the principal STS reports for it.
async fn caller(
    router: &MultiServiceRouter,
    name: &str,
    attachment: Attachment,
    statements: Vec<Value>,
) -> Caller {
    let (status, created) = iam(
        router,
        "CreateRole",
        &[
            ("RoleName", name.to_string()),
            ("AssumeRolePolicyDocument", trust_policy()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateRole({name:?}) must succeed, got {status} with {created}"
    );
    let role_arn = element(&created, "Arn");
    match (attachment, statements.is_empty()) {
        (_, true) => {}
        (Attachment::Inline, false) => {
            let (status, embedded) = iam(
                router,
                "PutRolePolicy",
                &[
                    ("RoleName", name.to_string()),
                    ("PolicyName", "gate-grants".to_string()),
                    ("PolicyDocument", document(statements)),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "setup: PutRolePolicy({name:?}) must succeed, got {status} with {embedded}"
            );
        }
        (Attachment::Managed, false) => {
            let (status, policy) = iam(
                router,
                "CreatePolicy",
                &[
                    ("PolicyName", format!("{name}-grants")),
                    ("PolicyDocument", document(statements)),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "setup: CreatePolicy({name:?}) must succeed, got {status} with {policy}"
            );
            let policy_arn = element(&policy, "Arn");
            let (status, attached) = iam(
                router,
                "AttachRolePolicy",
                &[
                    ("RoleName", name.to_string()),
                    ("PolicyArn", policy_arn.clone()),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "setup: AttachRolePolicy({name:?}, {policy_arn:?}) must succeed, got {status} \
                 with {attached}"
            );
        }
    }
    let (status, body) = sts(
        router,
        LONG_TERM_KEY,
        "AssumeRole",
        &[
            ("RoleArn", role_arn.clone()),
            ("RoleSessionName", SESSION.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: AssumeRole({role_arn:?}) must succeed, got {status} with {body}"
    );
    let credentials = block_of(&body, "Credentials")
        .unwrap_or_else(|| panic!("setup: AssumeRole({role_arn:?}) must vend credentials"));
    let assumed = block_of(&body, "AssumedRoleUser").unwrap_or_else(|| {
        panic!("setup: AssumeRole({role_arn:?}) must report the session's own identity")
    });
    Caller {
        access_key_id: element(credentials, "AccessKeyId"),
        principal: element(assumed, "Arn"),
    }
}

/// Which of IAM's rules withheld a grant, as the clause that closes the refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reason {
    /// IAM's default deny: no readable document allows the action on that resource.
    NoPolicyAllows,
    /// A `Deny` statement of the principal's own documents covers it.
    PolicyDeny,
}

impl Reason {
    fn clause(self, action: &str) -> String {
        match self {
            Self::NoPolicyAllows => {
                format!("because no identity-based policy allows the {action} action")
            }
            Self::PolicyDeny => "with an explicit deny in an identity-based policy".to_string(),
        }
    }
}

/// What a row expects of the call it makes.
#[derive(Debug)]
enum Expected {
    /// The call reaches the operation, which answers HTTP 200.
    Served,
    /// IAM refuses it, naming the ACTION it refused — which for a request addressed through
    /// an alias is the READ of that alias, the access the service performs to resolve it,
    /// rather than the operation the caller asked for — the resource (`None` for a call
    /// that addresses none), and the rule that withheld the grant.
    Refused {
        action: &'static str,
        resource: Option<String>,
        reason: Reason,
    },
}

/// The sentence a refusal carries, written here from the request rather than taken from the
/// service's own helper so the wording has something to be wrong about.
fn refusal_message(principal: &str, action: &str, resource: Option<&str>, reason: Reason) -> String {
    let clause = resource.map_or_else(String::new, |resource| format!(" on resource: {resource}"));
    format!(
        "User: {principal} is not authorized to perform: {action}{clause} {}",
        reason.clause(action)
    )
}

/// One row: who calls, which operation with which body, and what IAM makes of it.
struct Row {
    case: &'static str,
    caller: usize,
    operation: &'static str,
    body: Value,
    expected: Expected,
}

/// RULE: a grant has to name a resource the action is performed ON — the POLICY STORE for
/// every action over a store — and addressing a request through an alias performs the READ
/// of that alias the service resolves it with, so a deny of that read blocks exactly the
/// calls addressed through it.
#[tokio::test]
async fn an_alias_arn_is_no_substitute_for_a_grant_on_its_policy_store() {
    let router = build_router();

    // The store, its policy and its alias, all seeded with the account's own credential.
    let store = as_the_account(
        &router,
        "CreatePolicyStore",
        &json!({ "validationSettings": { "mode": "OFF" } }),
    )
    .await;
    let store_id = store["policyStoreId"]
        .as_str()
        .expect("a minted policyStoreId")
        .to_string();
    assert_eq!(
        store["arn"].as_str().unwrap_or_default(),
        store_arn(&store_id),
        "setup: the store's own ARN is the one a grant has to name, got {store}"
    );
    as_the_account(
        &router,
        "CreatePolicy",
        &json!({
            "policyStoreId": store_id,
            "definition": { "static": { "statement": PERMIT } },
        }),
    )
    .await;
    let created_alias = as_the_account(
        &router,
        "CreatePolicyStoreAlias",
        &json!({ "aliasName": ALIAS, "policyStoreId": store_id }),
    )
    .await;
    assert_eq!(
        created_alias["aliasArn"].as_str().unwrap_or_default(),
        alias_arn(ALIAS),
        "setup: the alias ARN is the one a statement names, got {created_alias}"
    );

    let store_arn = store_arn(&store_id);
    let alias_arn = alias_arn(ALIAS);
    // The documents the rows are decided against, and how each is put in force.
    let callers = [
        caller(&router, "vp-gate-nothing", Attachment::Inline, vec![]).await,
        caller(
            &router,
            "vp-gate-alias-only",
            Attachment::Inline,
            vec![statement("Allow", &alias_arn)],
        )
        .await,
        caller(
            &router,
            "vp-gate-store",
            Attachment::Inline,
            vec![statement("Allow", &store_arn)],
        )
        .await,
        caller(
            &router,
            "vp-gate-deny-alias",
            Attachment::Inline,
            vec![statement("Allow", "*"), statement("Deny", &alias_arn)],
        )
        .await,
        caller(
            &router,
            "vp-gate-deny-alias-managed",
            Attachment::Managed,
            vec![statement("Allow", "*"), statement("Deny", &alias_arn)],
        )
        .await,
        caller(
            &router,
            "vp-gate-deny-alias-read",
            Attachment::Inline,
            vec![
                statement("Allow", "*"),
                // The READ of the alias alone — which is the access resolving it performs,
                // and nothing the operations over the store are.
                json!({
                    "Effect": "Deny",
                    "Action": format!("{VERIFIED_PERMISSIONS}:{ALIAS_READ}"),
                    "Resource": &alias_arn,
                }),
            ],
        )
        .await,
    ];
    const NOTHING: usize = 0;
    const ALIAS_ONLY: usize = 1;
    const STORE: usize = 2;
    const DENY_ALIAS: usize = 3;
    const DENY_ALIAS_MANAGED: usize = 4;
    const DENY_ALIAS_READ: usize = 5;

    /// An authorization request the seeded policy allows, addressed to `reference`.
    fn is_authorized(reference: &str) -> Value {
        json!({
            "policyStoreId": reference,
            "principal": { "entityType": "User", "entityId": "alice" },
            "action": { "actionType": "Action", "actionId": "view" },
            "resource": { "entityType": "Photo", "entityId": "vacation" },
        })
    }

    let rows = vec![
        Row {
            case: "an alias-only grant creating another alias of the same store",
            caller: ALIAS_ONLY,
            operation: "CreatePolicyStoreAlias",
            body: json!({
                "aliasName": REFUSED_ALIAS,
                "policyStoreId": store_id,
            }),
            expected: Expected::Refused {
                action: "CreatePolicyStoreAlias",
                resource: Some(store_arn.clone()),
                reason: Reason::NoPolicyAllows,
            },
        },
        Row {
            case: "a grant on the store creating another alias of it",
            caller: STORE,
            operation: "CreatePolicyStoreAlias",
            body: json!({ "aliasName": SECOND_ALIAS, "policyStoreId": store_id }),
            expected: Expected::Served,
        },
        Row {
            case: "a deny on the alias creating a DIFFERENT alias of the same store",
            caller: DENY_ALIAS,
            operation: "CreatePolicyStoreAlias",
            body: json!({ "aliasName": THIRD_ALIAS, "policyStoreId": store_id }),
            expected: Expected::Served,
        },
        Row {
            case: "an alias-only grant deciding through that alias",
            caller: ALIAS_ONLY,
            operation: "IsAuthorized",
            body: is_authorized(ALIAS),
            expected: Expected::Refused {
                action: "IsAuthorized",
                resource: Some(store_arn.clone()),
                reason: Reason::NoPolicyAllows,
            },
        },
        Row {
            case: "an alias-only grant deciding by the store's id",
            caller: ALIAS_ONLY,
            operation: "IsAuthorized",
            body: is_authorized(&store_id),
            expected: Expected::Refused {
                action: "IsAuthorized",
                resource: Some(store_arn.clone()),
                reason: Reason::NoPolicyAllows,
            },
        },
        Row {
            case: "a grant on the store deciding through its alias",
            caller: STORE,
            operation: "IsAuthorized",
            body: is_authorized(ALIAS),
            expected: Expected::Served,
        },
        Row {
            case: "a deny on the alias deciding through that alias",
            caller: DENY_ALIAS,
            operation: "IsAuthorized",
            body: is_authorized(ALIAS),
            // What the deny covers is the READ resolving the alias performs on it, so that
            // is the action the refusal names.
            expected: Expected::Refused {
                action: ALIAS_READ,
                resource: Some(alias_arn.clone()),
                reason: Reason::PolicyDeny,
            },
        },
        Row {
            case: "a deny of the alias READ alone, deciding through that alias",
            caller: DENY_ALIAS_READ,
            operation: "IsAuthorized",
            body: is_authorized(ALIAS),
            expected: Expected::Refused {
                action: ALIAS_READ,
                resource: Some(alias_arn.clone()),
                reason: Reason::PolicyDeny,
            },
        },
        Row {
            case: "a deny of the alias READ alone, deciding by the store's id instead",
            caller: DENY_ALIAS_READ,
            operation: "IsAuthorized",
            body: is_authorized(&store_id),
            expected: Expected::Served,
        },
        Row {
            case: "a deny on the alias deciding by the store's id instead",
            caller: DENY_ALIAS,
            operation: "IsAuthorized",
            body: is_authorized(&store_id),
            expected: Expected::Served,
        },
        Row {
            case: "an attached managed deny on the alias deciding through that alias",
            caller: DENY_ALIAS_MANAGED,
            operation: "IsAuthorized",
            body: is_authorized(ALIAS),
            expected: Expected::Refused {
                action: ALIAS_READ,
                resource: Some(alias_arn.clone()),
                reason: Reason::PolicyDeny,
            },
        },
        Row {
            case: "an attached managed deny on the alias deciding by the store's id instead",
            caller: DENY_ALIAS_MANAGED,
            operation: "IsAuthorized",
            body: is_authorized(&store_id),
            expected: Expected::Served,
        },
        Row {
            case: "an alias-only grant reading the alias itself",
            caller: ALIAS_ONLY,
            operation: "GetPolicyStoreAlias",
            // The alias IS the resource such a read acts on, so a grant naming it grants
            // the read — what it does not grant is anything performed on the store.
            body: json!({ "aliasName": ALIAS }),
            expected: Expected::Served,
        },
        Row {
            case: "a deny on the alias reading the alias itself",
            caller: DENY_ALIAS,
            operation: "GetPolicyStoreAlias",
            body: json!({ "aliasName": ALIAS }),
            expected: Expected::Refused {
                action: ALIAS_READ,
                resource: Some(alias_arn.clone()),
                reason: Reason::PolicyDeny,
            },
        },
        Row {
            case: "a grant on the store reading its alias",
            caller: STORE,
            operation: "GetPolicyStoreAlias",
            body: json!({ "aliasName": ALIAS }),
            expected: Expected::Served,
        },
        Row {
            case: "a principal granted nothing of this service reading the store",
            caller: NOTHING,
            operation: "GetPolicyStore",
            body: json!({ "policyStoreId": store_id }),
            expected: Expected::Refused {
                action: "GetPolicyStore",
                resource: Some(store_arn.clone()),
                reason: Reason::NoPolicyAllows,
            },
        },
        Row {
            case: "a principal granted nothing listing the account's stores",
            caller: NOTHING,
            operation: "ListPolicyStores",
            body: json!({}),
            // The listing addresses no resource of its own, so IAM's sentence names none.
            expected: Expected::Refused {
                action: "ListPolicyStores",
                resource: None,
                reason: Reason::NoPolicyAllows,
            },
        },
        Row {
            case: "a grant scoped to one store listing the account's stores",
            caller: STORE,
            operation: "ListPolicyStores",
            body: json!({}),
            // A call that addresses no single resource is judged against every resource,
            // where the grant question is whether any readable Allow covers the action at
            // all: refusing it on the resource element would deny a call AWS permits.
            expected: Expected::Served,
        },
    ];

    for row in rows {
        let Row {
            case,
            caller: who,
            operation,
            body,
            expected,
        } = row;
        let caller = &callers[who];
        let answer = vp(&router, &caller.access_key_id, operation, &body).await;
        match expected {
            Expected::Served => assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the call to reach the operation, got {} {:?} with {}",
                answer.status, answer.code, answer.body
            ),
            Expected::Refused {
                action,
                resource,
                reason,
            } => {
                assert_eq!(
                    (answer.status, answer.code.as_str()),
                    (ACCESS_DENIED_STATUS, ACCESS_DENIED),
                    "case {case:?}: expected HTTP {ACCESS_DENIED_STATUS} {ACCESS_DENIED}, got {} \
                     {:?} with {}",
                    answer.status,
                    answer.code,
                    answer.body
                );
                let action = format!("{VERIFIED_PERMISSIONS}:{action}");
                assert_eq!(
                    answer.message(),
                    refusal_message(&caller.principal, &action, resource.as_deref(), reason),
                    "case {case:?}: expected IAM's own sentence, got {}",
                    answer.body
                );
            }
        }
    }

    // The two rows that were served really did decide, and the refused ones changed nothing:
    // the store still holds exactly the aliases the served calls created.
    let decided = vp(
        &router,
        &callers[STORE].access_key_id,
        "IsAuthorized",
        &is_authorized(ALIAS),
    )
    .await;
    assert_eq!(
        decided.body["decision"].as_str().unwrap_or_default(),
        "ALLOW",
        "case \"a grant on the store deciding through its alias\": the stored permit decides, \
         got {}",
        decided.body
    );
    let listed = as_the_account(&router, "ListPolicyStoreAliases", &json!({})).await;
    let mut names: Vec<String> = listed["policyStoreAliases"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|alias| alias["aliasName"].as_str().unwrap_or_default().to_string())
        .collect();
    names.sort();
    let mut expected = vec![
        ALIAS.to_string(),
        SECOND_ALIAS.to_string(),
        THIRD_ALIAS.to_string(),
    ];
    expected.sort();
    assert_eq!(
        names, expected,
        "case \"what the refused creation left behind\": only the served creations may have \
         stored an alias, and {REFUSED_ALIAS} must exist nowhere, got {listed}"
    );
}
