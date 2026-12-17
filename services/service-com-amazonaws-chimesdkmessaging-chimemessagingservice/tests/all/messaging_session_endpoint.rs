// SPDX-License-Identifier: CC0-1.0

//! `GetMessagingSessionEndpoint`, end to end over HTTP.
//!
//! Every case drives a real restJson1 request through the `MultiServiceRouter` this crate's
//! service is mounted in — the `GET /endpoints/messaging-session` route with its
//! `network-type` query parameter in, the serialized response out — so nothing here passes by
//! reading the handler's Rust types directly.
//!
//! The rule under test, which is about no single network type and no single address this
//! emulator happens to be served at: a discovery operation publishes an address the CLIENT
//! then DIALS, so the value it reports is the one endpoint THIS emulator answers on — its
//! `host[:port]` under the scheme the published plane speaks — composed per request from the
//! base the emulator is served at and from nothing the caller sent, and reporting it changes
//! nothing a later caller sees.
//!
//! The rows therefore span what that rule generalises over: every `NetworkType` the model
//! declares plus the request that names none, every shape of base the core can publish a
//! served emulator at, and the hosts a client can address the emulator by.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::Value;
use service_com_amazonaws_chimesdkmessaging_chimemessagingservice::EmulatedService;
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

/// The route the operation is bound at (`smithy_query(query="operation",
/// operation="GetMessagingSessionEndpoint")`: `GET /endpoints/messaging-session`).
const ROUTE: &str = "/endpoints/messaging-session";

/// The scheme the published address carries: the session is "the websocket endpoint … to
/// which you establish a websocket connection", and this emulator serves TLS on the endpoint
/// that address names.
const WEBSOCKET_SCHEME: &str = "wss";

/// The path a messaging session is dialled at, under the published authority.
///
/// Stated here independently of the service's own constant, on purpose: the published form is
/// what this service owes a client, so a suite that read the string out of the implementation
/// could not tell a changed address from an unchanged one.
const SESSION_PATH: &str = "/connect";

/// The address this emulator is served at wherever a case is not varying it: a loopback host
/// and a port, which is what the core's own data port looks like. It is none of the hosts an
/// addressing case below sends, so an answer carrying one of those is read apart from this.
const SERVED_AT: &str = "https://127.0.0.1:29355";

/// One address this emulator can be served at (`MultiServiceRouter::set_url_base`, which is
/// what the core sets from its data port), and the `host[:port]` a client reaches it by
/// there.
///
/// The rows span the bases the core publishes: a loopback bind with a port, a second port on
/// the same host (so no single value satisfies two rows), an IPv6 bind, a named host with a
/// port, and the base of an emulator served on no port at all
/// (`smithy_server_runtime::UNSERVED_URL_BASE`, reached in process).
const SERVING_CASES: &[(&str, &str)] = &[
    ("https://127.0.0.1:29355", "127.0.0.1:29355"),
    ("https://127.0.0.1:9297", "127.0.0.1:9297"),
    ("https://[::1]:8443", "[::1]:8443"),
    ("https://emulator.test:443", "emulator.test:443"),
    (smithy_server_runtime::UNSERVED_URL_BASE, "emulator.invalid"),
];

/// One host a CLIENT can address this emulator by, in the request authority and the `Host`
/// header — with the query parameter, the only place a value of the caller's own choosing
/// reaches this operation at all.
///
/// None of these rows is the address the emulator is served at ([`SERVED_AT`]), so a published
/// address carrying any of them would name a host the caller picked. The rows span the forms
/// such a host takes: a name of the caller's own, an AWS Chime SDK Messaging endpoint host,
/// another AWS service's endpoint host, loopback on a port nothing is served at, and a
/// bracketed IPv6 address.
const ADDRESSING_CASES: &[(&str, &str)] = &[
    ("a host name of the caller's own", "chat.example.net"),
    (
        "the AWS endpoint host of this service",
        "messaging-chime.us-east-1.amazonaws.com",
    ),
    (
        "another AWS service's endpoint host",
        "s3.us-east-1.amazonaws.com",
    ),
    (
        "loopback on a port this emulator is not served at",
        "127.0.0.1:1",
    ),
    ("a bracketed IPv6 address", "[::1]:65535"),
];

/// Every `NetworkType` the model declares (`smithy_query(query="shape", shape="NetworkType")`:
/// `IPV4_ONLY`, `DUAL_STACK`), plus the request that names none — the member is optional.
const NETWORK_TYPE_CASES: &[(&str, Option<&str>)] = &[
    ("no network-type at all", None),
    ("IPV4_ONLY", Some("IPV4_ONLY")),
    ("DUAL_STACK", Some("DUAL_STACK")),
];

/// The most UTF-8 characters the published `Url` may carry: `UrlType` is `@length(0..4096)`
/// (`smithy_query(query="shape", shape="UrlType")`).
const MAX_URL_LENGTH: usize = 4096;

/// One answer, reduced to what the wire contract pins: the HTTP status and the JSON body.
#[derive(Debug)]
struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    /// The published `Endpoint.Url`, or `None` when the answer carries no such member.
    fn published_url(&self) -> Option<&str> {
        self.body.get("Endpoint")?.get("Url")?.as_str()
    }

    /// The modelled error code, from the restJson1 `__type` discriminator.
    fn error_code(&self) -> &str {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or("<no __type>")
    }
}

/// The emulator under test: this one service mounted in the production router, served at one
/// address.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    /// An emulator served at `base` — the published URL the core hands its router when its
    /// data port starts, and so the address every value a handler publishes names.
    fn served_at(base: &str) -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signature verification is the emulator's own concern and is driven elsewhere.
        router.set_request_authentication(false);
        router.set_url_base(
            EndpointUrl::parse(base).unwrap_or_else(|| panic!("{base} is a usable endpoint base")),
        );
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    fn new() -> Self {
        Self::served_at(SERVED_AT)
    }

    /// `GetMessagingSessionEndpoint` as a client calls it: the modelled route, the
    /// `network-type` query parameter when the case names one, addressed to `host`.
    async fn get_endpoint(&self, network_type: Option<&str>, host: &str) -> Reply {
        let uri = match network_type {
            Some(network_type) => format!("https://{host}{ROUTE}?network-type={network_type}"),
            None => format!("https://{host}{ROUTE}"),
        };
        let request = http::Request::builder()
            .method("GET")
            .uri(uri)
            .header("host", host)
            // The SigV4 credential scope is what routes a request to its service.
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/us-east-1/chime/aws4_request, \
                 SignedHeaders=host, Signature=0000",
            )
            .body(Bytes::new())
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Reply { status, body }
    }
}

/// The address an emulator reached at `authority` must publish.
fn expected_url(authority: &str) -> String {
    format!("{WEBSOCKET_SCHEME}://{authority}{SESSION_PATH}")
}

/// RULE: the published endpoint is the one address this emulator answers on, under the scheme
/// the messaging session speaks — whatever network type the request asked for, and wherever
/// the emulator is served.
#[tokio::test]
async fn the_published_endpoint_is_the_address_this_emulator_is_served_at() {
    for (base, authority) in SERVING_CASES {
        let emulator = Emulator::served_at(base);
        for (name, network_type) in NETWORK_TYPE_CASES {
            let case = format!("served at {base} / {name}");
            let reply = emulator.get_endpoint(*network_type, "127.0.0.1:29355").await;
            let expected = expected_url(authority);
            assert_eq!(
                (reply.status, reply.published_url()),
                (200, Some(expected.as_str())),
                "case {case:?}: expected HTTP 200 publishing {expected:?}, got {} {:?}",
                reply.status,
                reply.body
            );
            let published = reply.published_url().unwrap_or_default();
            assert!(
                published.chars().count() <= MAX_URL_LENGTH,
                "case {case:?}: the published Url must stay inside the modelled \
                 {MAX_URL_LENGTH}-character bound, got {} characters",
                published.chars().count()
            );
        }
    }
}

/// RULE: the address is the deployment's, not the request's — nothing a caller sends reaches
/// it, so the host the request addressed changes nothing about the published value.
#[tokio::test]
async fn the_published_endpoint_carries_no_host_the_caller_chose() {
    let emulator = Emulator::new();
    let expected = expected_url("127.0.0.1:29355");
    for (name, host) in ADDRESSING_CASES {
        for (type_name, network_type) in NETWORK_TYPE_CASES {
            let case = format!("{name} / {type_name}");
            let reply = emulator.get_endpoint(*network_type, host).await;
            assert_eq!(
                (reply.status, reply.published_url()),
                (200, Some(expected.as_str())),
                "case {case:?}: expected HTTP 200 publishing {expected:?}, got {} {:?}",
                reply.status,
                reply.body
            );
            let published = reply.published_url().unwrap_or_default();
            assert!(
                !published.contains(host),
                "case {case:?}: the published address must carry no host the caller sent, \
                 got {published:?}"
            );
        }
    }
}

/// RULE: a discovery read reports and changes nothing, so the same call answers the same
/// address however many times it is made, and in whatever order the network types are asked
/// for.
#[tokio::test]
async fn repeating_the_call_publishes_the_same_address() {
    let emulator = Emulator::new();
    let expected = expected_url("127.0.0.1:29355");
    let mut answered = Vec::new();
    for round in 0..2 {
        for (name, network_type) in NETWORK_TYPE_CASES.iter().rev() {
            let case = format!("round {round} / {name}");
            let reply = emulator.get_endpoint(*network_type, "127.0.0.1:29355").await;
            assert_eq!(
                (reply.status, reply.published_url()),
                (200, Some(expected.as_str())),
                "case {case:?}: expected HTTP 200 publishing {expected:?}, got {} {:?}",
                reply.status,
                reply.body
            );
            answered.push(reply.published_url().unwrap_or_default().to_string());
        }
    }
    assert!(
        answered.windows(2).all(|pair| pair[0] == pair[1]),
        "every call must publish one address, got {answered:?}"
    );
}

/// RULE: a `network-type` outside the catalog the model declares breaks a modelled
/// constraint, so the request boundary refuses it with HTTP 400 `ValidationException` before
/// the handler runs — it is not served as though the member had been left out.
///
/// The rows are the tokens next to the catalog: a value of the right shape that the enum does
/// not carry, a lower-cased spelling of one it does, and an empty value.
#[tokio::test]
async fn a_network_type_outside_the_modelled_catalog_is_refused() {
    let emulator = Emulator::new();
    for network_type in ["IPV6_ONLY", "dual_stack", ""] {
        let reply = emulator
            .get_endpoint(Some(network_type), "127.0.0.1:29355")
            .await;
        assert_eq!(
            (reply.status, reply.error_code()),
            (400, "ValidationException"),
            "case {network_type:?}: expected HTTP 400 ValidationException, got {} {:?}",
            reply.status,
            reply.body
        );
    }
}
