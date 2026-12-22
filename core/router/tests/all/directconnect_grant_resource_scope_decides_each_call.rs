// SPDX-License-Identifier: CC0-1.0

//! Which `Resource` element decides a Direct Connect call.
//!
//! > **RULE: a Direct Connect request is authorized by an identity-based statement only when
//! > that statement's `Resource` element covers the resource the request IMPLIES — the
//! > resource it names (by id, or by the ARN a member carries), and every resource of the
//! > type the operation addresses when the request names none — and not by its `Action`
//! > element alone. A call no statement covers is refused HTTP 400 `AccessDeniedException`
//! > with IAM's own sentence, having read and written nothing.**
//!
//! So a role whose only grant names ONE connection ARN may describe that connection and is
//! refused the UNSCOPED describe, which is a call over every connection of the account; a
//! grant over the connection type (`…:dxcon/*`) covers both; and a grant on `*` covers every
//! call of this service.
//!
//! Three crates have to agree for the rule to hold, which is why this is a router suite: IAM
//! holds the principals and the documents a client embedded in them, the token service mints
//! the session a request signs with, and Direct Connect takes the decision and words the
//! refusal. Everything is driven the way a client reaches it — `iam:CreateUser` /
//! `iam:PutUserPolicy` / `iam:CreateAccessKey`, `iam:CreateRole` / `iam:PutRolePolicy` /
//! `sts:AssumeRole`, then the signed call — so the document the decision is taken against is
//! the one IAM stored and the principal a refusal blames is the one the credential was minted
//! for.
//!
//! The table spans what the rule generalises over: which resource the call implies (one named
//! resource, another resource of the same type, every resource of the type, every resource of
//! ANOTHER type, a global resource type whose ARN carries no Region, and no resource of this
//! service at all), how the request names it (an id member, an ARN member, or nothing),
//! whether the call READS or WRITES, and what the caller's one document says (nothing about
//! this service, everything, one resource, a whole resource type, and an explicit `Deny`
//! beside a grant of everything) — under both kinds of principal a client signs with, an IAM
//! user's long-term key and an assumed-role session.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_directconnect_overtureservice::state::{
    CONNECTION_ARN_PATH, DIRECT_CONNECT_ARN_NAMESPACE, DIRECT_CONNECT_GATEWAY_ARN_PATH,
    VIRTUAL_INTERFACE_ARN_PATH,
};

use crate::query_wire::{element, form_encode};

/// The Region every call below is signed for, so the ARNs the decisions are taken about are
/// the ones this Region's resources carry.
const REGION: &str = "us-east-1";

/// The access-key id standing for the account's own published credential: neither STS nor IAM
/// holds a record for it, so it resolves to the account's ambient identity, which holds no IAM
/// policies — the position AWS account root credentials are in.
const ACCOUNT_KEY: &str = "EMULATORTESTKEY12345";

/// The wire name and the status of the refusal this service's authorization layer answers
/// with: a shape no operation of this model declares, because the decision is taken ahead of
/// the service.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 400;

/// This service's IAM action prefix, its signing name and `arnNamespace` alike, and the
/// `X-Amz-Target` prefix its awsJson1_1 wire carries.
const ACTION_PREFIX: &str = DIRECT_CONNECT_ARN_NAMESPACE;
const TARGET_PREFIX: &str = "OvertureService";

/// The resource IAM writes for a request that addresses no resource of this service.
const ANY_RESOURCE: &str = "*";

/// A Direct Connect location this emulator's catalog publishes, which the fixture's
/// connections are landed at.
const LOCATION: &str = "EqDC2";

/// One answer, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    /// The error SHAPE an awsJson1_1 failure names, where an awsJson client reads it: the
    /// body's `__type`, bare of any namespace.
    fn error_code(&self) -> String {
        self.body["__type"]
            .as_str()
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string()
    }

    /// The `message` the error document carries.
    fn message(&self) -> String {
        self.body["message"].as_str().unwrap_or_default().to_string()
    }
}

/// A principal a call is signed as: the access key id it presents, and the ARN a refusal must
/// blame it by — what `sts:GetCallerIdentity` reports for that key.
#[derive(Debug)]
struct Principal {
    access_key_id: String,
    arn: String,
}

/// A SigV4 `Authorization` header whose credential names `access_key_id` and whose scope names
/// `signing_name` and [`REGION`] — what routes the request and what Region the decision is
/// taken in. The signature is never checked: this router runs with request authentication off.
fn authorization(access_key_id: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// The emulator these rows drive: Direct Connect beside the IAM and STS services the
/// principals and their documents are made with, on ONE engine, as `core/router/src/lib.rs`
/// mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_directconnect_overtureservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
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

/// One Direct Connect call over its awsJson1_1 wire, signed with `access_key_id`.
async fn dx(
    router: &MultiServiceRouter,
    access_key_id: &str,
    operation: &str,
    body: &Value,
) -> Reply {
    let host = format!("{ACTION_PREFIX}.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header("authorization", authorization(access_key_id, ACTION_PREFIX))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let body = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    Reply { status, body }
}

/// One Direct Connect call signed as the account itself, which must succeed: the suite's setup
/// and read-back legs.
async fn served(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let reply = dx(router, ACCOUNT_KEY, operation, body).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the account's own {operation} must succeed, got {reply:?}"
    );
    reply.body
}

/// One awsQuery call to IAM or STS, signed with the account's own credential, which must
/// succeed: these are the suite's setup legs.
async fn query(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, String)],
) -> String {
    let mut form = format!("Action={action}&Version={version}");
    for (name, value) in params {
        form.push('&');
        form.push_str(&form_encode(name));
        form.push('=');
        form.push_str(&form_encode(value));
    }
    let host = format!("{signing_name}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", &host)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(ACCOUNT_KEY, signing_name))
        .body(Bytes::from(form))
        .expect("a well-formed awsQuery request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "setup: {signing_name} {action} must succeed, got {status} with {text}"
    );
    text
}

/// Create an IAM user carrying `document` as its one inline policy, mint a long-term access
/// key for it, and answer that key id with the user's own ARN.
async fn user(router: &MultiServiceRouter, user_name: &str, document: &str) -> Principal {
    let created = query(
        router,
        "iam",
        IAM_VERSION,
        "CreateUser",
        &[("UserName", user_name.to_string())],
    )
    .await;
    let arn = element(&created, "Arn");
    query(
        router,
        "iam",
        IAM_VERSION,
        "PutUserPolicy",
        &[
            ("UserName", user_name.to_string()),
            ("PolicyName", INLINE_POLICY.to_string()),
            ("PolicyDocument", document.to_string()),
        ],
    )
    .await;
    let minted = query(
        router,
        "iam",
        IAM_VERSION,
        "CreateAccessKey",
        &[("UserName", user_name.to_string())],
    )
    .await;
    Principal {
        access_key_id: element(&minted, "AccessKeyId"),
        arn,
    }
}

/// Create an IAM role carrying `document` as its one inline policy, assume it through STS, and
/// answer the session's access key id with the session ARN — the principal shape a client that
/// scopes a reader role to one connection signs with.
async fn assumed_role(router: &MultiServiceRouter, role_name: &str, document: &str) -> Principal {
    let account = engine::emulator_account_id();
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{account}:root") },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    query(
        router,
        "iam",
        IAM_VERSION,
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    query(
        router,
        "iam",
        IAM_VERSION,
        "PutRolePolicy",
        &[
            ("RoleName", role_name.to_string()),
            ("PolicyName", INLINE_POLICY.to_string()),
            ("PolicyDocument", document.to_string()),
        ],
    )
    .await;
    let assumed = query(
        router,
        "sts",
        STS_VERSION,
        "AssumeRole",
        &[
            (
                "RoleArn",
                format!("arn:aws:iam::{account}:role/{role_name}"),
            ),
            ("RoleSessionName", "dx-reader".to_string()),
        ],
    )
    .await;
    Principal {
        access_key_id: element(&assumed, "AccessKeyId"),
        arn: element(&assumed, "Arn"),
    }
}

/// The awsQuery API versions of the two setup services.
const IAM_VERSION: &str = "2010-05-08";
const STS_VERSION: &str = "2011-06-15";

/// The one name a document is put on a principal under.
const INLINE_POLICY: &str = "grants";

/// A document with one `Allow` of `action` on `resource`.
fn allow(action: &str, resource: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": action, "Resource": resource }],
    })
    .to_string()
}

/// A document granting every action of this service on everything and explicitly DENYING
/// `denied` — the least-privilege shape a caller holds when one action is withheld.
fn allow_every_action_but(denied: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            { "Effect": "Allow", "Action": format!("{ACTION_PREFIX}:*"), "Resource": "*" },
            { "Effect": "Deny", "Action": denied, "Resource": "*" },
        ],
    })
    .to_string()
}

/// The ARN of the resource `identifier` of the kind whose ARN resource path is `path`, in
/// `region` — empty for the kinds whose resources are global.
fn dx_arn(region: &str, path: &str, identifier: &str) -> String {
    format!(
        "arn:aws:{ACTION_PREFIX}:{region}:{}:{path}/{identifier}",
        engine::emulator_account_id()
    )
}

/// The ARN of one connection of this account, which is landed in the Region it was created in.
fn connection_arn(connection_id: &str) -> String {
    dx_arn(REGION, CONNECTION_ARN_PATH, connection_id)
}

/// What every connection ARN of this account in this Region begins with, up to and including
/// the separator its own id follows — which is what a grant over the whole connection TYPE
/// covers.
fn connection_arn_prefix() -> String {
    connection_arn("")
}

/// One request a decision is taken about: the call itself, the operation whose action IAM
/// judges it by, and the resources it implies.
struct Gate {
    case: &'static str,
    operation: &'static str,
    body: Value,
    /// Every resource the request implies, which is what a statement's `Resource` element is
    /// matched against.
    resources: Vec<String>,
    /// Whether this call WRITES: a refused write must leave the account exactly as it was.
    writes: bool,
}

impl Gate {
    /// The IAM action this request asks for.
    fn action(&self) -> String {
        format!("{ACTION_PREFIX}:{}", self.operation)
    }
}

/// What a caller's one document says, as the rows below vary it.
#[derive(Debug, Clone)]
enum Grant {
    /// The account's own published credential, which holds no IAM policies at all.
    AccountCredential,
    /// A document that says nothing about this service.
    NothingAboutThisService,
    /// Every action of this service on every resource.
    Everything,
    /// Every action of this service, scoped to ONE connection's ARN.
    OneConnection(String),
    /// Every action of this service, scoped to every connection of the account.
    EveryConnection,
    /// Every action of this service on everything, with ONE action explicitly denied.
    EverythingBut(&'static str),
}

impl Grant {
    /// Whether this document lets `gate` through.
    ///
    /// A grant scoped to one resource, or to one resource TYPE, still lets through a call that
    /// implies no resource of this service: there the grant question is the weaker one —
    /// whether any readable `Allow` covers the action at all — because such a call carries no
    /// ARN for a resource element to be matched against.
    fn serves(&self, gate: &Gate) -> bool {
        match self {
            Self::AccountCredential | Self::Everything => true,
            Self::NothingAboutThisService => false,
            Self::EverythingBut(denied) => gate.action() != *denied,
            Self::OneConnection(arn) => gate
                .resources
                .iter()
                .all(|resource| resource == arn || resource == ANY_RESOURCE),
            Self::EveryConnection => gate.resources.iter().all(|resource| {
                resource == ANY_RESOURCE || resource.starts_with(&connection_arn_prefix())
            }),
        }
    }

    /// The clause the refusal of a call this document withholds closes with: IAM states an
    /// explicit `Deny` and its own default deny differently.
    fn reason(&self, action: &str) -> String {
        match self {
            Self::EverythingBut(_) => {
                "with an explicit deny in an identity-based policy".to_string()
            }
            _ => format!("because no identity-based policy allows the {action} action"),
        }
    }
}

/// The connections this account holds, read back as the account itself.
async fn held_connections(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let listed = served(router, case, "DescribeConnections", &json!({})).await;
    listed["connections"]
        .as_array()
        .map(|connections| {
            connections
                .iter()
                .filter_map(|connection| {
                    connection["connectionId"].as_str().map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The tags this account holds on `resource_arn`, read back as the account itself, as
/// `key=value` pairs in a stable order.
async fn held_tags(router: &MultiServiceRouter, case: &str, resource_arn: &str) -> Vec<String> {
    let described = served(
        router,
        case,
        "DescribeTags",
        &json!({ "resourceArns": [resource_arn] }),
    )
    .await;
    let mut pairs: Vec<String> = described["resourceTags"]
        .as_array()
        .and_then(|resources| resources.first().cloned())
        .and_then(|resource| resource["tags"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .map(|tag| {
            format!(
                "{}={}",
                tag["key"].as_str().unwrap_or_default(),
                tag["value"].as_str().unwrap_or_default()
            )
        })
        .collect();
    pairs.sort();
    pairs
}

/// One connection this account holds, created the way a client creates one. Answers its id.
async fn given_connection(router: &MultiServiceRouter, name: &str) -> String {
    let created = served(
        router,
        "fixture",
        "CreateConnection",
        &json!({
            "connectionName": name,
            "location": LOCATION,
            "bandwidth": "1Gbps",
        }),
    )
    .await;
    created["connectionId"]
        .as_str()
        .unwrap_or_else(|| panic!("fixture: CreateConnection must answer a connectionId"))
        .to_string()
}

/// RULE: a Direct Connect call is served only where the `Resource` element of a statement in
/// force on the caller covers the resource the request implies; every other call is refused
/// HTTP 400 `AccessDeniedException` with IAM's own sentence, and performs nothing.
#[tokio::test]
async fn a_grants_resource_element_decides_each_direct_connect_call() {
    let router = build_router();

    // The fixture, made by the account's own credential: two connections, one of which the
    // resource-scoped grants below are written about.
    let granted = given_connection(&router, "dx-authz-granted").await;
    let elsewhere = given_connection(&router, "dx-authz-elsewhere").await;

    let gates = vec![
        Gate {
            case: "a listing naming the connection the grant names",
            operation: "DescribeConnections",
            body: json!({ "connectionId": &granted }),
            resources: vec![connection_arn(&granted)],
            writes: false,
        },
        Gate {
            case: "the same listing naming no connection, which is over all of them",
            operation: "DescribeConnections",
            body: json!({}),
            resources: vec![connection_arn(ANY_RESOURCE)],
            writes: false,
        },
        Gate {
            case: "a listing naming another connection of the account",
            operation: "DescribeConnections",
            body: json!({ "connectionId": &elsewhere }),
            resources: vec![connection_arn(&elsewhere)],
            writes: false,
        },
        Gate {
            case: "a listing of another resource type, over all of them",
            operation: "DescribeVirtualInterfaces",
            body: json!({}),
            resources: vec![dx_arn(REGION, VIRTUAL_INTERFACE_ARN_PATH, ANY_RESOURCE)],
            writes: false,
        },
        Gate {
            case: "a listing of a GLOBAL resource type, whose ARN carries no Region",
            operation: "DescribeDirectConnectGateways",
            body: json!({}),
            resources: vec![dx_arn("", DIRECT_CONNECT_GATEWAY_ARN_PATH, ANY_RESOURCE)],
            writes: false,
        },
        Gate {
            case: "a tag write naming its resource by ARN",
            operation: "TagResource",
            body: json!({
                "resourceArn": connection_arn(&granted),
                "tags": [{ "key": "probe", "value": "on" }],
            }),
            resources: vec![connection_arn(&granted)],
            writes: true,
        },
        Gate {
            case: "an operation that addresses no resource of this service",
            operation: "DescribeLocations",
            body: json!({}),
            resources: vec![ANY_RESOURCE.to_string()],
            writes: false,
        },
    ];

    let every_action = format!("{ACTION_PREFIX}:*");
    let principals: Vec<(Grant, Principal)> = vec![
        (
            Grant::AccountCredential,
            Principal {
                access_key_id: ACCOUNT_KEY.to_string(),
                arn: String::new(),
            },
        ),
        (
            Grant::NothingAboutThisService,
            user(&router, "dx-u-nothing", &allow("sqs:*", "*")).await,
        ),
        (
            Grant::Everything,
            user(&router, "dx-u-everything", &allow(&every_action, "*")).await,
        ),
        (
            Grant::OneConnection(connection_arn(&granted)),
            user(
                &router,
                "dx-u-one-connection",
                &allow(&every_action, &connection_arn(&granted)),
            )
            .await,
        ),
        (
            Grant::EveryConnection,
            user(
                &router,
                "dx-u-every-connection",
                &allow(&every_action, &connection_arn(ANY_RESOURCE)),
            )
            .await,
        ),
        (
            Grant::EverythingBut("directconnect:DescribeConnections"),
            user(
                &router,
                "dx-u-no-describe",
                &allow_every_action_but("directconnect:DescribeConnections"),
            )
            .await,
        ),
        (
            // The shape a client scopes a reader role to one connection with, reached the way
            // a client reaches it: a session of that role.
            Grant::OneConnection(connection_arn(&granted)),
            assumed_role(
                &router,
                "dx-r-one-connection",
                &allow(&every_action, &connection_arn(&granted)),
            )
            .await,
        ),
        (
            Grant::Everything,
            assumed_role(&router, "dx-r-everything", &allow(&every_action, "*")).await,
        ),
    ];

    for (grant, principal) in &principals {
        for gate in &gates {
            let case = format!("{grant:?} asking for {}", gate.case);
            let connections_before = held_connections(&router, &case).await;
            let tags_before = held_tags(&router, &case, &connection_arn(&granted)).await;
            let reply = dx(&router, &principal.access_key_id, gate.operation, &gate.body).await;

            if grant.serves(gate) {
                assert_eq!(
                    reply.status, 200,
                    "case {case:?}: expected the operation's own answer, got {reply:?}"
                );
                continue;
            }

            assert_eq!(
                (reply.status, reply.error_code().as_str()),
                (ACCESS_DENIED_STATUS, ACCESS_DENIED),
                "case {case:?}: expected HTTP {ACCESS_DENIED_STATUS} {ACCESS_DENIED}, got \
                 {reply:?}"
            );
            let action = gate.action();
            let expected = format!(
                "User: {} is not authorized to perform: {action} {}",
                principal.arn,
                grant.reason(&action)
            );
            assert_eq!(
                reply.message(),
                expected,
                "case {case:?}: expected IAM's authorization sentence {expected:?}, got {:?}",
                reply.message()
            );
            // A refused call performs nothing: no connection appears or disappears, and a
            // refused tag write leaves the resource's tags exactly as they were.
            assert_eq!(
                held_connections(&router, &case).await,
                connections_before,
                "case {case:?}: a refused call changes no connection of the account"
            );
            if gate.writes {
                assert_eq!(
                    held_tags(&router, &case, &connection_arn(&granted)).await,
                    tags_before,
                    "case {case:?}: a refused tag write leaves the tags as they were"
                );
            }
        }
    }
}
