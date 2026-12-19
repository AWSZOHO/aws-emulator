// SPDX-License-Identifier: CC0-1.0

//! What a client reads OFF THE CONNECTION when an api's own RESOURCE POLICY refuses an invoke,
//! on an emulator that VERIFIES request signatures — the configuration a started process serves
//! in.
//!
//! THE RULE UNDER TEST: **a refusal the `execute-api` data plane takes because the api's own
//! resource policy withholds the grant is answered `403` with the IAM-shaped `Message` body AND
//! names the exception class it is the wire form of — `AccessDeniedException` — in the error-type
//! response field, whatever credential the request presented, whichever published address it
//! reached the stage at, and whether or not this emulator verifies signatures; an invoke the same
//! document ADMITS is served by the method's integration and names no class at all.**
//!
//! Why this suite, beside [`crate::served_refusal_on_a_socket`] (which reads the same field off a
//! socket with request authentication OFF, across several refusal classes): the class of THIS
//! refusal is decided by evaluating a document against a caller, and the only caller a request
//! that presents NOTHING can be is the anonymous one — the exact request an emulator that
//! verifies credentials could plausibly turn away before the api's records are read at all. So
//! the rows here turn verification ON before anything is created, build the api through SIGNED
//! control-plane calls as an SDK does, and then read the answer to an UNSIGNED invoke as it
//! arrives: the status line, every field of the head and the body's bytes, taken off a real
//! connection to this same emulator rather than from a dispatched response value.
//!
//! The rows span what the rule generalises over: WHAT the document states about the caller (a
//! grant naming only this account's own root principal, which states nothing about a request that
//! authenticates nobody; a grant naming every principal, which admits it), WHAT the request
//! presents (no credential at all, and a SigV4 credential this emulator verifies — a method whose
//! `authorizationType` is `NONE` authenticates nobody either way, so the document is the whole
//! decision for both), and HOW the client addressed the stage (the api's own
//! `{api-id}.execute-api.{region}.amazonaws.com` host, and the
//! `/_aws/execute-api/{api-id}/{stage}/{path}` address this emulator hands a client that resolves
//! no AWS hostname).

use std::time::{Duration, SystemTime};

use aws_credential_types::Credentials;
use aws_sigv4::http_request::{sign, SignableBody, SignableRequest, SigningSettings};
use aws_sigv4::sign::v4::SigningParams;
use bytes::Bytes;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::execute_api_data_plane::json_template;
use crate::rest_api_lifecycle::{string_member, Gateway};
use crate::stage_invoke_identity_policy::reported_resource;

/// The Region this suite signs for and creates its apis in, and so the Region of the method ARN
/// a refusal reports.
const REGION: &str = "us-east-1";

/// The stage both apis are deployed to, and the resource they serve.
const STAGE: &str = "live";
const PROBE: &str = "probe";

/// The body the `MOCK` route answers when it is reached at all: what proves an invoke got past
/// the document, so a refused row may not carry it.
const SERVED_BODY: &str = r#"{"served":true}"#;

/// The field the exception class travels in. HTTP compares a field name case-insensitively, so
/// the rows read it that way ([`Answered::field`]).
const ERROR_TYPE_FIELD: &str = "x-amzn-errortype";

/// The class an authorization refusal of this plane carries.
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";

/// The action a resource policy states about an invoke of a deployed method.
const INVOKE_ACTION: &str = "execute-api:Invoke";

/// The member API Gateway answers an authorization refusal under, which is the IAM-shaped one
/// rather than the `message` every other gateway response carries.
const AUTHORIZATION_MESSAGE_MEMBER: &str = "Message";

/// How long one exchange on the loopback socket is given. Generous on purpose: it bounds a hang,
/// and nothing about the outcome depends on how fast the host runs.
const EXCHANGE_BUDGET: Duration = Duration::from_secs(60);

/// The reserved prefix the emulator's own endpoint carries the api behind.
const EMULATOR_PREFIX: &str = "/_aws/execute-api";

/// A document whose only statement names ONE principal — this account's own root — the shape a
/// developer attaches to pin an api to its own account. A request that authenticates nobody is
/// not that principal, so the document states nothing about it.
fn account_only_policy() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{}:root", ::engine::emulator_account_id()) },
            "Action": INVOKE_ACTION,
            "Resource": "execute-api:/*",
        }],
    })
}

/// A document whose only statement names EVERY principal, which admits the same invoke.
fn every_principal_policy() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": "*",
            "Action": INVOKE_ACTION,
            "Resource": "execute-api:/*",
        }],
    })
}

/// The credential this emulator published, which every control-plane call of the setup signs
/// with and which one pair of rows presents on the invoke itself.
struct Signer {
    key_id: String,
    secret: String,
}

impl Signer {
    /// `request` signed for `signing_name` with this credential, in its `Authorization` header —
    /// the signature an SDK puts on the same call, which the front door verifies.
    fn sign(&self, request: http::Request<Bytes>, signing_name: &str) -> http::Request<Bytes> {
        let mut request = request;
        let identity = Credentials::new(&self.key_id, &self.secret, None, None, "test").into();
        let params = SigningParams::builder()
            .identity(&identity)
            .region(REGION)
            .name(signing_name)
            .time(SystemTime::now())
            .settings(SigningSettings::default())
            .build()
            .expect("the signing parameters are complete")
            .into();
        let (method, uri) = (request.method().to_string(), request.uri().to_string());
        let headers: Vec<(String, String)> = request
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_string(),
                    value.to_str().expect("a text header").to_string(),
                )
            })
            .collect();
        let signable = SignableRequest::new(
            &method,
            &uri,
            headers
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str())),
            SignableBody::Bytes(request.body()),
        )
        .expect("the request is signable");
        let (instructions, _) = sign(signable, &params)
            .expect("the request signs")
            .into_parts();
        instructions.apply_to_request_http1x(&mut request);
        request
    }

    /// The `Authorization` header a client puts on an INVOKE it signs: the same credential over
    /// the data plane's own signing name (`execute-api`, the service AWS publishes the invoke
    /// endpoint under) and over the request this row sends.
    fn invoke_authorization(&self, method: &str, url: &str, host: &str) -> String {
        let request = http::Request::builder()
            .method(method)
            .uri(url)
            .header("host", host)
            .body(Bytes::new())
            .expect("the invoke request is well formed");
        let signed = self.sign(request, "execute-api");
        signed
            .headers()
            .get(http::header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
            .expect("a signed request carries an authorization header")
    }
}

/// One signed control-plane call of the setup, which must answer `expected`.
async fn control(
    gateway: &Gateway,
    signer: &Signer,
    what: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
    expected: u16,
) -> Value {
    let host = format!("apigateway.{REGION}.amazonaws.com");
    let payload = body
        .map(|body| Bytes::from(body.to_string()))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header("content-type", "application/json")
        .body(payload)
        .expect("the request is well formed");
    let response = gateway.send(signer.sign(request, "apigateway")).await;
    let status = response.status().as_u16();
    let answered: Value = serde_json::from_slice(&response.into_body()).unwrap_or(Value::Null);
    assert_eq!(
        status, expected,
        "setup {what}: expected HTTP {expected}, got {status} with {answered}"
    );
    answered
}

/// One api of this suite: created with `policy` attached AT CREATE, carrying one `MOCK`
/// `GET /probe` whose `authorizationType` is `NONE`, deployed to [`STAGE`]. Answers its id.
async fn deployed_api(gateway: &Gateway, signer: &Signer, name: &str, policy: &Value) -> String {
    let api = control(
        gateway,
        signer,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({
            "name": name,
            "endpointConfiguration": { "types": ["REGIONAL"] },
            "policy": policy.to_string(),
        })),
        201,
    )
    .await;
    let api_id = string_member(&api, "id", "CreateRestApi");
    let root = string_member(&api, "rootResourceId", "CreateRestApi");
    let resource = control(
        gateway,
        signer,
        "CreateResource",
        "POST",
        &format!("/restapis/{api_id}/resources/{root}"),
        Some(json!({ "pathPart": PROBE })),
        201,
    )
    .await;
    let resource_id = string_member(&resource, "id", "CreateResource");
    let method = format!("/restapis/{api_id}/resources/{resource_id}/methods/GET");
    control(
        gateway,
        signer,
        "PutMethod",
        "PUT",
        &method,
        Some(json!({ "authorizationType": "NONE" })),
        201,
    )
    .await;
    control(
        gateway,
        signer,
        "PutIntegration",
        "PUT",
        &format!("{method}/integration"),
        Some(json!({ "type": "MOCK" })),
        201,
    )
    .await;
    control(
        gateway,
        signer,
        "PutMethodResponse",
        "PUT",
        &format!("{method}/responses/200"),
        Some(json!({})),
        201,
    )
    .await;
    control(
        gateway,
        signer,
        "PutIntegrationResponse",
        "PUT",
        &format!("{method}/integration/responses/200"),
        Some(json!({ "responseTemplates": json_template(SERVED_BODY) })),
        201,
    )
    .await;
    control(
        gateway,
        signer,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api_id}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;
    api_id
}

/// One answer read off the connection: the status the status line states, every field the head
/// carried, and the body's bytes exactly as they arrived.
struct Answered {
    status: u16,
    fields: Vec<(String, String)>,
    body: String,
}

impl Answered {
    /// One field of the head, matched as HTTP compares a field name — case-insensitively — so a
    /// row asserts the VALUE the server sent rather than the casing it spelled the name in.
    fn field(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(sent, _)| sent.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// The member `name` of a JSON body, or `None` for a body that is not such an object.
    fn member(&self, name: &str) -> Option<String> {
        serde_json::from_str::<Value>(&self.body)
            .ok()?
            .get(name)?
            .as_str()
            .map(str::to_owned)
    }

    fn summary(&self) -> String {
        format!("{} {:?} {}", self.status, self.fields, self.body)
    }
}

/// `GET path` stating `host` and, where a row presents one, `authorization`, sent to the
/// emulator's own loopback port and read on a plain socket.
///
/// `Connection: close` so the server ends the body with the connection, which is what lets the
/// whole answer be read without framing it a second way here.
async fn exchange(
    case: &str,
    port: u16,
    host: &str,
    path: &str,
    authorization: Option<&str>,
) -> Answered {
    let credential = authorization
        .map(|value| format!("Authorization: {value}\r\n"))
        .unwrap_or_default();
    let exchanged = tokio::time::timeout(EXCHANGE_BUDGET, async {
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap_or_else(|error| {
                panic!("case {case}: dialling 127.0.0.1:{port} failed: {error}")
            });
        let request =
            format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n{credential}Connection: close\r\n\r\n");
        stream
            .write_all(request.as_bytes())
            .await
            .unwrap_or_else(|error| panic!("case {case}: sending the request failed: {error}"));
        let mut raw = Vec::new();
        stream
            .read_to_end(&mut raw)
            .await
            .unwrap_or_else(|error| panic!("case {case}: reading the answer failed: {error}"));
        raw
    })
    .await
    .unwrap_or_else(|_| panic!("case {case}: the emulator did not answer within the budget"));
    answered(case, &exchanged)
}

/// One raw answer, split into its status, its fields and its body.
fn answered(case: &str, raw: &[u8]) -> Answered {
    let split = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .unwrap_or_else(|| panic!("case {case}: the answer has no header terminator: {raw:?}"));
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let body = String::from_utf8_lossy(&raw[split + 4..]).into_owned();
    let mut lines = head.split("\r\n");
    let status_line = lines
        .next()
        .unwrap_or_else(|| panic!("case {case}: the answer has no status line"));
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or_else(|| panic!("case {case}: {status_line:?} states no status code"));
    let fields = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
        .collect();
    Answered {
        status,
        fields,
        body,
    }
}

/// WHICH address of the stage a request is sent to: both are the same published data plane.
#[derive(Clone, Copy, Debug)]
enum Address {
    /// The api's own invoke host, where the api travels in the leading DNS label.
    ExecuteApiHost,
    /// This emulator's own endpoint, where the api travels behind the reserved data-plane
    /// prefix — the address handed to a client that resolves no AWS hostname.
    EmulatorPath,
}

/// WHICH of the two apis a row addresses.
#[derive(Clone, Copy, Debug)]
enum ApiUnderTest {
    /// The one whose document names this account's own root principal alone.
    AccountOnly,
    /// The one whose document names every principal.
    EveryPrincipal,
}

/// WHAT the invoke presents to authenticate with.
#[derive(Clone, Copy, Debug)]
enum Presents {
    /// No credential at all, which is the anonymous caller.
    Nothing,
    /// A SigV4 credential this emulator verifies, signed for the data plane's own signing name.
    /// A method whose `authorizationType` is `NONE` authenticates nobody for it, so the document
    /// decides such a call exactly as it decides an unsigned one.
    AVerifiedCredential,
}

/// What a row expects of the answer.
#[derive(Clone, Copy, Debug)]
enum Expected {
    /// The authorization refusal: `403`, the class, and the IAM sentence under `Message`.
    RefusedAsUnauthorized,
    /// The integration's own answer, which names no class.
    ServedByTheIntegration,
}

/// One row: which api, what the request presented, where it was addressed, and what it is owed.
struct Row {
    case: &'static str,
    api: ApiUnderTest,
    presents: Presents,
    addressed: Address,
    expected: Expected,
}

const ROWS: &[Row] = &[
    Row {
        case: "an unsigned invoke of an api pinned to its own account",
        api: ApiUnderTest::AccountOnly,
        presents: Presents::Nothing,
        addressed: Address::ExecuteApiHost,
        expected: Expected::RefusedAsUnauthorized,
    },
    Row {
        case: "the same unsigned invoke on the emulator's own address",
        api: ApiUnderTest::AccountOnly,
        presents: Presents::Nothing,
        addressed: Address::EmulatorPath,
        expected: Expected::RefusedAsUnauthorized,
    },
    Row {
        case: "an invoke carrying a credential this emulator verifies, which a NONE method \
               authenticates nobody for",
        api: ApiUnderTest::AccountOnly,
        presents: Presents::AVerifiedCredential,
        addressed: Address::ExecuteApiHost,
        expected: Expected::RefusedAsUnauthorized,
    },
    Row {
        case: "the same credential on the emulator's own address",
        api: ApiUnderTest::AccountOnly,
        presents: Presents::AVerifiedCredential,
        addressed: Address::EmulatorPath,
        expected: Expected::RefusedAsUnauthorized,
    },
    Row {
        case: "an unsigned invoke of an api whose document names every principal",
        api: ApiUnderTest::EveryPrincipal,
        presents: Presents::Nothing,
        addressed: Address::ExecuteApiHost,
        expected: Expected::ServedByTheIntegration,
    },
    Row {
        case: "the admitted invoke on the emulator's own address",
        api: ApiUnderTest::EveryPrincipal,
        presents: Presents::Nothing,
        addressed: Address::EmulatorPath,
        expected: Expected::ServedByTheIntegration,
    },
];

#[tokio::test]
async fn a_policy_refused_invoke_names_its_class_to_a_client_that_presents_nothing() {
    let mut gateway = Gateway::new();
    // Verification is on BEFORE anything is created, as it is in an emulator started with it on:
    // what a request presenting NO credential earns is the rule under test, and an emulator that
    // verifies nothing could not show that the front door lets such a request reach the stage's
    // own decision at all.
    gateway.router.set_request_authentication(true);
    let published = ::emulator_server::SigV4Authenticator::minted_credentials()
        .expect("turning authentication on publishes this process's keys");
    let signer = Signer {
        key_id: published.access_key_id.clone(),
        secret: published.secret_access_key.clone(),
    };

    let account_only = deployed_api(
        &gateway,
        &signer,
        "policy-class-account-only",
        &account_only_policy(),
    )
    .await;
    let every_principal = deployed_api(
        &gateway,
        &signer,
        "policy-class-every-principal",
        &every_principal_policy(),
    )
    .await;

    // The SAME emulator the control plane above was driven through, now answering on a loopback
    // port of its own: the rows read its answers off that socket.
    let (endpoint, _served) =
        ::emulator_server::serve_on_ephemeral_port(gateway.router.clone()).await;
    let authority = endpoint
        .split_once("://")
        .map_or(endpoint.as_str(), |(_scheme, rest)| rest)
        .to_owned();
    let port: u16 = authority
        .rsplit_once(':')
        .and_then(|(_host, port)| port.parse().ok())
        .unwrap_or_else(|| panic!("the served endpoint {endpoint:?} states no port"));

    for row in ROWS {
        let api = match row.api {
            ApiUnderTest::AccountOnly => &account_only,
            ApiUnderTest::EveryPrincipal => &every_principal,
        };
        let (host, path) = match row.addressed {
            Address::ExecuteApiHost => (
                format!("{api}.execute-api.{REGION}.amazonaws.com"),
                format!("/{STAGE}/{PROBE}"),
            ),
            Address::EmulatorPath => (
                authority.clone(),
                format!("{EMULATOR_PREFIX}/{api}/{STAGE}/{PROBE}"),
            ),
        };
        let authorization = match row.presents {
            Presents::Nothing => None,
            Presents::AVerifiedCredential => {
                Some(signer.invoke_authorization("GET", &format!("https://{host}{path}"), &host))
            }
        };
        let answered = exchange(row.case, port, &host, &path, authorization.as_deref()).await;

        match row.expected {
            Expected::RefusedAsUnauthorized => {
                // The sentence the endpoint refuses an unauthorized invoke with: its fixed text,
                // the action it names, and the invoked method's own ARN with the account masked
                // as this plane publishes it.
                let sentence = format!(
                    "User: anonymous is not authorized to perform: {INVOKE_ACTION} on resource: \
                     {resource} because no resource-based policy allows the {INVOKE_ACTION} \
                     action",
                    resource = reported_resource(&format!(
                        "arn:aws:execute-api:{REGION}:{account}:{api}/{STAGE}/GET/{PROBE}",
                        account = ::engine::emulator_account_id(),
                    )),
                );
                assert_eq!(
                    (
                        answered.status,
                        answered.field(ERROR_TYPE_FIELD),
                        answered.member(AUTHORIZATION_MESSAGE_MEMBER).as_deref(),
                    ),
                    (403, Some(ACCESS_DENIED_EXCEPTION), Some(sentence.as_str())),
                    "case {:?}: expected 403 naming {ACCESS_DENIED_EXCEPTION:?} in \
                     {ERROR_TYPE_FIELD:?} beside {sentence:?}, got {}",
                    row.case,
                    answered.summary()
                );
                assert!(
                    !answered.body.contains(SERVED_BODY),
                    "case {:?}: a refused invoke never reached the integration, got {}",
                    row.case,
                    answered.summary()
                );
            }
            Expected::ServedByTheIntegration => {
                assert_eq!(
                    (
                        answered.status,
                        answered.field(ERROR_TYPE_FIELD),
                        answered.body.as_str(),
                    ),
                    (200, None, SERVED_BODY),
                    "case {:?}: expected the integration's own answer and no class at all, got {}",
                    row.case,
                    answered.summary()
                );
            }
        }
    }
}
