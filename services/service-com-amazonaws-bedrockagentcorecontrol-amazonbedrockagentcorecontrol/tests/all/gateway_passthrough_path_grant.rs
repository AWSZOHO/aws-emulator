// SPDX-License-Identifier: CC0-1.0

//! A gateway HTTP PASSTHROUGH target in front of an IAM-authorized API Gateway REST stage:
//! which paths a request through the gateway reaches, decided by the gateway role's own
//! `execute-api:Invoke` grant, and read again after the grant is widened.
//!
//! THE RULE UNDER TEST, one level above the recorded call:
//!
//! > A request on a `READY` PASSTHROUGH target's own path — at any address a client composes
//! > that path at, from the `gatewayUrl` the gateway published — is forwarded to that
//! > target's `endpoint` as a session of the GATEWAY'S role, so WHICH paths it reaches is
//! > the called endpoint's own authorization decision, taken against the role's
//! > identity-based policies AS THEY STAND AT THAT CALL — and whatever that endpoint
//! > answers, success or refusal, is relayed to the caller unchanged.
//!
//! The rows differ along what the rule generalises over: the path at the target (one the
//! role's grant names and one it does not), the join the caller made to address it (the
//! endpoint's own address, the path composed onto the published URL as held, and the path
//! composed onto that URL's ORIGIN, which is where AWS publishes a gateway's targets), and
//! the state of the role's document at the instant of the call (the narrow grant, then the
//! widened one).
//!
//! Everything is written through each service's OWN control plane — the api and its stage
//! through API Gateway, the role and its inline document through IAM, the gateway and its
//! target through this service — and every assertion is made over the wire of the URL
//! `CreateGateway` published, so what is checked is what a client of that gateway sees.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

use crate::gateway_mcp_endpoint::{mcp_message, split_url};

/// The Region every request here is signed for.
const REGION: &str = "us-west-2";

/// The stage the api behind the target is deployed to.
const STAGE: &str = "v1";

/// The two resource paths of that stage: the one the gateway role is granted at first, and
/// the one it is not.
const GRANTED_PATH: &str = "/lobby";
/// See [`GRANTED_PATH`].
const UNGRANTED_PATH: &str = "/vault";

/// The target the gateway publishes the stage behind.
const TARGET: &str = "rooms";

/// The name of the inline document the gateway role carries, replaced in place when the
/// grant is widened.
const POLICY_NAME: &str = "gateway-invoke";

/// The IAM action an invoke of a deployed method asks for.
const INVOKE_ACTION: &str = "execute-api:Invoke";

/// The clause IAM opens an authorization failure with, and the one it closes with when
/// nothing in the caller's own documents allowed the call.
const NOT_AUTHORIZED_CLAUSE: &str = "is not authorized to perform: execute-api:Invoke on resource:";
const IMPLICIT_DENY_CLAUSE: &str =
    "because no identity-based policy allows the execute-api:Invoke action";

/// How long a poll loop keeps looking for a clock-owed transition before giving up.
/// Generous on purpose: the loop waits for the CONDITION, and the span this service gives
/// the gateway family is far shorter than this, on any host.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop pauses between looks.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// The terminal status the clock owes a freshly created gateway and target.
const READY: &str = "READY";

/// The address this emulator is served at for the rows below, which is what every URL it
/// publishes names — the form a client on this machine can dial, and so the form a real
/// `gatewayUrl` carries.
const SERVED_AT: &str = "https://127.0.0.1:9297";

/// The emulator the rows run against: this service's control plane and gateway endpoint,
/// API Gateway and IAM beside it on the one shared engine.
struct Emulator {
    router: MultiServiceRouter,
    /// The credential every request is SIGNED with once this emulator verifies signatures,
    /// as `(access key id, secret)`; `None` while it verifies none.
    vended: Option<(String, String)>,
}

/// One answer off the wire.
struct Answer {
    status: u16,
    body: Value,
    text: String,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        // `default()` registers no authenticator: the suite exercises routing, the handlers
        // and the authorization decisions rather than this process's SigV4 keys.
        let mut router = MultiServiceRouter::default();
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_apigateway_backplanecontrolservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        // The address a served emulator publishes in the URLs it hands out, so the
        // `gatewayUrl` the rows drive is the one a client of a served emulator holds.
        router.set_url_base(EndpointUrl::parse(SERVED_AT).expect("a served endpoint"));
        Self {
            router,
            vended: None,
        }
    }

    /// Turn this emulator's own request authentication ON, as a served emulator runs: every
    /// request after this carries a real signature over the credential the emulator vends,
    /// and one whose signature does not verify never reaches a handler.
    fn verifying_signatures(&mut self) {
        self.router.set_request_authentication(true);
        let vended = self
            .router
            .vended_credentials()
            .into_iter()
            .find_map(|credential| match credential {
                ::emulator_server::VendedCredentials::AwsAccessKey {
                    access_key_id,
                    secret_access_key,
                } => Some((access_key_id, secret_access_key)),
                _ => None,
            })
            .expect("an emulator that verifies signatures vends a credential");
        self.vended = Some(vended);
    }

    /// A SigV4 credential scope for `signing_name`, which is what the router routes on.
    fn authorization(signing_name: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/{signing_name}/\
             aws4_request, SignedHeaders=host, Signature=not-verified"
        )
    }

    /// One request through the router.
    async fn dispatch(
        &self,
        method: &str,
        host: &str,
        uri: &str,
        signing_name: &str,
        body: Option<&Value>,
    ) -> Answer {
        let payload = body.map(|value| value.to_string().into_bytes()).unwrap_or_default();
        let mut builder = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", host);
        if body.is_some() {
            builder = builder.header("content-type", "application/json");
        }
        let request = match &self.vended {
            // Nothing verifies a signature here, so the header states only the credential
            // SCOPE, which is what the router routes on.
            None => builder
                .header("authorization", Self::authorization(signing_name))
                .body(Bytes::from(payload))
                .expect("a well-formed request"),
            Some((access_key_id, secret)) => {
                let mut signed: http::Request<Vec<u8>> =
                    builder.body(payload).expect("a well-formed request");
                ::service_common::in_process_sigv4::sign_in_process_request_as(
                    &mut signed,
                    signing_name,
                    REGION,
                    access_key_id,
                    secret,
                )
                .await
                .expect("the request signs");
                let (parts, body) = signed.into_parts();
                http::Request::from_parts(parts, Bytes::from(body))
            }
        };
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(response.body()).to_string();
        Answer {
            status,
            body: mcp_message(response.body()),
            text,
        }
    }

    /// One API Gateway control-plane call, which must answer `expected`.
    async fn api(
        &self,
        what: &str,
        method: &str,
        uri: &str,
        body: Option<&Value>,
        expected: u16,
    ) -> Value {
        let answer = self
            .dispatch(
                method,
                &format!("apigateway.{REGION}.amazonaws.com"),
                uri,
                "apigateway",
                body,
            )
            .await;
        assert_eq!(
            answer.status, expected,
            "setup {what}: expected HTTP {expected}, got {} with {}",
            answer.status, answer.body
        );
        answer.body
    }

    /// One AWS IAM call over its `awsQuery` wire, which a served call answers 200.
    async fn iam(&self, what: &str, form: String) {
        let host = "iam.amazonaws.com";
        let mut request: http::Request<Vec<u8>> = http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}/"))
            .header("host", host)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(form.into_bytes())
            .expect("a well-formed request");
        match &self.vended {
            None => {
                let value = Self::authorization("iam");
                request.headers_mut().insert(
                    "authorization",
                    ::http::HeaderValue::from_str(&value).expect("a header value"),
                );
            }
            Some((access_key_id, secret)) => {
                ::service_common::in_process_sigv4::sign_in_process_request_as(
                    &mut request,
                    "iam",
                    REGION,
                    access_key_id,
                    secret,
                )
                .await
                .expect("the request signs");
            }
        }
        let (parts, body) = request.into_parts();
        let answer = self
            .router
            .dispatch(http::Request::from_parts(parts, Bytes::from(body)))
            .await;
        assert_eq!(
            answer.status().as_u16(),
            200,
            "setup {what}: expected HTTP 200 from IAM, got {} with {:?}",
            answer.status(),
            String::from_utf8_lossy(answer.body())
        );
    }

    /// One AgentCore control-plane call.
    async fn control(&self, method: &str, uri: &str, body: Option<&Value>) -> Answer {
        self.dispatch(
            method,
            &format!("bedrock-agentcore-control.{REGION}.amazonaws.com"),
            uri,
            "bedrock-agentcore",
            body,
        )
        .await
    }

    /// One signed request to a path the gateway at `url` publishes, driven the way a client
    /// holding that URL drives it: the URL's own host, the path under it.
    async fn gateway(&self, case: &str, url: &str, method: &str, body: Option<&Value>) -> Answer {
        let (host, path) = split_url(case, url);
        self.dispatch(method, &host, &path, "bedrock-agentcore", body)
            .await
    }

    /// The same request with a signature NOTHING computed — the guard that shows this
    /// emulator really is verifying what it is handed.
    async fn unverifiable_gateway(&self, case: &str, url: &str) -> Answer {
        let (host, path) = split_url(case, url);
        let request = http::Request::builder()
            .method("POST")
            .uri(path)
            .header("host", host)
            .header("content-type", "application/json")
            .header("authorization", Self::authorization("bedrock-agentcore"))
            .body(Bytes::from_static(b"{}"))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(response.body()).to_string();
        Answer {
            status,
            body: mcp_message(response.body()),
            text,
        }
    }

    /// Stand up the api the target forwards to: one `POST` method per path of
    /// [`GRANTED_PATH`] and [`UNGRANTED_PATH`], each `AWS_IAM`-authorized behind a `MOCK`
    /// integration answering the leaf it serves, deployed to [`STAGE`]. Answers the api's id.
    async fn given_rest_api(&self, name: &str) -> String {
        let api = self
            .api(
                "CreateRestApi",
                "POST",
                "/restapis",
                Some(&json!({"name": name, "endpointConfiguration": {"types": ["REGIONAL"]}})),
                201,
            )
            .await;
        let api_id = string_of("CreateRestApi", &api, "id");
        let root = string_of("CreateRestApi", &api, "rootResourceId");
        for path in [GRANTED_PATH, UNGRANTED_PATH] {
            let leaf = path.trim_start_matches('/');
            let created = self
                .api(
                    "CreateResource",
                    "POST",
                    &format!("/restapis/{api_id}/resources/{root}"),
                    Some(&json!({"pathPart": leaf})),
                    201,
                )
                .await;
            let resource_id = string_of("CreateResource", &created, "id");
            let route = format!("/restapis/{api_id}/resources/{resource_id}/methods/POST");
            self.api(
                "PutMethod",
                "PUT",
                &route,
                Some(&json!({"authorizationType": "AWS_IAM"})),
                201,
            )
            .await;
            self.api(
                "PutIntegration",
                "PUT",
                &format!("{route}/integration"),
                Some(&json!({"type": "MOCK"})),
                201,
            )
            .await;
            self.api(
                "PutMethodResponse",
                "PUT",
                &format!("{route}/responses/200"),
                Some(&json!({})),
                201,
            )
            .await;
            self.api(
                "PutIntegrationResponse",
                "PUT",
                &format!("{route}/integration/responses/200"),
                Some(&json!({
                    "responseTemplates": {"application/json": served_body(leaf).to_string()},
                })),
                201,
            )
            .await;
        }
        self.api(
            "CreateDeployment",
            "POST",
            &format!("/restapis/{api_id}/deployments"),
            Some(&json!({"stageName": STAGE})),
            201,
        )
        .await;
        api_id
    }

    /// Create the role `name`, trusted by this service's own principal, and answer its ARN.
    async fn given_role(&self, name: &str) -> String {
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": {"Service": "bedrock-agentcore.amazonaws.com"},
                "Action": "sts:AssumeRole",
            }],
        })
        .to_string();
        self.iam(
            &format!("CreateRole({name:?})"),
            format!(
                "Action=CreateRole&Version=2010-05-08&RoleName={}&Path=%2F\
                 &AssumeRolePolicyDocument={}",
                form_encoded(name),
                form_encoded(&trust)
            ),
        )
        .await;
        format!("arn:aws:iam::{}:role/{name}", ::engine::emulator_account_id())
    }

    /// Put the role's inline document, allowing [`INVOKE_ACTION`] on `resources` and nothing
    /// else. Called again to WIDEN the grant, which replaces the document in place.
    async fn granting(&self, role: &str, resources: &[String]) {
        let document = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": INVOKE_ACTION,
                "Resource": resources,
            }],
        })
        .to_string();
        self.iam(
            &format!("PutRolePolicy({role:?})"),
            format!(
                "Action=PutRolePolicy&Version=2010-05-08&RoleName={}&PolicyName={}\
                 &PolicyDocument={}",
                form_encoded(role),
                form_encoded(POLICY_NAME),
                form_encoded(&document)
            ),
        )
        .await;
    }

    /// Create an `MCP` gateway whose role is `role_arn` and whose inbound authorizer is
    /// `AWS_IAM`, and answer its `(id, url)`.
    async fn given_gateway(&self, name: &str, role_arn: &str) -> (String, String) {
        let answer = self
            .control(
                "POST",
                "/gateways/",
                Some(&json!({
                    "name": name,
                    "roleArn": role_arn,
                    "protocolType": "MCP",
                    "authorizerType": "AWS_IAM",
                })),
            )
            .await;
        assert_eq!(
            answer.status, 202,
            "setup CreateGateway: expected HTTP 202, got {} with {}",
            answer.status, answer.body
        );
        let gateway_id = string_of("CreateGateway", &answer.body, "gatewayId");
        self.settled(&format!("/gateways/{gateway_id}/")).await;
        (
            gateway_id,
            string_of("CreateGateway", &answer.body, "gatewayUrl"),
        )
    }

    /// Create the passthrough target named `name` on `gateway_id`, forwarding to `endpoint`
    /// and signing outbound as the gateway's role for `execute-api`.
    async fn given_passthrough_target(
        &self,
        gateway_id: &str,
        name: &str,
        endpoint: &str,
        protocol_type: &str,
    ) {
        let answer = self
            .control(
                "POST",
                &format!("/gateways/{gateway_id}/targets/"),
                Some(&json!({
                    "name": name,
                    "targetConfiguration": {"http": {"passthrough": {
                        "endpoint": endpoint,
                        "protocolType": protocol_type,
                    }}},
                    "credentialProviderConfigurations": [{
                        "credentialProviderType": "GATEWAY_IAM_ROLE",
                        "credentialProvider": {"iamCredentialProvider": {
                            "service": "execute-api",
                            "region": REGION,
                        }},
                    }],
                })),
            )
            .await;
        assert_eq!(
            answer.status, 202,
            "setup CreateGatewayTarget {name:?}: expected HTTP 202, got {} with {}",
            answer.status, answer.body
        );
        let target_id = string_of("CreateGatewayTarget", &answer.body, "targetId");
        self.settled(&format!("/gateways/{gateway_id}/targets/{target_id}/"))
            .await;
    }

    /// Read a resource again until it reports `READY`: the transition is the clock's, so the
    /// loop looks for the CONDITION rather than waiting a fixed time.
    async fn settled(&self, uri: &str) {
        let started = Instant::now();
        loop {
            let read = self.control("GET", uri, None).await;
            let status = read.body["status"].as_str().unwrap_or_default().to_string();
            if status == READY {
                return;
            }
            assert!(
                started.elapsed() <= POLL_DEADLINE,
                "setup {uri:?}: expected the clock-owed transition to {READY}, last read \
                 {status:?} ({})",
                read.body
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }
}

/// The body the `MOCK` integration of `leaf` answers, which is what proves a forwarded
/// request reached that method.
fn served_body(leaf: &str) -> Value {
    json!({"room": leaf})
}

/// Percent-encode `value` as a parameter of an `application/x-www-form-urlencoded` IAM query
/// body.
fn form_encoded(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// The ARN of the method `verb path` of the stage of `api_id`, which is what a grant for that
/// method names it by.
fn method_arn(api_id: &str, verb: &str, path: &str) -> String {
    format!(
        "arn:aws:execute-api:{REGION}:{}:{api_id}/{STAGE}/{verb}{path}",
        ::engine::emulator_account_id()
    )
}

/// The address AWS publishes the stage of `api_id` at, which is what a client configures a
/// passthrough target with: `{rest-api-id}.execute-api.{region}.amazonaws.com`.
fn stage_endpoint(api_id: &str) -> String {
    format!("https://{api_id}.execute-api.{REGION}.amazonaws.com/{STAGE}")
}

/// A required string member of a response body.
fn string_of(what: &str, body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| panic!("{what} must carry a non-empty {member:?}, got {body}"))
}

/// The three addresses a target's own path is reached at, for a gateway publishing `url` —
/// each of them a join a client holding that URL makes:
///
/// * the endpoint's own address with the target's name and the path at it under it;
/// * the same path composed onto the published URL AS HELD, which already carries the
///   gateway's transport path;
/// * the same path composed onto the ORIGIN of that URL, which is where AWS publishes a
///   gateway's targets and where this emulator's published URL carries no gateway.
fn target_urls(url: &str, target: &str, at_target: &str) -> Vec<(&'static str, String)> {
    let held = url.trim_end_matches('/');
    vec![
        (
            "the endpoint's own address",
            format!("{}/{target}{at_target}", held.trim_end_matches("/mcp")),
        ),
        (
            "the path composed onto the published URL",
            format!("{held}/{target}{at_target}"),
        ),
        (
            "the origin of the published URL",
            format!("{}/{target}{at_target}", origin_of(url)),
        ),
    ]
}

/// The ORIGIN of `url`: its scheme and authority, with no path at all — what a client joins
/// a resource's own path onto.
fn origin_of(url: &str) -> String {
    let (host, _path) = split_url("the published URL", url);
    format!("https://{host}")
}

/// RULE: which path a request through a passthrough target reaches is the called stage's own
/// authorization decision about the gateway's role, taken against that role's document as it
/// stands at the call — so widening the grant admits the path it names, with nothing else
/// changed.
#[tokio::test]
async fn a_passthrough_forward_is_decided_by_the_gateway_roles_grant_at_that_call() {
    let mut emulator = Emulator::new();
    let api_id = emulator.given_rest_api("passthrough-grant-api").await;
    let role = "PassthroughGrantGatewayRole";
    let role_arn = emulator.given_role(role).await;
    // The role may invoke the granted path of this stage and nothing else, so one forwarded
    // call is served and the other draws the stage's own refusal.
    emulator
        .granting(role, &[method_arn(&api_id, "POST", GRANTED_PATH)])
        .await;
    let (gateway_id, url) = emulator
        .given_gateway("passthroughgrantgateway", &role_arn)
        .await;
    emulator
        .given_passthrough_target(&gateway_id, TARGET, &stage_endpoint(&api_id), "CUSTOM")
        .await;
    // From here the emulator verifies every signature, as a served one does: the call the
    // caller makes carries a real one, and so must the call the GATEWAY makes on the
    // target's behalf.
    emulator.verifying_signatures();
    // The guard: with verification on, a request carrying a signature nothing computed is
    // refused before any handler runs, at EVERY address the target is reached at — so every
    // row below is answered to a call whose signature this emulator really checked, as it
    // checks the gateway's own outbound call.
    for (join, address) in target_urls(&url, TARGET, GRANTED_PATH) {
        let case = format!("a signature nothing computed, addressed by {join}");
        let forged = emulator.unverifiable_gateway(&case, &address).await;
        assert_eq!(
            forged.status, 403,
            "case {case:?}: expected this emulator to verify what it is handed, got {} with \
             {:?}",
            forged.status, forged.text
        );
    }

    // (case, the path at the target, the status the caller reads)
    let rows: Vec<(&str, &str, u16)> = vec![
        ("the path the role's grant names", GRANTED_PATH, 200),
        ("a path outside the role's grant", UNGRANTED_PATH, 403),
        // Forwarding changes nothing a later caller sees: the granted path is served again
        // after the refusal.
        ("the granted path after that refusal", GRANTED_PATH, 200),
    ];
    for (row, at_target, expected) in rows {
        for (join, address) in target_urls(&url, TARGET, at_target) {
            let case = format!("{row}, addressed by {join}");
            let answer = emulator
                .gateway(&case, &address, "POST", Some(&json!({"asked": row})))
                .await;
            assert_eq!(
                answer.status, expected,
                "case {case:?}: expected the stage's own HTTP {expected}, got {} with {:?}",
                answer.status, answer.text
            );
            match expected {
                200 => assert_eq!(
                    answer.body,
                    served_body(at_target.trim_start_matches('/')),
                    "case {case:?}: expected the integration's own body, got {:?}",
                    answer.text
                ),
                _ => assert_refused(&case, &answer, &method_arn(&api_id, "POST", at_target)),
            }
        }
    }

    // The grant is widened to name the second path too; the same request is then served.
    emulator
        .granting(
            role,
            &[
                method_arn(&api_id, "POST", GRANTED_PATH),
                method_arn(&api_id, "POST", UNGRANTED_PATH),
            ],
        )
        .await;
    for (join, address) in target_urls(&url, TARGET, UNGRANTED_PATH) {
        let case = format!("the widened grant, addressed by {join}");
        let widened = emulator
            .gateway(&case, &address, "POST", Some(&json!({"asked": "the widened grant"})))
            .await;
        assert_eq!(
            (widened.status, &widened.body),
            (200, &served_body(UNGRANTED_PATH.trim_start_matches('/'))),
            "case {case:?}: expected the stage to serve the path the grant now names, got {} \
             with {:?}",
            widened.status,
            widened.text
        );
    }

    // A first segment naming a target no gateway of this account publishes addresses nothing
    // this emulator serves, under every join.
    for (join, address) in target_urls(&url, "nosuchtarget", GRANTED_PATH) {
        let case = format!("a target no gateway publishes, addressed by {join}");
        let unknown = emulator.gateway(&case, &address, "POST", Some(&json!({}))).await;
        assert_eq!(
            unknown.status, 404,
            "case {case:?}: expected the not-found of an address nothing publishes, got {} \
             with {:?}",
            unknown.status, unknown.text
        );
    }

    // A target name a SECOND gateway publishes too makes the origin-composed address name
    // NEITHER gateway — it is the one address that carries no gateway — while each gateway's
    // own published path keeps serving it.
    let (second_id, second_url) = emulator
        .given_gateway("passthroughgrantgatewaytwo", &role_arn)
        .await;
    emulator
        .given_passthrough_target(&second_id, TARGET, &stage_endpoint(&api_id), "CUSTOM")
        .await;
    for (join, address) in target_urls(&url, TARGET, GRANTED_PATH) {
        let case = format!("a target name two gateways publish, addressed by {join}");
        let answer = emulator
            .gateway(&case, &address, "POST", Some(&json!({"asked": "two publishers"})))
            .await;
        let expected = match join {
            "the origin of the published URL" => 404,
            _ => 200,
        };
        assert_eq!(
            answer.status, expected,
            "case {case:?}: expected HTTP {expected}, got {} with {:?}",
            answer.status, answer.text
        );
    }
    let second = emulator
        .gateway(
            "the second gateway's own published path",
            &target_urls(&second_url, TARGET, GRANTED_PATH)[0].1,
            "POST",
            Some(&json!({"asked": "the second gateway"})),
        )
        .await;
    assert_eq!(
        (second.status, &second.body),
        (200, &served_body(GRANTED_PATH.trim_start_matches('/'))),
        "case \"the second gateway's own published path\": expected its own target to be \
         served, got {} with {:?}",
        second.status,
        second.text
    );
}

/// RULE: a target's NAME is the caller's and shadows nothing — the address read off a target
/// name is subordinate to every modelled route of this service, and a first segment the
/// SIBLING AgentCore plane publishes a resource family under is that plane's address space,
/// which a target name never takes over. Such a target is reached at the gateway's own
/// published path, which names the gateway itself.
#[tokio::test]
async fn a_target_name_shadows_no_modelled_route_and_no_sibling_resource_family() {
    let emulator = Emulator::new();
    let api_id = emulator.given_rest_api("passthrough-shadow-api").await;
    let role = "PassthroughShadowGatewayRole";
    let role_arn = emulator.given_role(role).await;
    emulator
        .granting(role, &[method_arn(&api_id, "POST", GRANTED_PATH)])
        .await;
    let (gateway_id, url) = emulator
        .given_gateway("passthroughshadowgateway", &role_arn)
        .await;
    // Two targets named after a resource family of each AgentCore endpoint: `gateways` is
    // the plane segment of THIS service's own gateway operations, `memories` one the sibling
    // data plane publishes.
    for name in ["gateways", "memories"] {
        emulator
            .given_passthrough_target(&gateway_id, name, &stage_endpoint(&api_id), "CUSTOM")
            .await;
    }

    // This service keeps serving its own operations, under the very segment a target is
    // named after.
    for (case, uri) in [
        ("GetGateway", format!("/gateways/{gateway_id}/")),
        ("ListGatewayTargets", format!("/gateways/{gateway_id}/targets/")),
    ] {
        let read = emulator.control("GET", &uri, None).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected the modelled operation to be served, got {} with {:?}",
            read.status, read.text
        );
    }

    // (case, the target, the join, the status the caller reads)
    //
    // The rows differ along which plane's family the target is named after and which address
    // the caller composed: a target is always reached at the gateway's OWN published path,
    // and the address read off the target name alone is the one the sibling plane's address
    // space keeps.
    let rows: Vec<(&str, &str, usize, u16)> = vec![
        ("this service's own segment, the endpoint's own address", "gateways", 0, 200),
        ("a sibling family, the endpoint's own address", "memories", 0, 200),
        ("a sibling family, the origin of the published URL", "memories", 2, 404),
    ];
    for (case, target, join, expected) in rows {
        let (_named, address) = &target_urls(&url, target, GRANTED_PATH)[join];
        let answer = emulator
            .gateway(case, address, "POST", Some(&json!({"asked": case})))
            .await;
        assert_eq!(
            answer.status, expected,
            "case {case:?}: expected HTTP {expected} at {address:?}, got {} with {:?}",
            answer.status, answer.text
        );
    }
}

/// What the stage's own refusal of an ungranted method looks like once it is relayed: HTTP
/// 403 carrying ONE member, the sentence IAM words an authorization failure in, naming the
/// assumed-role session that made the call and the method it addressed.
fn assert_refused(case: &str, answer: &Answer, method_arn: &str) {
    let members: Vec<&str> = answer
        .body
        .as_object()
        .map(|object| object.keys().map(String::as_str).collect())
        .unwrap_or_default();
    assert_eq!(
        members,
        vec!["Message"],
        "case {case:?}: expected a body carrying only the authorization sentence, got {:?}",
        answer.text
    );
    let message = answer.body["Message"].as_str().unwrap_or_default();
    assert!(
        message.starts_with("User: arn:aws:sts::") && message.contains(":assumed-role/"),
        "case {case:?}: expected the sentence to name the assumed-role session the gateway \
         called as, got {message:?}"
    );
    assert!(
        message.contains(NOT_AUTHORIZED_CLAUSE) && message.ends_with(IMPLICIT_DENY_CLAUSE),
        "case {case:?}: expected IAM's own authorization sentence, got {message:?}"
    );
    // The resource the sentence names is the method the request addressed, with the account
    // masked as the endpoint publishes it.
    let (prefix, account_and_resource) = method_arn
        .split_once(":aws:execute-api:")
        .expect("the method ARN is an execute-api ARN");
    let _ = prefix;
    let tail = account_and_resource
        .split_once(':')
        .and_then(|(_, rest)| rest.split_once(':'))
        .map(|(_, resource)| resource)
        .expect("the method ARN carries a Region, an account and a resource");
    assert!(
        message.contains(tail),
        "case {case:?}: expected the sentence to name the method {tail:?}, got {message:?}"
    );
}
