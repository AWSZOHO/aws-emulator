// SPDX-License-Identifier: CC0-1.0

//! WHO may reach a workspace's Prometheus data plane, driven end to end over the real request
//! path (an HTTP request through the router into the mounted service), so what is asserted is
//! what a client holding those credentials sees.
//!
//! THE RULE UNDER TEST: every request to a workspace's announced Prometheus endpoint is
//! authorized, after the router authenticates it and BEFORE the endpoint runs, against the
//! identity-based policies in force on the signing principal together with the resource-based
//! policy the addressed workspace carries, for the action that endpoint's requests are
//! published under (`aps:RemoteWrite` for `api/v1/remote_write`, `aps:QueryMetrics` for
//! `api/v1/query`, `aps:ListRules` for the ruler's `api/v1/rules`) on that workspace's ARN. An
//! explicit `Deny` in either kind of document refuses the request whatever any grant says, an
//! `Allow` in either grants it, and a request no readable statement allows falls to IAM's
//! default deny and is answered HTTP 403 `AccessDeniedException` naming the principal, the
//! action and the workspace — with none of the endpoint's own work done.
//!
//! The role, its inline policy and the session live in the IAM and STS stores of the SAME
//! shared engine — the stores those services' own handlers write — so the documents under test
//! are the ones `iam:PutRolePolicy` stores and the principal a refusal blames is the one
//! `sts:GetCallerIdentity` answers for the key the request signed with.
//!
//! The tables span what the rule generalises over: the endpoint addressed (all three) and the
//! action each needs, the document in force (none, a grant to this role, a grant to everyone, a
//! grant of another action, a grant over another workspace, a grant to another principal, an
//! explicit deny, an identity-based grant), which kind of document carries it (the workspace's
//! own policy, the caller's identity policy) and the kind of principal signing (an assumed-role
//! session, an IAM user's long-term key, the account's own published credential).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_amp_amazonprometheusservice::state as aps;
use service_com_amazonaws_amp_amazonprometheusservice::EmulatedService;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request of this suite is signed for.
const REGION: &str = "us-west-2";

/// The access key id of the assumed-role session the rows sign with.
const SESSION_KEY_ID: &str = "ASIAEXAMPLEAPSQUERYSESS";

/// The access key id of the IAM user the long-term row signs with.
const USER_KEY_ID: &str = "AKIAEXAMPLEAPSQUERYUSER";

/// An access key id neither store holds a record for: the account's own published credential,
/// which holds no IAM policy. The value every other suite of this crate signs with.
const AMBIENT_KEY_ID: &str = "AKIDEXAMPLE";

/// The role the session is assumed from, the session's own name, the IAM user, and the name of
/// the inline policy an identity-based row puts in force.
const ROLE: &str = "aps-reader-role";
const SESSION: &str = "reader-session";
const USER: &str = "aps-reader";
const POLICY_NAME: &str = "inline";

/// How long the seeded session lasts: an hour, STS's own default.
const SESSION_SECONDS: i32 = 3_600;

/// The error this plane refuses an unauthorized request with: the common error the model binds
/// to every operation of this service (`smithy_query(query="service_info")` `common_errors`),
/// whose `httpError` is 403.
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The reason clauses AWS closes an IAM denial sentence with, one per rule that withheld the
/// grant. SOURCE: IAM's own refusal wording, as every gate of this tree states it.
const EXPLICIT_DENY_IN_RESOURCE_POLICY: &str = "with an explicit deny in a resource-based policy";
const EXPLICIT_DENY_IN_IDENTITY_POLICY: &str = "with an explicit deny in an identity-based policy";

/// How long a case waits for a clock-owed transition before giving up, and how often it looks
/// again. The deadline is generous enough that a loaded host still settles inside it; each look
/// is one call of the same reader a client would poll.
const SETTLING_DEADLINE: Duration = Duration::from_secs(90);
const SETTLING_LOOK_INTERVAL: Duration = Duration::from_millis(50);

/// The actions this plane's three endpoints are published under. SOURCE: the action each
/// Prometheus-compatible API of this service requires, as its API reference pairs the path with
/// the action.
const QUERY_ACTION: &str = "aps:QueryMetrics";
const REMOTE_WRITE_ACTION: &str = "aps:RemoteWrite";
const RULES_ACTION: &str = "aps:ListRules";

/// The ARN the account holds the role under: the identity whose policies an assumed-role
/// session's request is judged on, and the principal a resource-based grant names.
fn role_arn() -> String {
    format!("arn:aws:iam::{}:role/{ROLE}", engine::emulator_account_id())
}

/// The principal ARN the seeded session speaks for — what a refusal must name.
fn session_arn() -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{ROLE}/{SESSION}",
        engine::emulator_account_id()
    )
}

/// The ARN the account holds the IAM user under.
fn user_arn() -> String {
    format!("arn:aws:iam::{}:user/{USER}", engine::emulator_account_id())
}

/// The sentence AWS refuses an unauthorized call with: the principal that signed, the action it
/// asked for, the resource it addressed and the rule that withheld the grant.
///
/// Spelled out here rather than taken from the emulator's own composition, so the test holds the
/// wording to AWS's and not to this implementation's. SOURCE: the standard IAM denial sentence.
fn denial(principal: &str, action: &str, resource: &str, reason: &str) -> String {
    format!("User: {principal} is not authorized to perform: {action} on resource: {resource} {reason}")
}

/// The clause closing the sentence when nothing allowed the action at all — IAM's default deny.
fn no_identity_policy_allows(action: &str) -> String {
    format!("because no identity-based policy allows the {action} action")
}

/// One response as this suite reads it: the status, the wire error type and the body.
#[derive(Debug)]
struct Answered {
    status: u16,
    error_type: String,
    body: Value,
    raw: String,
}

impl Answered {
    /// The message of a refusal, as the layer in front of this API carries it: the member
    /// `Message`, which the recorded refusal of this plane names (an AWS SDK reads either
    /// spelling).
    fn message(&self) -> String {
        self.body["Message"].as_str().unwrap_or_default().to_string()
    }
}

/// The emulator under test: this service on its own shared engine, whose IAM and STS stores the
/// suite seeds the caller into.
///
/// Its own harness rather than `workspace_lifecycle`'s, because every request here is signed by
/// the PRINCIPAL a row is about, which that harness's one credential cannot express.
struct Plane {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Plane {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// Dispatch one request signed with `key_id` — the credential scope names the region and the
    /// identity the request speaks for; the signature itself is not checked here.
    async fn send_as(
        &self,
        key_id: &str,
        method: &str,
        uri: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> Answered {
        let mut builder = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("aps.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={key_id}/20260101/{REGION}/aps/aws4_request, \
                     SignedHeaders=host, Signature=0123456789abcdef"
                ),
            );
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let request = builder
            .body(Bytes::from(body))
            .expect("a well-formed test request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let bytes = response.into_body().to_vec();
        let raw = String::from_utf8_lossy(&bytes).to_string();
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        Answered {
            status,
            error_type,
            body,
            raw,
        }
    }

    /// One control-plane call, signed with the account's own published credential.
    async fn control(&self, method: &str, uri: &str, body: &str) -> Answered {
        self.send_as(
            AMBIENT_KEY_ID,
            method,
            uri,
            &[("content-type", "application/json")],
            body.as_bytes().to_vec(),
        )
        .await
    }

    /// Create a workspace and wait until it reports `ACTIVE`, the status its data plane is
    /// served under; answer its id and the ARN the service minted for it.
    ///
    /// Waits for the CONDITION rather than for a span: the settling is owed at an instant the
    /// service decides, so each look is one `DescribeWorkspace` a client would make.
    async fn active_workspace(&self, alias: &str) -> (String, String) {
        let created = self
            .control("POST", "/workspaces", &json!({ "alias": alias }).to_string())
            .await;
        assert_eq!(
            created.status, 202,
            "create {alias:?}: expected HTTP 202, got {created:?}"
        );
        let workspace_id = created.body["workspaceId"]
            .as_str()
            .unwrap_or_else(|| panic!("create {alias:?}: no workspaceId in {:?}", created.body))
            .to_string();
        let deadline = Instant::now() + SETTLING_DEADLINE;
        loop {
            let described = self
                .control("GET", &format!("/workspaces/{workspace_id}"), "")
                .await;
            let workspace = &described.body["workspace"];
            if workspace["status"]["statusCode"].as_str() == Some(aps::STATUS_ACTIVE) {
                let arn = workspace["arn"]
                    .as_str()
                    .unwrap_or_else(|| panic!("create {alias:?}: no arn in {described:?}"))
                    .to_string();
                return (workspace_id, arn);
            }
            assert!(
                Instant::now() < deadline,
                "create {alias:?}: the workspace never reported ACTIVE, last answer {described:?}"
            );
            tokio::time::sleep(SETTLING_LOOK_INTERVAL).await;
        }
    }

    /// Put `document` in force on `workspace_id` as the policy it carries, or take the policy off
    /// when `None`.
    ///
    /// Written straight into the record `PutResourcePolicy` writes and
    /// `DescribeResourcePolicy` reads back (`crate::resource_policy_lifecycle` drives that
    /// round trip over the wire), at the `ACTIVE` status a settled policy is at — so a row costs
    /// no clock-owed transition of its own and the table stays fast. One case below puts and
    /// deletes the policy through the real operations instead.
    fn given_workspace_policy(&self, workspace_id: &str, document: Option<&Value>) {
        let state = aps::service_state(&*self.engine).expect("this service's store");
        let mut store = state.lock();
        let workspace = store
            .held_region_mut(REGION)
            .and_then(|held| held.workspaces.get_mut(workspace_id))
            .expect("the workspace this suite created");
        workspace.policy = document.map(|document| aps::ResourcePolicy {
            policy_document: document.to_string(),
            status_code: aps::POLICY_STATUS_ACTIVE.to_string(),
            revision: 1,
            transition_due: None,
            client_token: None,
            delete_token: None,
        });
    }

    /// Record the role and the assumed-role session [`SESSION_KEY_ID`] speaks for, and the IAM
    /// user [`USER_KEY_ID`] belongs to — as `iam:CreateRole`, `sts:AssumeRole`,
    /// `iam:CreateUser` and `iam:CreateAccessKey` record them. Neither identity carries a policy.
    fn given_principals(&self) {
        let minted = aws_smithy_types::DateTime::from_secs(0);
        let iam_state = iam::service_state(&*self.engine).expect("the IAM store");
        {
            let mut store = iam_state.lock();
            store.roles.insert(
                iam::name_key(ROLE),
                service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
                    path: "/".to_string(),
                    role_name: ROLE.to_string(),
                    role_id: "AROAEXAMPLEAPSREADER01".to_string(),
                    arn: role_arn(),
                    create_date: minted,
                    assume_role_policy_document: None,
                    description: None,
                    max_session_duration: None,
                    max_signin_session_duration: None,
                    permissions_boundary: None,
                    tags: None,
                    role_last_used: None,
                    source_role_template: None,
                },
            );
            store.users.insert(
                iam::name_key(USER),
                service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::User {
                    path: "/".to_string(),
                    user_name: USER.to_string(),
                    user_id: "AIDAEXAMPLEAPSREADER01".to_string(),
                    arn: user_arn(),
                    create_date: minted,
                    password_last_used: None,
                    permissions_boundary: None,
                    tags: None,
                },
            );
            store.access_keys.insert(
                USER_KEY_ID.to_string(),
                iam::AccessKeyRecord {
                    user_key: iam::name_key(USER),
                    status: iam::ACCESS_KEY_ACTIVE_STATUS.to_string(),
                    create_date: minted,
                },
            );
        }
        let role_arn = role_arn();
        let vend = sts::NewSession {
            role_arn: Some(role_arn.clone()),
            ..sts::NewSession::new(
                sts::Identity {
                    user_id: sts::role_id(&role_arn),
                    account: engine::emulator_account_id().to_string(),
                    arn: session_arn(),
                },
                sts::SessionKind::AssumedRole,
                SESSION_SECONDS,
            )
        };
        let sts_state = sts::service_state(&*self.engine).expect("the STS store");
        sts_state
            .lock()
            .insert(vend.into_session(SESSION_KEY_ID, SystemTime::now()))
            .expect("the session is recorded");
    }

    /// Put `document` in force as the role's inline policy, replacing whatever it carried — what
    /// `iam:PutRolePolicy` does. `None` takes every policy off it, as the matching delete does.
    fn given_role_policy(&self, document: Option<&Value>) {
        let state = iam::service_state(&*self.engine).expect("the IAM store");
        let mut store = state.lock();
        let key = iam::name_key(ROLE);
        match document {
            None => {
                store.role_inline_policies.remove(&key);
            }
            Some(document) => {
                store.role_inline_policies.insert(
                    key,
                    BTreeMap::from([(
                        iam::name_key(POLICY_NAME),
                        iam::InlinePolicy {
                            policy_name: POLICY_NAME.to_string(),
                            policy_document: document.to_string(),
                        },
                    )]),
                );
            }
        }
    }
}

/// A resource-based policy document: `effect` on `action` over `resource`, for `principal`.
fn resource_policy(effect: &str, principal: &str, action: &str, resource: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": effect,
            "Principal": { "AWS": principal },
            "Action": [action],
            "Resource": resource,
        }],
    })
}

/// An identity-based policy document: `effect` on `action` over `resource`. An identity-based
/// document states no `Principal` element.
fn identity_policy(effect: &str, action: &str, resource: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": effect, "Action": [action], "Resource": resource }],
    })
}

/// `GET <workspace endpoint>api/v1/query` with an expression needing no samples, so what a case
/// reads is the authorization decision and not what the workspace holds.
fn query_uri(workspace_id: &str) -> String {
    format!(
        "/workspaces/{workspace_id}/{}/query?query=vector(5)",
        aps::PROMETHEUS_API_VERSION
    )
}

/// `GET <workspace endpoint>api/v1/rules`, the ruler's report.
fn rules_uri(workspace_id: &str) -> String {
    format!(
        "/workspaces/{workspace_id}/{}/rules",
        aps::PROMETHEUS_API_VERSION
    )
}

/// `POST <workspace endpoint>api/v1/remote_write`.
fn remote_write_uri(workspace_id: &str) -> String {
    format!(
        "/workspaces/{workspace_id}/{}/remote_write",
        aps::PROMETHEUS_API_VERSION
    )
}

/// Which endpoint a row addresses, with the action it is published under and the status it
/// answers a request this plane serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Endpoint {
    Query,
    RemoteWrite,
    Rules,
}

impl Endpoint {
    fn action(self) -> &'static str {
        match self {
            Self::Query => QUERY_ACTION,
            Self::RemoteWrite => REMOTE_WRITE_ACTION,
            Self::Rules => RULES_ACTION,
        }
    }

    /// The status this endpoint answers a request it served.
    fn served_status(self) -> u16 {
        match self {
            // The remote-write specification gives a receiver's success as `204 No Content`.
            Self::RemoteWrite => 204,
            Self::Query | Self::Rules => 200,
        }
    }

    /// Send this endpoint's request, signed with `key_id`.
    async fn send(self, plane: &Plane, key_id: &str, workspace_id: &str) -> Answered {
        match self {
            Self::Query => {
                plane
                    .send_as(key_id, "GET", &query_uri(workspace_id), &[], Vec::new())
                    .await
            }
            Self::Rules => {
                plane
                    .send_as(key_id, "GET", &rules_uri(workspace_id), &[], Vec::new())
                    .await
            }
            Self::RemoteWrite => {
                let now = aps::unix_millis(SystemTime::now());
                let labels: &[(&str, &str)] = &[];
                let samples: &[(i64, f64)] = &[(now, 1.0)];
                let body = crate::prometheus_data_plane::remote_write_body(&[(
                    "aps_authorization_probe",
                    labels,
                    samples,
                )]);
                plane
                    .send_as(
                        key_id,
                        "POST",
                        &remote_write_uri(workspace_id),
                        &crate::prometheus_data_plane::remote_write_headers(),
                        body,
                    )
                    .await
            }
        }
    }
}

/// One row: its name, the endpoint addressed, the document on the workspace, the document in
/// force on the role, and — when the request must be refused — the clause that closes the
/// refusal.
type Row = (
    &'static str,
    Endpoint,
    Option<Value>,
    Option<Value>,
    Option<String>,
);

/// Assert one row's verdict: a served request answers the endpoint's own success, and a refused
/// one answers 403 `AccessDeniedException` naming the principal, the action and the workspace,
/// with none of the endpoint's answer in it.
fn assert_verdict(
    case: &str,
    endpoint: Endpoint,
    answered: &Answered,
    refused_with: Option<&str>,
    principal: &str,
    workspace_arn: &str,
) {
    match refused_with {
        None => assert_eq!(
            answered.status,
            endpoint.served_status(),
            "case {case:?}: a grant for {} must be served, got {answered:?}",
            endpoint.action()
        ),
        Some(reason) => {
            assert_eq!(
                answered.status, ACCESS_DENIED_STATUS,
                "case {case:?}: expected HTTP {ACCESS_DENIED_STATUS}, got {answered:?}"
            );
            assert_eq!(
                answered.error_type, ACCESS_DENIED_CODE,
                "case {case:?}: the wire error type must name the modelled shape, got {answered:?}"
            );
            let expected = denial(principal, endpoint.action(), workspace_arn, reason);
            assert_eq!(
                answered.message(),
                expected,
                "case {case:?}: expected the denial sentence {expected:?}, got {answered:?}"
            );
            assert!(
                !answered.raw.contains("\"success\""),
                "case {case:?}: a refused request must carry none of the endpoint's answer, got \
                 {answered:?}"
            );
        }
    }
}

/// RULE: a request to a workspace's Prometheus endpoint is served only where a document in force
/// allows that endpoint's action on that workspace's ARN for the signing principal — the
/// workspace's own resource-based policy or the caller's identity-based policy — and is refused
/// 403 `AccessDeniedException` otherwise.
///
/// The rows differ along what the rule generalises over: which document carries the grant, the
/// action it names, the resource it is scoped to, the principal it names, its effect, and which
/// of the three endpoints the request addressed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_data_plane_request_is_served_only_where_a_document_in_force_allows_it() {
    let plane = Plane::new();
    plane.given_principals();
    let (workspace_id, workspace_arn) = plane.active_workspace("authorization").await;
    // A workspace of this account and Region that the request does NOT address, so a statement
    // scoped to it covers nothing the rows ask for.
    let other_workspace_arn = aps::workspace_arn(REGION, "ws-00000000-0000-0000-0000-000000000000");
    let other_role_arn = format!(
        "arn:aws:iam::{}:role/another-reader-role",
        engine::emulator_account_id()
    );
    let default_deny = |action: &str| Some(no_identity_policy_allows(action));

    let rows: Vec<Row> = vec![
        (
            "no document anywhere",
            Endpoint::Query,
            None,
            None,
            default_deny(QUERY_ACTION),
        ),
        (
            "the workspace's policy grants this action to the role",
            Endpoint::Query,
            Some(resource_policy(
                "Allow",
                &role_arn(),
                QUERY_ACTION,
                &workspace_arn,
            )),
            None,
            None,
        ),
        (
            "the workspace's policy grants this action to every principal",
            Endpoint::Query,
            Some(resource_policy("Allow", "*", QUERY_ACTION, &workspace_arn)),
            None,
            None,
        ),
        (
            "the workspace's policy grants another endpoint's action",
            Endpoint::Query,
            Some(resource_policy(
                "Allow",
                &role_arn(),
                REMOTE_WRITE_ACTION,
                &workspace_arn,
            )),
            None,
            default_deny(QUERY_ACTION),
        ),
        (
            "the workspace's policy grants the action over another workspace",
            Endpoint::Query,
            Some(resource_policy(
                "Allow",
                &role_arn(),
                QUERY_ACTION,
                &other_workspace_arn,
            )),
            None,
            default_deny(QUERY_ACTION),
        ),
        (
            "the workspace's policy grants the action to another principal",
            Endpoint::Query,
            Some(resource_policy(
                "Allow",
                &other_role_arn,
                QUERY_ACTION,
                &workspace_arn,
            )),
            None,
            default_deny(QUERY_ACTION),
        ),
        (
            "the workspace's policy denies the action to the role",
            Endpoint::Query,
            Some(resource_policy(
                "Deny",
                &role_arn(),
                QUERY_ACTION,
                &workspace_arn,
            )),
            None,
            Some(EXPLICIT_DENY_IN_RESOURCE_POLICY.to_string()),
        ),
        (
            "an identity policy grants the action on this workspace",
            Endpoint::Query,
            None,
            Some(identity_policy("Allow", QUERY_ACTION, &workspace_arn)),
            None,
        ),
        (
            "an identity policy grants the action over another workspace",
            Endpoint::Query,
            None,
            Some(identity_policy("Allow", QUERY_ACTION, &other_workspace_arn)),
            default_deny(QUERY_ACTION),
        ),
        (
            "an identity policy denies what the workspace's policy grants",
            Endpoint::Query,
            Some(resource_policy("Allow", "*", QUERY_ACTION, &workspace_arn)),
            Some(identity_policy("Deny", QUERY_ACTION, &workspace_arn)),
            Some(EXPLICIT_DENY_IN_IDENTITY_POLICY.to_string()),
        ),
        (
            "the workspace's policy grants only the query action to a write",
            Endpoint::RemoteWrite,
            Some(resource_policy("Allow", "*", QUERY_ACTION, &workspace_arn)),
            None,
            default_deny(REMOTE_WRITE_ACTION),
        ),
        (
            "the workspace's policy grants the write action to a write",
            Endpoint::RemoteWrite,
            Some(resource_policy(
                "Allow",
                "*",
                REMOTE_WRITE_ACTION,
                &workspace_arn,
            )),
            None,
            None,
        ),
        (
            "an identity policy grants every action of this namespace to a write",
            Endpoint::RemoteWrite,
            None,
            Some(identity_policy("Allow", "aps:*", &workspace_arn)),
            None,
        ),
        (
            "the workspace's policy grants only the query action to a rules report",
            Endpoint::Rules,
            Some(resource_policy("Allow", "*", QUERY_ACTION, &workspace_arn)),
            None,
            default_deny(RULES_ACTION),
        ),
        (
            "the workspace's policy grants the rules action to a rules report",
            Endpoint::Rules,
            Some(resource_policy("Allow", "*", RULES_ACTION, &workspace_arn)),
            None,
            None,
        ),
    ];

    for (case, endpoint, workspace_policy, role_policy, refused_with) in &rows {
        plane.given_workspace_policy(&workspace_id, workspace_policy.as_ref());
        plane.given_role_policy(role_policy.as_ref());
        let answered = endpoint.send(&plane, SESSION_KEY_ID, &workspace_id).await;
        assert_verdict(
            case,
            *endpoint,
            &answered,
            refused_with.as_deref(),
            &session_arn(),
            &workspace_arn,
        );
    }
}

/// RULE: the principal the decision is taken for, and the one a refusal names, is the identity
/// the request's access key id speaks for — the assumed-role session STS minted, the IAM user a
/// long-term key belongs to, or the account's own published credential, which holds no IAM
/// policy and is not bounded by this gate.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_refusal_names_the_principal_the_signing_credentials_speak_for() {
    let plane = Plane::new();
    plane.given_principals();
    let (workspace_id, workspace_arn) = plane.active_workspace("principals").await;
    // No document in force anywhere, so every bounded principal falls to IAM's default deny.
    plane.given_workspace_policy(&workspace_id, None);
    plane.given_role_policy(None);

    // (case, the key id the request signs with, the principal a refusal must name — `None` for a
    // caller this gate does not bound)
    let rows: Vec<(&str, &str, Option<String>)> = vec![
        (
            "an assumed-role session carrying no policy",
            SESSION_KEY_ID,
            Some(session_arn()),
        ),
        (
            "an IAM user's long-term key carrying no policy",
            USER_KEY_ID,
            Some(user_arn()),
        ),
        (
            "the account's own published credential",
            AMBIENT_KEY_ID,
            None,
        ),
    ];

    for (case, key_id, principal) in &rows {
        let answered = Endpoint::Query.send(&plane, key_id, &workspace_id).await;
        assert_verdict(
            case,
            Endpoint::Query,
            &answered,
            principal
                .as_ref()
                .map(|_| no_identity_policy_allows(QUERY_ACTION))
                .as_deref(),
            principal.as_deref().unwrap_or_default(),
            &workspace_arn,
        );
    }
}

/// RULE: the document the decision consults is the one `PutResourcePolicy` stored and
/// `DeleteResourcePolicy` takes off — so a grant put through the real operations is observable
/// as a served query, and deleting it refuses the identical request again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_grant_the_put_operation_stored_is_the_grant_the_plane_reads() {
    let plane = Plane::new();
    plane.given_principals();
    let (workspace_id, workspace_arn) = plane.active_workspace("put-and-delete").await;
    let policy_uri = format!("/workspaces/{workspace_id}/policy");

    let refused = Endpoint::Query.send(&plane, SESSION_KEY_ID, &workspace_id).await;
    assert_verdict(
        "before the policy is put",
        Endpoint::Query,
        &refused,
        Some(&no_identity_policy_allows(QUERY_ACTION)),
        &session_arn(),
        &workspace_arn,
    );

    let document = resource_policy("Allow", &role_arn(), QUERY_ACTION, &workspace_arn);
    let put = plane
        .control(
            "PUT",
            &policy_uri,
            &json!({ "policyDocument": document.to_string() }).to_string(),
        )
        .await;
    assert_eq!(
        put.status, 202,
        "putting the policy must be accepted, got {put:?}"
    );
    let revision = await_policy_status(&plane, &policy_uri, aps::POLICY_STATUS_ACTIVE).await;

    let served = Endpoint::Query.send(&plane, SESSION_KEY_ID, &workspace_id).await;
    assert_verdict(
        "while the put policy is in force",
        Endpoint::Query,
        &served,
        None,
        &session_arn(),
        &workspace_arn,
    );

    let deleted = plane
        .control(
            "DELETE",
            &format!("{policy_uri}?revisionId={revision}"),
            "",
        )
        .await;
    assert_eq!(
        deleted.status, 202,
        "deleting the policy must be accepted, got {deleted:?}"
    );
    await_policy_gone(&plane, &policy_uri).await;

    let refused_again = Endpoint::Query.send(&plane, SESSION_KEY_ID, &workspace_id).await;
    assert_verdict(
        "once the policy is deleted",
        Endpoint::Query,
        &refused_again,
        Some(&no_identity_policy_allows(QUERY_ACTION)),
        &session_arn(),
        &workspace_arn,
    );
}

/// Look again until `DescribeResourcePolicy` reports `status`, and answer the revision it is at.
/// The transition is clock-owed, so the wait is for the CONDITION under a generous deadline.
async fn await_policy_status(plane: &Plane, policy_uri: &str, status: &str) -> String {
    let deadline = Instant::now() + SETTLING_DEADLINE;
    loop {
        let described = plane.control("GET", policy_uri, "").await;
        if described.body["policyStatus"].as_str() == Some(status) {
            return described.body["revisionId"]
                .as_str()
                .unwrap_or_else(|| panic!("no revisionId in {described:?}"))
                .to_string();
        }
        assert!(
            Instant::now() < deadline,
            "the policy never reported {status:?}, last answer {described:?}"
        );
        tokio::time::sleep(SETTLING_LOOK_INTERVAL).await;
    }
}

/// Look again until `DescribeResourcePolicy` reports the workspace carries no policy at all.
async fn await_policy_gone(plane: &Plane, policy_uri: &str) {
    let deadline = Instant::now() + SETTLING_DEADLINE;
    loop {
        let described = plane.control("GET", policy_uri, "").await;
        if described.status == 404 {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the policy was never taken off, last answer {described:?}"
        );
        tokio::time::sleep(SETTLING_LOOK_INTERVAL).await;
    }
}
