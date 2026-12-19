// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-bcmdashboards-awsbcmdashboardsservice` service: how it claims requests and how it words the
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
//!   generated routing table.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. See the inline note on that method for how to reword.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …).
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering.
//! - `override_protocol` — the codec this service's own responses are serialized in.
//!   The default returns `None`, keeping the model-derived protocol.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.
//!
//! TWO seams are taken here.
//!
//! - `override_refusal`: a boundary refusal of a
//!   `@pattern`-constrained member quotes the expression the service publishes rather than
//!   the anchored spelling the model wraps it in, and a refusal of a NUMBER outside its
//!   member's declared `@range` states the member and the bound without the number. Routing,
//!   status, codes, the envelope, the member paths and every other requirement stay with the
//!   framework. That choice lives in [`validation`].
//! - `override_operation`: a request for an operation this service's own front door answers
//!   for is served through the shared [`ResponseMediaTypeOperation`], which runs the very
//!   operation the generated routing table names and then announces what that front door
//!   announces on the responses it produced.
//!
//! The media types this service's responses announce are TWO, because its recorded wire
//! shows two announcers: its dashboard, scheduled-report and resource-policy front door
//! announces `application/x-amz-json-1.1` on its own answers, while a refusal reporting the
//! REQUEST as invalid, every response of a resource-tagging operation and everything
//! rendered in front of the service announce the `application/x-amz-json-1.0` the model's
//! `aws.protocols#awsJson1_0` trait implies — which is what the framework's own renderers
//! already stamp. Which announcer owns which responses, and the pair itself, are stated in
//! [`response_media_type`]; the rule and its mechanism live in
//! [`service_common::response_media_type`].
//!
//! One step that is NOT a seam lives here too: [`authorization`], the IAM decision every
//! operation whose model declares `AccessDeniedException` takes before it reads or writes
//! anything — the step AWS takes at the IAM layer, ahead of the service looking at the
//! request's own input.

pub mod authorization;
pub mod response_media_type;
pub mod validation;

use service_common::response_media_type::ResponseMediaTypeOperation;
use smithy_server_runtime::{
    http, ErasedOperation, ErasedServiceDefinition, Refusal, Refused, Service,
};
use std::sync::Arc;

use response_media_type::{
    fronted_by_the_dashboard_front_door, produced_by_the_front_door, RESPONSE_MEDIA_TYPE,
};

/// The wrapper a request for a FRONTED operation is served through: it runs the same
/// routing-table operation the generated table holds and announces this service's front door
/// media type on the responses that front door produced (see [`response_media_type`], and
/// [`service_common::response_media_type`] for the rule and the mechanism).
///
/// A `static` so the reference `override_operation` hands back outlives the call, and one
/// value for the whole process: the wrapper holds a media-type pair and a function pointer
/// and nothing per service.
static FRONT_DOOR: ResponseMediaTypeOperation =
    ResponseMediaTypeOperation::announcing(RESPONSE_MEDIA_TYPE, produced_by_the_front_door);

/// The `com-amazonaws-bcmdashboards-awsbcmdashboardsservice` emulated service: the generated [`ServiceDefinition`] plus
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
    pub fn new(engine: Arc<Eng>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(engine),
        }
    }
}

/// This service, built for the one engine every crate that mounts it shares: compiled once
/// here, so each of those crates links this copy instead of compiling the operation set again.
pub fn emulated_service(
    engine: Arc<::engine::InMemoryEngine>,
) -> EmulatedService<::engine::InMemoryEngine> {
    EmulatedService::new(engine)
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn ErasedServiceDefinition {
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
        // Serve a request for one of the operations this service's own front door answers
        // for through the shared media-type wrapper: it runs the very operation the
        // generated routing table names — the whole deserialize → validate → handle →
        // serialize walk, with every status, code, message and body byte the framework
        // renders — and re-announces only the responses that front door produced. A
        // resource-tagging request, and a request the routing table cannot serve, are
        // declined here so the framework answers them exactly as it does today (the
        // protocol-implied media type, and the routing failure rendered by the entry).
        let routing_key = self.entry.protocol().routing_key(req).ok()?;
        if !fronted_by_the_dashboard_front_door(routing_key) {
            return None;
        }
        if !service_common::response_media_type::routes(&self.entry, req) {
            return None;
        }
        Some(&FRONT_DOOR)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service state it its own way. What this service states, and all it states, is
        // in [`validation`]: the `ValidationException` envelope the framework already
        // renders, with a `@pattern` requirement quoted as the expression a value has to
        // satisfy and a declared `@range` stated without the number it refused. The code,
        // the envelope, the member paths and every other requirement stay the framework's,
        // and the sentences stay in `service-common`.
        validation::refused(refusal)
    }
}
