// SPDX-License-Identifier: CC0-1.0

//! How the router REACHES the destination a selection chose.
//!
//! # The rule
//!
//! A destination is "the endpoint or inference component that served the request"
//! (`InvokeInferenceRouterOutput$InvokedRoutedResourceArn`), so a destination naming a resource
//! this emulator itself hosts is one an invocation can really be sent to: the router hands that
//! resource the payload, the content type and the accept the request carried, and what the
//! response reports is what the model hosted behind it computed — the same answer an invocation
//! addressed straight at that endpoint is served. Whether the destination can serve at all is
//! read from that resource's state AT INVOCATION TIME, so a destination that is serving now
//! serves now, whatever it was doing when the router was registered.
//!
//! # Why the reaching is handed to this registry rather than written here
//!
//! The resources a destination names belong to another service — the control plane that hosts
//! endpoints and inference components — and that control plane is also what registers a router
//! here (see [`super::ComAmazonawsSagemakerinferencerouterruntimeSagemakerinferencerouterruntimeState::put_router`]).
//! So the service that OWNS the destinations hands this registry the one thing this crate cannot
//! write: a [`DestinationDispatch`] that reaches them ([`ComAmazonawsSagemakerinferencerouterruntimeSagemakerinferencerouterruntimeState::serve_destinations_with`](super::ComAmazonawsSagemakerinferencerouterruntimeSagemakerinferencerouterruntimeState::serve_destinations_with)).
//! A destination nothing registered a dispatch for, and one whose resource that dispatch does
//! not hold, is [`DestinationRefusal::Unreachable`] — the invocation then reports what the
//! registry itself records about the destination, which is what a destination outside this
//! emulator can be said about at all.

use super::DestinationResponse;

/// One real-time invocation, as the destination that serves it is handed it.
///
/// The members are the request's own: "The router passes it to the destination"
/// (`InvokeInferenceRouterInput$ContentType` / `$Accept` / `$InferenceId`).
#[derive(Debug, Clone, Copy)]
pub struct DestinationInvocation<'invocation> {
    /// The operation the invocation arrived through, which a state change the reaching
    /// materialises is recorded under.
    pub operation: &'invocation str,
    /// The ARN of the resource the chosen destination routes to.
    pub routed_resource_arn: &'invocation str,
    /// `Body`: the input data for the inference.
    pub body: &'invocation [u8],
    /// `ContentType`: the MIME type of the input data in the request body.
    pub content_type: Option<&'invocation str>,
    /// `Accept`: the MIME type the caller wants for the inference response.
    pub accept: Option<&'invocation str>,
    /// `InferenceId`: the caller's identifier for its own request.
    pub inference_id: Option<&'invocation str>,
}

/// What the destination answered one invocation, and the production variant of it that did.
#[derive(Debug, Clone)]
pub struct DestinationServed {
    /// The payload the destination's model returned and what it returned it as.
    pub response: DestinationResponse,
    /// "The production variant of the destination endpoint that served the request"
    /// (`InvokeInferenceRouterOutput$InvokedProductionVariant`), where the destination is
    /// deployed on one.
    pub production_variant: Option<String>,
}

/// Why the destination served nothing.
#[derive(Debug, Clone)]
pub enum DestinationRefusal {
    /// Nothing here holds the resource the destination names — another account, another Region,
    /// an identifier that names no such resource — so the invocation was never handed to it and
    /// what the registry records about the destination is all there is to report.
    Unreachable,
    /// The destination is not ready to serve the model, with the clause saying why — the
    /// condition `ModelNotReadyException` reports.
    NotReady(String),
    /// The model in the destination returned an error instead of an inference — the condition
    /// `ModelError` reports, with the container's own status and sentence where a container
    /// answered at all.
    ModelFailed {
        message: String,
        original_status_code: Option<i32>,
        original_message: Option<String>,
    },
    /// The reaching could not be PERFORMED at all — a fault of this process rather than an
    /// answer about the destination — with the reason.
    Fault(String),
}

/// The answer a [`DestinationDispatch`] works towards: boxed, because the reaching is an
/// asynchronous call made through a trait object.
pub type DestinationAnswer<'answer> = ::std::pin::Pin<
    Box<
        dyn ::std::future::Future<Output = Result<DestinationServed, DestinationRefusal>>
            + Send
            + 'answer,
    >,
>;

/// What reaches the resources a routing target's destinations name, handed to this registry by
/// the service that owns them.
pub trait DestinationDispatch: ::std::fmt::Debug + Send + Sync {
    /// Serve `invocation` from the resource its `routed_resource_arn` names, reading that
    /// resource's state through the shared engine.
    fn serve<'call>(
        &'call self,
        engine: &'call ::engine::InMemoryEngine,
        ctx: &'call ::smithy_server_runtime::OperationContext<'_>,
        invocation: DestinationInvocation<'call>,
    ) -> DestinationAnswer<'call>;
}

/// The SHARED engine behind a handler's `&*self.engine`, which is what a dispatch reads the
/// destination's own resource through.
///
/// The same downcast [`super::service_state`] makes, answered as the engine itself rather than
/// as this service's slice of it: `None` leaves the destination unreachable, never a fresh
/// engine.
#[must_use]
pub fn shared_engine<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<&::engine::InMemoryEngine> {
    (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>()
}
