// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-kafka-kafka` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. The default returns `None`, so every request resolves through the
//!   generated routing table. Return `Some(op)` to route one yourself.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. See the inline note on that method for how to reword.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.

use smithy_server_runtime::{http, ErasedOperation, Refusal, Refused, Service, Violation};
use std::sync::Arc;

/// The error code this service answers an input-constraint violation with.
///
/// MSK models NO `ValidationException` — the framework's default code for a
/// refusal — at all: `BadRequestException` (`@httpError 400`) is the client-input
/// error every operation of this service declares
/// (`smithy_query(query="operation",operation="ListConfigurations")` -> errors),
/// and the real service answers it for a value outside a modelled bound or an
/// absent required member. A client branches on the code, so the emulator must
/// name the one this service declares rather than a shape its model never
/// mentions.
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";

/// The members this service carries OUTSIDE the request body: every query-string
/// parameter its operations declare, spelled as a refusal's member path spells it
/// (lowerCamel).
///
/// From `smithy_query(query="operation",operation="<op>")` on this crate's
/// `smithy-model/com-amazonaws-kafka-kafka.json`: `maxResults` and `nextToken`
/// (every paginated list), the list filters (`assessmentType`, `category`,
/// `clusterNameFilter`, `clusterTypeFilter`, `replicatorNameFilter`,
/// `severity`, `statusFilter`, `topicNameFilter`), `tagKeys` (`UntagResource`)
/// and `clusterArn` (`GetCompatibleKafkaVersions`, the one operation that carries
/// a cluster reference in the query string rather than in a path segment).
///
/// The path segments this service binds (`ClusterArn`, `Arn`, `ReplicatorArn`,
/// `ChannelArn`, `AssessmentArn`, `ClusterOperationArn`,
/// `TopicReassignmentOperationArn`, `ResourceArn`, `TopicName`, `Revision`) are
/// not listed because none of them declares a constraint to break, and a label
/// the URI did not carry routes to no operation at all — so no refusal is ever
/// about one. Everything else a refusal can be about travels in the JSON body.
const QUERY_STRING_MEMBERS: &[&str] = &[
    "assessmentType",
    "category",
    "clusterArn",
    "clusterNameFilter",
    "clusterTypeFilter",
    "maxResults",
    "nextToken",
    "replicatorNameFilter",
    "severity",
    "statusFilter",
    "tagKeys",
    "topicNameFilter",
];

/// Whether the member at `path` is one the request carried outside its body.
///
/// `path` is the dotted member path the refusal names, so a member reached
/// THROUGH another (`provisioned.brokerNodeGroupInfo.instanceType`) is a body
/// member whatever its last segment is: only a top-level member can be bound to
/// the query string ([`QUERY_STRING_MEMBERS`]).
fn carried_outside_the_body(path: &str) -> bool {
    !path.contains('.') && QUERY_STRING_MEMBERS.contains(&path)
}

/// The message this service answers an input-constraint refusal with.
///
/// Amazon MSK has two fixed sentences for a value it will not accept, and WHICH
/// one it answers is decided by where the request carried that value:
///
/// * a value in the request BODY is read against the shape the operation
///   declares, so a body breaking one of the model's own rules — a value outside
///   an enum's value set, a string past a `length` bound or outside a `pattern`,
///   a number outside a `range`, an absent required member — is a body the
///   service could not read as that shape, and it reports the BODY
///   (`crate::state::INVALID_REQUEST_BODY_MESSAGE`) rather than describing the
///   value;
/// * a value carried outside the body ([`carried_outside_the_body`]) is read by
///   the service itself, and it answers its generic parameter sentence
///   (`crate::state::BAD_REQUEST_MESSAGE`) — which is what the behavioural corpus
///   records for a page size above the modelled maximum.
///
/// Neither names the member at fault, the bound it broke or the value submitted:
/// a client therefore sees the same text whatever it got wrong in one of those
/// two places, and no part of its request comes back in the message. NOT the AWS
/// constraint-validation envelope (`N validation error(s) detected: Value '<v>'
/// at '<member>' failed to satisfy constraint: …`): that envelope is the wording
/// of the input-validation layer in front of the service families that use it,
/// and MSK is not one of them. The member at fault is reported in
/// `BadRequestException$InvalidParameter` by the paths that know it, which the
/// framework's refusal channel cannot carry.
///
/// A refusal with no violations at all declines the override (`None`) and leaves
/// the framework's own wording, exactly as before.
fn refusal_message(violations: &[Violation]) -> Option<String> {
    if violations.is_empty() {
        return None;
    }
    // One body violation decides it: the body is then a body this service could
    // not read, whatever else the request also got wrong.
    let all_outside_the_body = violations
        .iter()
        .all(|violation| carried_outside_the_body(&violation.path));
    Some(if all_outside_the_body {
        crate::state::BAD_REQUEST_MESSAGE.to_string()
    } else {
        crate::state::INVALID_REQUEST_BODY_MESSAGE.to_string()
    })
}

/// The `com-amazonaws-kafka-kafka` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
}

impl<Eng: Send + Sync + 'static> EmulatedService<Eng> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    ///
    /// Mounting this service also records it as what answers its clusters' BROKER NAMES inside
    /// the client VPCs of this engine
    /// ([`crate::state::vpc_broker_names::register_as_the_vpc_broker_names`]): the names a
    /// cluster publishes for its broker nodes, and the addresses those nodes hold on the
    /// interfaces this service created for them, are this service's records, so whatever
    /// RESOLVES a query asked inside such a VPC reads them out of that register rather than
    /// holding a copy of them.
    pub fn new(engine: Arc<Eng>) -> Self {
        crate::state::vpc_broker_names::register_as_the_vpc_broker_names(&*engine);
        Self {
            entry: crate::ServiceDefinition::new(engine),
        }
    }
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) => key == self.entry.identity().signing_name(),
            None => false,
        }
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // The two CREATES of a cluster are served through the endpoint that reads
        // the network type the submitted body asks for before the modelled request
        // walk reads that body against the operation's own shape
        // ([`ClusterCreateEndpoint`]); every other operation, and everything else
        // about those two, resolves through the generated routing table exactly as
        // before. A request is matched by the routing key the protocol resolves
        // for it, so the claim comes from the model's own HTTP bindings rather
        // than from a method and path spelled here.
        let key = self
            .entry
            .wire_protocol(req)
            .protocol()
            .routing_key(req)
            .ok()?;
        CLUSTER_CREATE_ENDPOINTS
            .iter()
            .find(|endpoint| endpoint.routing_key == key)
            .map(|endpoint| endpoint as &dyn ErasedOperation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it.
        //
        // This service answers such a refusal with the error code it models for a
        // bad request, [`BAD_REQUEST_EXCEPTION`], instead of the framework's
        // default `ValidationException`, which this model does not declare
        // anywhere, and with the fixed sentence MSK words a refused value in for
        // the place the request carried it ([`refusal_message`]). The HTTP status
        // stays with the protocol (400), which is the status this error models.
        //
        // An authentication refusal keeps the framework's wording: it is not an
        // input-constraint failure, and this service's 401/403 errors are raised
        // by the request-authentication path.
        match refusal {
            Refusal::Invalid(violations) => Some(Refused {
                code: BAD_REQUEST_EXCEPTION.to_string(),
                message: refusal_message(violations)?,
            }),
            _ => None,
        }
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501). Return `Some(resp)` to
        // word that routing failure in your own envelope instead.
        let _ = req;
        None
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }
}

/// One CREATE of a cluster as the ROUTER reaches it: the modelled operation, with
/// the network type the submitted body asks for read first.
///
/// `ConnectivityInfo$NetworkType` is a modelled enum, so the model's own reading of
/// a request refuses a value outside its value set as a body the service could not
/// read — naming no member and stating nothing about the network type. That is not
/// what Amazon MSK answers such a value with: it answers the member's own rule
/// (`crate::state::network_type_violation`), naming `networkType` in
/// `invalidParameter`. The value therefore has to be judged BEFORE the modelled
/// request walk reads the body against the operation's shape, which is why this
/// endpoint reads that ONE member off the submitted body and answers the rule
/// itself. Everything else about the request, and every other rule the model
/// declares, is the walk's exactly as before.
///
/// Zero-sized and engine-free: the request is served by the operation the
/// service's own routing table holds, so there is exactly one of each create and
/// each keeps the one shared engine.
pub struct ClusterCreateEndpoint {
    /// The key the generated routing table holds this create under — its own
    /// modelled name, which is also the key the protocol resolves for a request
    /// addressed to it.
    routing_key: &'static str,
    /// The members leading from the request body to the broker-access
    /// configuration this create carries, as the wire spells them. The two creates
    /// carry the same configuration at different depths, which is the only way
    /// they differ here.
    connectivity_path: &'static [&'static str],
    /// This create's own `BadRequestException`, built by the operation that
    /// answers it, so the refusal this endpoint renders is the operation's rather
    /// than a second spelling of it.
    refusal: fn(&str, String) -> Box<dyn smithy_server_runtime::OperationError>,
}

/// Both creates, as the one place that says which operations are served this way.
static CLUSTER_CREATE_ENDPOINTS: &[ClusterCreateEndpoint] = &[
    ClusterCreateEndpoint {
        routing_key: "CreateCluster",
        connectivity_path: &["brokerNodeGroupInfo", "connectivityInfo"],
        refusal: crate::ops::create_cluster::erased_bad_request,
    },
    ClusterCreateEndpoint {
        routing_key: "CreateClusterV2",
        connectivity_path: &["provisioned", "brokerNodeGroupInfo", "connectivityInfo"],
        refusal: crate::ops::create_cluster_v2::erased_bad_request,
    },
];

impl smithy_server_runtime::ErasedOperation for ClusterCreateEndpoint {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r aws_smithy_runtime_api::http::Request,
        ctx: &'r smithy_server_runtime::OperationContext<'r>,
    ) -> smithy_server_runtime::BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
        Box::pin(async move {
            if let Some(refused) = self.unsupported_network_type(svc, req) {
                return refused;
            }
            match svc.definition().routing_table().get(self.routing_key) {
                Some(operation) => operation.run(svc, req, ctx).await,
                // Unreachable: the generated table holds every modelled operation
                // of this service under its own name. Answered as a request
                // naming no operation rather than as a create that did nothing.
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    /// No scheme of its own, so the router verifies the request against the
    /// MODELLED operation's schemes: this endpoint changes which code reads the
    /// body, not how the request is authenticated.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}

impl ClusterCreateEndpoint {
    /// The refusal the submitted body earns when the network type it asks for is
    /// not one a cluster is brought up on — rendered in the protocol the request is
    /// served in, so it goes out as the same `BadRequestException` the operation's
    /// own refusals do — or `None` when the body asks for nothing this rule
    /// refuses.
    ///
    /// Reads exactly ONE member, at the place the model binds it
    /// ([`Self::connectivity_path`] then `networkType`), and only when the body is
    /// JSON carrying it as a string. Everything else about the body is left to the
    /// modelled request walk, which reads it against the operation's own shape.
    fn unsupported_network_type(
        &self,
        svc: &dyn Service,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        let submitted: serde_json::Value = serde_json::from_slice(req.body().bytes()?).ok()?;
        let mut carried = &submitted;
        for member in self.connectivity_path {
            carried = carried.get(member)?;
        }
        let network_type = carried.get(crate::state::NETWORK_TYPE_MEMBER)?.as_str()?;
        let (parameter, message) = crate::state::network_type_violation(network_type)?;
        let refusal = (self.refusal)(parameter, message);
        svc.definition()
            .wire_protocol(req)
            .protocol()
            .serialize_error(
                refusal.as_serializable(),
                refusal.variant_schema(),
                refusal.shape_name(),
                refusal.http_status(),
            )
            .ok()
    }
}
