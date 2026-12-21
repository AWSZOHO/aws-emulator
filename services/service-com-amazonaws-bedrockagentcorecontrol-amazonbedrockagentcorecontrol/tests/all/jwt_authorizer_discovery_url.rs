// SPDX-License-Identifier: CC0-1.0

//! The identity provider an inbound JWT authorizer names is RESOLVED while the write is
//! served: the discovery document at `customJWTAuthorizer.discoveryUrl` is fetched, and a
//! request whose provider answers that it publishes no document there is refused
//! `ValidationException` (HTTP 400) with nothing persisted.
//!
//! `CustomJWTAuthorizerConfiguration$discoveryUrl` is the URL that "is used to fetch OpenID
//! Connect configuration or authorization server metadata for validating incoming tokens"
//! (`smithy_query(query="shape",shape="CustomJWTAuthorizerConfiguration")`), so a URL that
//! leads to no such document names nothing that could authenticate an inbound caller — and the
//! resource must never settle usable behind it.
//!
//! The provider is the emulator's OWN: a user pool of the Amazon Cognito user pools service
//! publishes its OpenID Connect discovery document under its issuer, so the pool is created
//! and deleted through that service's front door and the document exists only because that
//! service answered for it. Both services are mounted on ONE engine here — what the assembled
//! emulator is — and the fetch travels the emulator's in-process transport, the same seam the
//! handler reaches every other service over.
//!
//! The rows span what the rule generalises over: whether the provider publishes the document
//! (a live pool, a pool deleted after it published one, a pool id the account holds none
//! under), where the URL points (a provider this emulator serves, a provider outside it, a
//! well-known document no provider here publishes), whether the request carries an authorizer
//! at all, and WHICH operation writes the configuration.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore;

/// The Region every request of this suite is signed for, and so the Region the pools and the
/// resources live in.
const REGION: &str = "us-west-2";

/// A role ARN inside `RoleArn`'s pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`. No
/// IAM role is recorded under it, so nothing is known about it and the role gate refuses
/// nothing: what each row turns on is the discovery URL alone.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AgentCoreRole";

/// The path under an issuer its OpenID Connect discovery document is published at, which is
/// the document `discoveryUrl` locates (`^[^\s?#]+/\.well-known/(openid-configuration|\
/// oauth-authorization-server)(/[^\s?#]+)?$`).
const OPENID_CONFIGURATION: &str = ".well-known/openid-configuration";

/// The fixed text the refusal opens with — the identity component, the status it answered
/// with, and the label the attempt's own id follows.
const REFUSAL_PREFIX: &str = "Failed to fetch discovery document (Service: \
                              AgentCredentialProvider, Status Code: 400, Request ID: ";

/// The fixed text it closes with: the attempt count follows the label, and a `400` is not
/// retried, so one attempt was made.
const REFUSAL_SUFFIX: &str = ") (SDK Attempt Count: 1)";

/// The member path a refusal names: the configuration member, the union's one variant and the
/// URL's own member.
const DISCOVERY_URL_PATH: &str = "authorizerConfiguration.customJWTAuthorizer.discoveryUrl";

/// How long a resource is given to reach the settled status the clock owes it before a case
/// that waits on one gives up — generous, because what is asserted is the CONDITION and never
/// how fast the host runs.
const SETTLE_DEADLINE: ::std::time::Duration = ::std::time::Duration::from_secs(120);

/// How long one look is followed by the next while waiting for that condition.
const SETTLE_POLL: ::std::time::Duration = ::std::time::Duration::from_millis(50);

/// What one request answered.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    fn of(response: ::http::Response<Bytes>) -> Self {
        let status = response.status().as_u16();
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Self { status, body }
    }

    /// The error code `restJson1` and `awsJson1_1` both put in `__type`.
    fn error_code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or("<no __type>")
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string()
    }

    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The access key id every call of this suite is signed with: the account's own published
/// credential, which no IAM store holds a record for — the account owner, whose calls on its
/// own resources each endpoint's access decision allows.
const ACCOUNT_KEY_ID: &str = "AKIDEXAMPLE";

/// This emulator: the AgentCore control plane and the user pools service — the owner of the
/// providers a discovery URL names — over ONE shared engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        // The registry plane is entitled: an account holds the AgentCore Registry
        // entitlement, granted out of band, or every registry call is refused before a
        // handler runs. One row below writes an authorizer onto a registry, so the account
        // holds it here.
        assert!(
            agentcore::state::grant_registry_entitlement(&*engine),
            "setup: the shared engine must carry this service's store"
        );
        let mut router = MultiServiceRouter::default();
        router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice
                ::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// A credential scope naming `signing_name`, which is what routes a call to that service
    /// and says which Region it belongs to. The signature itself is not verified here.
    fn authorization(signing_name: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY_ID}/20260101/{REGION}/{signing_name}/\
             aws4_request, SignedHeaders=host, Signature=not-verified"
        )
    }

    /// One `restJson1` request to the control plane.
    async fn call(&self, method: &str, uri: &str, body: Option<&Value>) -> Answer {
        let payload = body.map_or_else(Bytes::new, |value| {
            Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
        });
        let mut request = ::http::Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", Self::authorization("bedrock-agentcore"))
            .header("host", "bedrock-agentcore-control.amazonaws.com");
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let request = request.body(payload).expect("a well-formed request");
        Answer::of(self.router.dispatch(request).await)
    }

    /// One `awsJson1_1` call to the user pools service, at the endpoint host a client of that
    /// service addresses in this Region.
    async fn cognito(&self, operation: &str, body: &Value) -> Answer {
        let host = cognito_host();
        let request = ::http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}/"))
            .header("host", host.as_str())
            .header("content-type", "application/x-amz-json-1.1")
            .header(
                "x-amz-target",
                format!("AWSCognitoIdentityProviderService.{operation}"),
            )
            .header("authorization", Self::authorization("cognito-idp"))
            .body(Bytes::from(body.to_string().into_bytes()))
            .expect("a well-formed request");
        Answer::of(self.router.dispatch(request).await)
    }

    /// A user pool named `name`, as the user pools service minted it, with the discovery URL
    /// of its issuer.
    async fn create_user_pool(&self, name: &str) -> String {
        let created = self.cognito("CreateUserPool", &json!({"PoolName": name})).await;
        assert_eq!(
            created.status, 200,
            "setup: the user pools service must create {name:?}, got {} and body {}",
            created.status, created.body
        );
        created.body["UserPool"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("setup: expected a minted pool id, got {}", created.body))
            .to_string()
    }

    async fn delete_user_pool(&self, user_pool_id: &str) {
        let deleted = self
            .cognito("DeleteUserPool", &json!({"UserPoolId": user_pool_id}))
            .await;
        assert_eq!(
            deleted.status, 200,
            "setup: the user pools service must delete {user_pool_id:?}, got {} and body {}",
            deleted.status, deleted.body
        );
    }

    async fn create_runtime(&self, body: &Value) -> Answer {
        self.call("PUT", "/runtimes/", Some(body)).await
    }

    async fn get_runtime(&self, id: &str) -> Answer {
        self.call("GET", &format!("/runtimes/{id}/"), None).await
    }

    async fn list_runtimes(&self) -> Answer {
        self.call("POST", "/runtimes/", None).await
    }

    /// Look again until the resource at `uri` reports a settled `READY`, or a generous
    /// deadline passes: a create of this control plane owes the transition to the clock, and
    /// an update is served only from a settled status. The CONDITION is waited on, never a
    /// span of the wall clock.
    async fn settled(&self, case: &str, uri: &str) {
        let deadline = ::std::time::Instant::now() + SETTLE_DEADLINE;
        loop {
            let read = self.call("GET", uri, None).await;
            if read.body["status"] == json!("READY") {
                return;
            }
            assert!(
                ::std::time::Instant::now() < deadline,
                "case {case:?}: {uri} never settled READY, last read {} and body {}",
                read.status,
                read.body
            );
            ::tokio::time::sleep(SETTLE_POLL).await;
        }
    }
}

/// The endpoint host a client of the user pools service addresses in [`REGION`], which is the
/// host a pool's issuer — and so its discovery URL — names.
fn cognito_host() -> String {
    format!("cognito-idp.{REGION}.amazonaws.com")
}

/// Where the pool `user_pool_id` publishes its OpenID Connect discovery document: its issuer
/// followed by the well-known path.
fn discovery_url(user_pool_id: &str) -> String {
    format!("https://{}/{user_pool_id}/{OPENID_CONFIGURATION}", cognito_host())
}

/// The `authorizerConfiguration` a request carries for `url`.
fn jwt_authorizer(url: &str) -> Value {
    json!({"customJWTAuthorizer": {"discoveryUrl": url, "allowedClients": ["agentcore-client"]}})
}

/// A container artifact whose URI satisfies `RuntimeContainerUri`'s pattern.
fn container_artifact() -> Value {
    json!({"containerConfiguration": {"containerUri": "public.ecr.aws/agentcore/demo:v1"}})
}

/// A `CreateAgentRuntime` body for `name`, with the authorizer configuration `authorizer`.
fn runtime_body(name: &str, authorizer: Option<&Value>) -> Value {
    let mut body = json!({
        "agentRuntimeName": name,
        "agentRuntimeArtifact": container_artifact(),
        "roleArn": ROLE_ARN,
    });
    if let Some(authorizer) = authorizer {
        body["authorizerConfiguration"] = authorizer.clone();
    }
    body
}

/// Assert `answer` is the refusal of an authorizer whose discovery document could not be
/// fetched, and answer the attempt id it reported.
fn assert_refused(case: &str, answer: &Answer, member_path: &str) -> String {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400 for a discovery document that is not published, got \
         {} and body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        "ValidationException",
        "case {case:?}: expected the modelled ValidationException, got body {}",
        answer.body
    );
    let message = answer.message();
    let request_id = message
        .strip_prefix(REFUSAL_PREFIX)
        .and_then(|rest| rest.strip_suffix(REFUSAL_SUFFIX))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the identity component's sentence, got {message:?}"
            )
        })
        .to_string();
    let groups: Vec<usize> = request_id.split('-').map(str::len).collect();
    assert_eq!(
        groups,
        vec![8, 4, 4, 4, 12],
        "case {case:?}: expected a UUID request id, got {request_id:?}"
    );
    assert_eq!(
        answer.body["fieldList"][0]["name"],
        json!(member_path),
        "case {case:?}: the refusal must name the member that failed, got body {}",
        answer.body
    );
    assert_eq!(
        answer.body["reason"],
        json!("FieldValidationFailed"),
        "case {case:?}: a member of the request failed validation, got body {}",
        answer.body
    );
    request_id
}

/// Whether the provider a row's URL names publishes the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Published {
    /// The document was served, or nothing answered about it at all — either way the write
    /// goes ahead.
    Resolved,
    /// The provider answered that it publishes no document there.
    Refused,
}

/// `CreateAgentRuntime` resolves the discovery URL of the inbound authorizer it would store:
/// a provider that publishes the document yields a runtime that reads back with that
/// configuration, and one that answers it publishes none is refused with no runtime recorded.
#[tokio::test]
async fn create_agent_runtime_resolves_its_authorizers_discovery_url() {
    let emulator = Emulator::new();
    let live = emulator.create_user_pool("agentcore-live").await;
    let deleted = emulator.create_user_pool("agentcore-deleted").await;
    // The document this pool published is gone with the pool, so the URL that resolved a
    // moment ago resolves nothing now: nothing is cached.
    emulator.delete_user_pool(&deleted).await;

    // (case, the authorizer the request carries, what the provider answered)
    let rows: Vec<(&str, Option<Value>, Published)> = vec![
        (
            "a pool that publishes its discovery document",
            Some(jwt_authorizer(&discovery_url(&live))),
            Published::Resolved,
        ),
        (
            "a pool deleted after it published one",
            Some(jwt_authorizer(&discovery_url(&deleted))),
            Published::Refused,
        ),
        (
            "a pool id the account holds no pool under",
            Some(jwt_authorizer(&discovery_url("us-west-2_absentPool1"))),
            Published::Refused,
        ),
        (
            // Nothing in this emulator serves that host, so nothing is known about the
            // provider and nothing is assumed about it.
            "a provider outside this emulator",
            Some(jwt_authorizer(&format!(
                "https://idp.example.test/{OPENID_CONFIGURATION}"
            ))),
            Published::Resolved,
        ),
        (
            // Amazon Cognito publishes a pool's OpenID Connect configuration and nothing
            // under the authorization-server metadata path, so the pool's own endpoint
            // answers that it publishes no document there.
            "an authorization-server metadata URL of a live pool",
            Some(jwt_authorizer(&format!(
                "https://{}/{live}/.well-known/oauth-authorization-server",
                cognito_host()
            ))),
            Published::Refused,
        ),
        ("no authorizer configuration at all", None, Published::Resolved),
    ];

    let mut served = 0_usize;
    let mut attempt_ids: Vec<String> = Vec::new();
    for (index, (case, authorizer, published)) in rows.iter().enumerate() {
        let name = format!("jwt_runtime_{index}");
        let created = emulator
            .create_runtime(&runtime_body(&name, authorizer.as_ref()))
            .await;

        if *published == Published::Resolved {
            served += 1;
            assert_eq!(
                created.status, 202,
                "case {case:?}: expected HTTP 202 from CreateAgentRuntime, got {} and body {}",
                created.status, created.body
            );
            // The round trip: the configuration the create resolved is the one the stored
            // runtime reports.
            let id = created.body["agentRuntimeId"].as_str().unwrap_or_default();
            let read = emulator.get_runtime(id).await;
            assert_eq!(
                read.body["authorizerConfiguration"],
                authorizer.clone().unwrap_or(Value::Null),
                "case {case:?}: GetAgentRuntime must report the configuration the create \
                 stored, got {} and body {}",
                read.status,
                read.body
            );
            continue;
        }

        attempt_ids.push(assert_refused(case, &created, DISCOVERY_URL_PATH));
        // Refused BEFORE anything is recorded: the name is not listed, so a client cannot
        // see a runtime it would believe can authorize a caller.
        let listed = emulator.list_runtimes().await;
        assert_eq!(
            listed.body["agentRuntimes"]
                .as_array()
                .map(Vec::len)
                .unwrap_or_default(),
            served,
            "case {case:?}: only the served creates may have persisted, got {} and body {}",
            listed.status,
            listed.body
        );
    }

    // Each refusal reports the attempt that answered it, so two refusals are two attempts.
    attempt_ids.sort();
    let minted = attempt_ids.len();
    attempt_ids.dedup();
    assert_eq!(
        attempt_ids.len(),
        minted,
        "every refusal reports its own attempt id, got {attempt_ids:?}"
    );
}

/// The same rule on the OTHER operations of this service that write an inbound authorizer: a
/// provider that publishes the document is written, and one that answers it publishes none is
/// refused, whichever resource family the configuration belongs to.
#[tokio::test]
async fn every_writer_of_an_inbound_authorizer_resolves_its_discovery_url() {
    let emulator = Emulator::new();
    let live = emulator.create_user_pool("writers-live").await;
    let gone = emulator.create_user_pool("writers-gone").await;
    emulator.delete_user_pool(&gone).await;
    let resolved = discovery_url(&live);
    let unresolved = discovery_url(&gone);

    // The runtime the update rows change, created with a URL that resolves.
    let created = emulator
        .create_runtime(&runtime_body(
            "update_subject",
            Some(&jwt_authorizer(&resolved)),
        ))
        .await;
    assert_eq!(
        created.status, 202,
        "setup: the runtime an update changes must be created, got {} and body {}",
        created.status, created.body
    );
    let runtime_id = created.body["agentRuntimeId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: expected a minted agentRuntimeId, got {}", created.body))
        .to_string();

    // (case, method, uri, a body carrying `{url}` where the row's discovery URL goes, the
    // status a served request answers with)
    let rows: Vec<(&str, &str, String, Value, u16)> = vec![
        (
            "UpdateAgentRuntime",
            "PUT",
            format!("/runtimes/{runtime_id}/"),
            json!({
                "agentRuntimeArtifact": container_artifact(),
                "roleArn": ROLE_ARN,
            }),
            202,
        ),
        (
            "CreateGateway",
            "POST",
            "/gateways/".to_string(),
            json!({
                "name": "jwtGateway",
                "roleArn": ROLE_ARN,
                "authorizerType": "CUSTOM_JWT",
            }),
            202,
        ),
        (
            "CreateRegistry",
            "POST",
            "/registries".to_string(),
            json!({"name": "jwt_registry", "authorizerType": "CUSTOM_JWT"}),
            202,
        ),
        (
            "CreatePaymentManager",
            "POST",
            "/payments/managers".to_string(),
            json!({
                "name": "jwtPaymentManager",
                "roleArn": ROLE_ARN,
                "authorizerType": "CUSTOM_JWT",
            }),
            202,
        ),
        (
            "CreateHarness",
            "POST",
            "/harnesses".to_string(),
            json!({
                "harnessName": "jwt_harness",
                "executionRoleArn": ROLE_ARN,
                "model": {"bedrockModelConfig": {"modelId": "amazon.nova-pro-v1:0"}},
            }),
            201,
        ),
    ];

    for (operation, method, uri, body, served_status) in rows {
        // The provider that publishes the document: the write is served.
        let mut request = body.clone();
        request["authorizerConfiguration"] = jwt_authorizer(&resolved);
        let answer = emulator.call(method, &uri, Some(&request)).await;
        assert_eq!(
            answer.status, served_status,
            "case {operation:?} with a provider that publishes the document: expected HTTP \
             {served_status}, got {} and body {}",
            answer.status, answer.body
        );

        // The provider that answers it publishes none: the write is refused, in the same
        // sentence against the same member.
        let mut request = body;
        request["authorizerConfiguration"] = jwt_authorizer(&unresolved);
        // A name a served write already took would be a conflict rather than this refusal,
        // so each half of the row writes under its own name.
        for member in ["name", "harnessName"] {
            if let Some(Value::String(name)) = request.get(member).cloned() {
                request[member] = json!(format!("{name}2"));
            }
        }
        let answer = emulator.call(method, &uri, Some(&request)).await;
        assert_refused(
            &format!("{operation} with a provider that publishes no document"),
            &answer,
            DISCOVERY_URL_PATH,
        );
    }
}

/// `UpdateHarness` carries the authorizer in the PATCH wrapper, so its refusal names the
/// member the request really carried the URL in.
#[tokio::test]
async fn the_patch_wrapper_is_named_as_the_request_carried_it() {
    let emulator = Emulator::new();
    let gone = emulator.create_user_pool("wrapper-gone").await;
    emulator.delete_user_pool(&gone).await;

    let created = emulator
        .call(
            "POST",
            "/harnesses",
            Some(&json!({
                "harnessName": "wrapper_harness",
                "executionRoleArn": ROLE_ARN,
                "model": {"bedrockModelConfig": {"modelId": "amazon.nova-pro-v1:0"}},
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "setup: the harness an update changes must be created, got {} and body {}",
        created.status, created.body
    );
    let harness_id = created.body["harness"]["harnessId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: expected a minted harnessId, got {}", created.body))
        .to_string();

    let answer = emulator
        .call(
            "PATCH",
            &format!("/harnesses/{harness_id}"),
            Some(&json!({
                "authorizerConfiguration": {
                    "optionalValue": jwt_authorizer(&discovery_url(&gone)),
                },
            })),
        )
        .await;
    assert_refused(
        "UpdateHarness with a provider that publishes no document",
        &answer,
        "authorizerConfiguration.optionalValue.customJWTAuthorizer.discoveryUrl",
    );
}

/// The updates that are served only from a settled status — `UpdateGateway` and
/// `UpdatePaymentManager` — resolve the discovery URL too, and the resource the PATH addresses
/// is still resolved FIRST: an identifier naming nothing is the modelled 404 even when the body
/// carries a URL that would be refused.
#[tokio::test]
async fn the_settled_updates_resolve_their_discovery_url_after_the_path_resource() {
    let emulator = Emulator::new();
    let live = emulator.create_user_pool("settled-live").await;
    let gone = emulator.create_user_pool("settled-gone").await;
    emulator.delete_user_pool(&gone).await;
    let resolved = discovery_url(&live);
    let unresolved = discovery_url(&gone);

    // Both resources are created with a URL that resolves, so each update below turns on the
    // URL it carries and on nothing else.
    let gateway = emulator
        .call(
            "POST",
            "/gateways/",
            Some(&json!({
                "name": "settledGateway",
                "roleArn": ROLE_ARN,
                "authorizerType": "CUSTOM_JWT",
                "authorizerConfiguration": jwt_authorizer(&resolved),
            })),
        )
        .await;
    assert_eq!(
        gateway.status, 202,
        "setup: the gateway an update changes must be created, got {} and body {}",
        gateway.status, gateway.body
    );
    let gateway_id = gateway.body["gatewayId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: expected a minted gatewayId, got {}", gateway.body))
        .to_string();
    let manager = emulator
        .call(
            "POST",
            "/payments/managers",
            Some(&json!({
                "name": "settledManager",
                "roleArn": ROLE_ARN,
                "authorizerType": "CUSTOM_JWT",
                "authorizerConfiguration": jwt_authorizer(&resolved),
            })),
        )
        .await;
    assert_eq!(
        manager.status, 202,
        "setup: the payment manager an update changes must be created, got {} and body {}",
        manager.status, manager.body
    );
    let manager_id = manager.body["paymentManagerId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("setup: expected a minted paymentManagerId, got {}", manager.body)
        })
        .to_string();

    // Both creates owe the clock their transition, and each update is served only once it is
    // made: the condition is waited on, never a span of the wall clock.
    let gateway_uri = format!("/gateways/{gateway_id}/");
    let manager_uri = format!("/payments/managers/{manager_id}");
    emulator.settled("the gateway an update changes", &gateway_uri).await;
    emulator.settled("the manager an update changes", &manager_uri).await;

    // (operation, method, the uri of the resource, the uri of an identifier naming nothing,
    //  the body beside the authorizer, the status a served update answers with)
    let rows: Vec<(&str, &str, String, String, Value, u16)> = vec![
        (
            "UpdateGateway",
            "PUT",
            gateway_uri.clone(),
            "/gateways/absentgateway-0123456789/".to_string(),
            json!({
                "name": "settledGateway",
                "roleArn": ROLE_ARN,
                "authorizerType": "CUSTOM_JWT",
            }),
            202,
        ),
        (
            "UpdatePaymentManager",
            "PATCH",
            manager_uri.clone(),
            "/payments/managers/absentmanager-0123456789".to_string(),
            json!({"authorizerType": "CUSTOM_JWT"}),
            202,
        ),
    ];

    for (operation, method, uri, absent_uri, body, served_status) in rows {
        // The resource the path addresses is resolved first: an identifier naming nothing is
        // the modelled 404, whatever the body carries.
        let mut request = body.clone();
        request["authorizerConfiguration"] = jwt_authorizer(&unresolved);
        let absent = emulator.call(method, &absent_uri, Some(&request)).await;
        assert_eq!(
            absent.status, 404,
            "case {operation:?} against an identifier naming nothing: expected the modelled \
             404, got {} and body {}",
            absent.status, absent.body
        );
        assert_eq!(
            absent.error_code(),
            "ResourceNotFoundException",
            "case {operation:?} against an identifier naming nothing: expected the modelled \
             not-found error, got body {}",
            absent.body
        );

        // The stored resource with a provider that publishes no document: refused, and the
        // resource keeps the configuration it already carries.
        let refused = emulator.call(method, &uri, Some(&request)).await;
        assert_refused(
            &format!("{operation} with a provider that publishes no document"),
            &refused,
            DISCOVERY_URL_PATH,
        );
        let read = emulator.call("GET", &uri, None).await;
        assert_eq!(
            read.body["authorizerConfiguration"],
            jwt_authorizer(&resolved),
            "case {operation:?}: a refused update must change nothing, got {} and body {}",
            read.status,
            read.body
        );

        // And with a provider that publishes it: served.
        let mut request = body;
        request["authorizerConfiguration"] = jwt_authorizer(&resolved);
        let served = emulator.call(method, &uri, Some(&request)).await;
        assert_eq!(
            served.status, served_status,
            "case {operation:?} with a provider that publishes the document: expected HTTP \
             {served_status}, got {} and body {}",
            served.status, served.body
        );
    }
}
