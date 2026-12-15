// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the ANSWERS the gateway lifecycle gives, driven over the wire
//! through the router the production emulator uses: the host a gateway is announced on,
//! the resolution its instants are reported at, the status its delete accepts, and the
//! refusal a later call addressing a deleted gateway is answered with.
//!
//! Four rules, each about a class of answer rather than one recorded request:
//!
//! 1. A host this service ANNOUNCES is a name the client resolves and then dials, so it
//!    is the host this emulator is REACHED AT — never a name AWS publishes its own
//!    endpoints under, and never a name of this service's own invention, which nothing
//!    resolves. The table spans every member this service announces one on: a requester
//!    gateway's `domainName`, an `EXTERNAL` responder gateway's
//!    `externalInboundEndpoint` and an inbound external link's own `domainName`, each
//!    read back through its own reader.
//! 2. Every instant this service reports is carried at MILLISECOND resolution, which is
//!    the finest remainder this API states one to, so the epoch-seconds number on the
//!    wire carries at most three fractional digits. The table spans the readers that
//!    report a stored instant across this surface.
//! 3. A gateway delete is the control-plane ACCEPT of an asynchronous teardown: it
//!    answers the pending member of the gateway's status enum, not the terminal one. The
//!    table spans both kinds of gateway.
//! 4. A call whose addressed resource is a gateway this service knows was DELETED is
//!    refused with the modelled not-found naming that gateway and stating it deleted,
//!    while an id it never minted ON THAT SURFACE keeps the service-wide wording. The
//!    table spans both kinds of gateway and every call that addresses one as its
//!    resource: the read, the update and the delete.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_rtbfabric_rtbfabric::state::{is_domain_name, RESOURCE_NOT_FOUND_MESSAGE};
use service_com_amazonaws_rtbfabric_rtbfabric::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::gateway_link_lifecycle::announced_host_here;

/// The region the test signs for.
const REGION: &str = "us-west-2";

/// What one call answered: the status, the parsed body and the body EXACTLY as it went
/// on the wire — the wire text is what the timestamp rule is read from, since parsing a
/// JSON number into a float loses the digits it was written with.
struct Answer {
    status: u16,
    body: Value,
    wire: String,
}

impl Answer {
    fn text(&self, member: &str) -> String {
        self.body[member].as_str().unwrap_or_default().to_string()
    }
}

/// The one emulated service, behind the same `MultiServiceRouter` the production router
/// assembles, so these calls take the real deserialize -> validate -> handle ->
/// serialize path.
struct Fabric {
    router: MultiServiceRouter,
}

impl Fabric {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn send(&self, method: &str, path: &str, body: Option<Value>) -> Answer {
        let bytes = match body {
            Some(body) => Bytes::from(serde_json::to_vec(&body).expect("serialize the body")),
            None => Bytes::new(),
        };
        let request = ::http::Request::builder()
            .method(method)
            .uri(format!("https://rtbfabric.{REGION}.amazonaws.com{path}"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/rtbfabric/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .body(bytes)
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let wire = String::from_utf8_lossy(response.body()).to_string();
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Answer { status, body, wire }
    }

    /// Create one requester gateway and answer the id this service minted.
    async fn requester_gateway(&self, case: &str, client_token: &str) -> Answer {
        let answered = self
            .send(
                "POST",
                "/requester-gateway",
                Some(json!({
                    "vpcId": "vpc-0123456789abcdef0",
                    "subnetIds": ["subnet-0123456789abcdef0"],
                    "securityGroupIds": ["sg-0123456789abcdef0"],
                    "clientToken": client_token,
                })),
            )
            .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected CreateRequesterGateway to answer 200, got {} {:?}",
            answered.status, answered.body
        );
        answered
    }

    /// Create one `EXTERNAL` responder gateway — the one type that takes links from
    /// outside the fabric, and so the one with an inbound endpoint of its own.
    async fn responder_gateway(&self, case: &str, client_token: &str) -> Answer {
        let answered = self
            .send(
                "POST",
                "/responder-gateway",
                Some(json!({
                    "vpcId": "vpc-0123456789abcdef0",
                    "subnetIds": ["subnet-0123456789abcdef0"],
                    "securityGroupIds": ["sg-0123456789abcdef0"],
                    "port": 443,
                    "protocol": "HTTPS",
                    "listenerConfig": { "protocols": ["HTTPS"] },
                    "domainName": "responder.example.com",
                    "gatewayType": "EXTERNAL",
                    "clientToken": client_token,
                })),
            )
            .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected CreateResponderGateway to answer 200, got {} {:?}",
            answered.status, answered.body
        );
        answered
    }

    /// One inbound external link on `gateway_id`, whose `domainName` this service
    /// assigns.
    async fn inbound_external_link(&self, case: &str, gateway_id: &str) -> Answer {
        let answered = self
            .send(
                "POST",
                &format!("/responder-gateway/{gateway_id}/inbound-external-link"),
                Some(json!({
                    "clientToken": "token-inbound-link",
                    "logSettings": {
                        "applicationLogs": { "sampling": { "errorLog": 100.0, "filterLog": 0.0 } }
                    },
                })),
            )
            .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected CreateInboundExternalLink to answer 200, got {} {:?}",
            answered.status, answered.body
        );
        answered
    }
}

/// Assert `announced` is a host this emulator may hand a client: a modelled
/// `DomainName` (read through the crate's own one reading of that pattern), the host
/// this emulator is reached at, and in no zone Amazon Web Services publishes its own
/// endpoints in.
fn assert_announced_here(case: &str, announced: &str) {
    assert!(
        is_domain_name(announced),
        "case {case:?}: expected a modelled DomainName, got {announced:?}"
    );
    let host = announced_host_here();
    assert_eq!(
        announced, host,
        "case {case:?}: expected the host this emulator is reached at ({host:?}), got \
         {announced:?}"
    );
    for suffix in [".amazonaws.com", ".amazonaws.com.cn", ".api.aws", ".on.aws"] {
        assert!(
            !announced.ends_with(suffix),
            "case {case:?}: expected no name in a zone Amazon Web Services serves its own \
             endpoints in, got {announced:?}"
        );
    }
    assert!(
        !announced.contains(':'),
        "case {case:?}: expected no port in {announced:?}"
    );
}

#[tokio::test]
async fn every_announced_host_is_the_host_this_emulator_is_reached_at() {
    let case = "the announced hosts of one gateway pair";
    let fabric = Fabric::new();

    // Two requester gateways, so the rule is read over more than one record.
    let first = fabric.requester_gateway(case, "token-requester-a").await;
    let second = fabric.requester_gateway(case, "token-requester-b").await;
    let responder = fabric.responder_gateway(case, "token-responder").await;
    let responder_id = responder.text("gatewayId");
    let link = fabric.inbound_external_link(case, &responder_id).await;

    // (the member, its value)
    let announced: &[(&str, String)] = &[
        (
            "a requester gateway's domainName",
            first.text("domainName"),
        ),
        (
            "another requester gateway's domainName",
            second.text("domainName"),
        ),
        (
            "an EXTERNAL responder gateway's externalInboundEndpoint",
            responder.text("externalInboundEndpoint"),
        ),
        (
            "an inbound external link's domainName",
            link.text("domainName"),
        ),
    ];
    for (member, value) in announced {
        assert_announced_here(member, value);
    }

    // Every reader echoes the stored name, so the address the create published and the
    // one a later caller is handed cannot drift apart.
    let read_first = fabric
        .send(
            "GET",
            &format!("/requester-gateway/{}", first.text("gatewayId")),
            None,
        )
        .await;
    assert_eq!(
        read_first.text("domainName"),
        first.text("domainName"),
        "case {case:?}: expected GetRequesterGateway to echo the announced name, got {:?}",
        read_first.body["domainName"]
    );
    let read_responder = fabric
        .send("GET", &format!("/responder-gateway/{responder_id}"), None)
        .await;
    assert_eq!(
        read_responder.text("externalInboundEndpoint"),
        responder.text("externalInboundEndpoint"),
        "case {case:?}: expected GetResponderGateway to echo the announced endpoint, got {:?}",
        read_responder.body["externalInboundEndpoint"]
    );
    let read_link = fabric
        .send(
            "GET",
            &format!(
                "/responder-gateway/{responder_id}/inbound-external-link/{}",
                link.text("linkId")
            ),
            None,
        )
        .await;
    assert_eq!(
        read_link.text("domainName"),
        link.text("domainName"),
        "case {case:?}: expected GetInboundExternalLink to echo the announced name, got {:?}",
        read_link.body["domainName"]
    );
}

/// The fractional digits the epoch-seconds number `member` is written with in `wire`,
/// read off the wire text rather than off a parsed float, which loses them.
fn fractional_digits(case: &str, wire: &str, member: &str) -> usize {
    let needle = format!("\"{member}\":");
    let at = wire
        .find(&needle)
        .unwrap_or_else(|| panic!("case {case:?}: expected {member:?} in the response {wire:?}"));
    let rest = &wire[at + needle.len()..];
    let end = rest
        .find([',', '}'])
        .unwrap_or_else(|| panic!("case {case:?}: expected {member:?} to be a closed number"));
    let number = rest[..end].trim();
    assert!(
        number.parse::<f64>().is_ok(),
        "case {case:?}: expected {member:?} to be an epoch-seconds number, got {number:?}"
    );
    number
        .split_once('.')
        .map_or(0, |(_whole, fraction)| fraction.len())
}

#[tokio::test]
async fn every_reported_instant_is_carried_at_millisecond_resolution() {
    let case = "the instants of one gateway pair";
    let fabric = Fabric::new();

    let requester = fabric.requester_gateway(case, "token-requester").await;
    let responder = fabric.responder_gateway(case, "token-responder").await;
    let responder_id = responder.text("gatewayId");
    let link = fabric.inbound_external_link(case, &responder_id).await;
    let link_id = link.text("linkId");

    // (case, the read, the members it reports an instant in)
    let reads: &[(&str, String, &[&str])] = &[
        (
            "GetRequesterGateway",
            format!("/requester-gateway/{}", requester.text("gatewayId")),
            &["createdAt", "updatedAt"],
        ),
        (
            "GetResponderGateway",
            format!("/responder-gateway/{responder_id}"),
            &["createdAt", "updatedAt"],
        ),
        (
            "GetInboundExternalLink",
            format!("/responder-gateway/{responder_id}/inbound-external-link/{link_id}"),
            &["createdAt", "updatedAt"],
        ),
    ];
    for (reader, path, members) in reads {
        let read = fabric.send("GET", path, None).await;
        assert_eq!(
            read.status, 200,
            "case {reader:?}: expected the read to answer 200, got {} {:?}",
            read.status, read.body
        );
        for member in *members {
            // Three digits is the millisecond; anything finer is a remainder no reader
            // of this API ever sees.
            let digits = fractional_digits(reader, &read.wire, member);
            assert!(
                digits <= 3,
                "case {reader:?}: expected {member:?} to carry at most three fractional digits, \
                 got {digits} in {:?}",
                read.wire
            );
        }
    }
}

#[tokio::test]
async fn a_gateway_delete_accepts_the_teardown_and_every_later_call_names_it_deleted() {
    // (case, the gateway's surface, the client token its create is made under)
    let kinds: &[(&str, &str, &str)] = &[
        ("a requester gateway", "requester-gateway", "token-requester"),
        ("a responder gateway", "responder-gateway", "token-responder"),
    ];
    for (case, surface, token) in kinds {
        let fabric = Fabric::new();
        let created = match *surface {
            "requester-gateway" => fabric.requester_gateway(case, token).await,
            _ => fabric.responder_gateway(case, token).await,
        };
        let gateway_id = created.text("gatewayId");

        let deleted = fabric
            .send("DELETE", &format!("/{surface}/{gateway_id}"), None)
            .await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected the delete to answer 200, got {} {:?}",
            deleted.status, deleted.body
        );
        assert_eq!(
            deleted.text("gatewayId"),
            gateway_id,
            "case {case:?}: expected the delete to answer the gateway it released, got {:?}",
            deleted.body["gatewayId"]
        );
        // The accept of an asynchronous teardown, not the teardown itself: a client that
        // branches on the pending status before treating the gateway as gone has to see
        // it.
        assert_eq!(
            deleted.text("status"),
            "PENDING_DELETION",
            "case {case:?}: expected the accepted teardown's pending status, got {:?}",
            deleted.body["status"]
        );

        // Every call whose addressed resource is that gateway now names it and states it
        // deleted — the read, the update and a second delete.
        let update_body = match *surface {
            "requester-gateway" => json!({ "clientToken": "token-update", "description": "Exchange" }),
            _ => json!({ "clientToken": "token-update", "port": 443, "protocol": "HTTPS" }),
        };
        let calls: Vec<(&str, &str, String, Option<Value>)> = vec![
            ("the read", "GET", format!("/{surface}/{gateway_id}"), None),
            (
                "the update",
                "POST",
                format!("/{surface}/{gateway_id}/update"),
                Some(update_body),
            ),
            ("a second delete", "DELETE", format!("/{surface}/{gateway_id}"), None),
        ];
        for (call, method, path, body) in calls {
            let answered = fabric.send(method, &path, body).await;
            assert_eq!(
                answered.status, 404,
                "case {case:?} ({call}): expected the modelled not-found, got {} {:?}",
                answered.status, answered.body
            );
            assert_eq!(
                answered.text("__type"),
                "ResourceNotFoundException",
                "case {case:?} ({call}): expected the modelled error code, got {:?}",
                answered.body
            );
            assert_eq!(
                answered.text("message"),
                format!("Gateway with id: {gateway_id} is deleted"),
                "case {case:?} ({call}): expected the deleted gateway to be named, got {:?}",
                answered.body["message"]
            );
        }

        // An id this service never minted ON THIS SURFACE is a different answer: it
        // names nothing the caller sent, because there is nothing this surface could
        // truthfully say about it. The ids span the forms the modelled
        // `^rtb-gw-[a-z0-9-]{1,25}$` admits, plus the id of the gateway of the OTHER
        // kind this very test deleted — a separate resource on a separate surface,
        // which this one never held.
        let other_surface = match *surface {
            "requester-gateway" => "responder-gateway",
            _ => "requester-gateway",
        };
        let unknown_here: Vec<String> = ["rtb-gw-0000000000000000", "rtb-gw-a", "rtb-gw-a9-z"]
            .into_iter()
            .map(str::to_string)
            .chain(std::iter::once(gateway_id.clone()))
            .collect();
        for unknown in unknown_here {
            let path = match unknown == gateway_id {
                // The deleted gateway's own id, addressed on the surface of the other
                // kind.
                true => format!("/{other_surface}/{unknown}"),
                false => format!("/{surface}/{unknown}"),
            };
            let answered = fabric.send("GET", &path, None).await;
            assert_eq!(
                answered.status, 404,
                "case {case:?} ({path}): expected the modelled not-found, got {} {:?}",
                answered.status, answered.body
            );
            assert_eq!(
                answered.text("message"),
                RESOURCE_NOT_FOUND_MESSAGE,
                "case {case:?} ({path}): expected the service-wide wording, got {:?}",
                answered.body["message"]
            );
        }
    }
}
