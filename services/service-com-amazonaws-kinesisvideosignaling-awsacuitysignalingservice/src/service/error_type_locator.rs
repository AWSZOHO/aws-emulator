// SPDX-License-Identifier: CC0-1.0

//! WHERE a failure of this signaling endpoint names its error SHAPE, WHICH shape each layer
//! names there, and the FORM this endpoint's wire writes that shape in.
//!
//! `restJson1` carries a failure's error shape in the `x-amzn-errortype` response header —
//! the header a client of that protocol resolves the shape from — so every failure of this
//! endpoint names a shape there, and its body carries the shape's own modelled members and
//! nothing else ([`super::rest_json_error_body`], which owns that rule and the layers it is
//! applied at).
//!
//! WHICH shape is named depends on WHICH LAYER answered, and the two are not the same:
//!
//! * a refusal the layer AHEAD of the service states for a body it would not accept is the
//!   front end's own, rendered before the service's code was reached at all, so the shape it
//!   names is that door's ([`BODY_REJECTION_SHAPE`]) and not one of this model's — which is
//!   also why its sentence travels under the lowercase member rather than under the `Message`
//!   this model's error shapes declare ([`super::body_rejection`]);
//! * a refusal this service's OWN code states names the shape its model declares for that
//!   failure ([`super::channel_refusal::INVALID_ARGUMENT`], and the handlers' own modelled
//!   errors).
//!
//! Neither shape is written out here: the door's is the one shared constant every front door
//! of this tree names, re-exported so this endpoint's name for it is that one constant, and
//! the service's own are its model's.
//!
//! # The FORM the header names it in
//!
//! The framework's renderers write the shape's BARE name into that header. What this
//! endpoint's wire carries is the QUALIFIED form: the shape name, the separator, and then the
//! locator of the namespace that declares the shape, under the service stack's locator root —
//!
//! ```text
//! HTTP/1.1 400 Bad Request
//! x-amzn-errortype: BadRequestException:http://internal.amazon.com/coral/com.amazonaws.kinesisvideosignaling/
//!
//! {"message":"Invalid request body"}
//! ```
//!
//! The locator is not part of the shape's NAME — every SDK resolves the shape from the text
//! before the separator (and after a `#`, for a namespaced name), so nothing a client
//! resolves changes — but it is what this endpoint's wire carries, and a client that reads or
//! validates the whole header value sees it. It is the FORM of the header and not one
//! refusal's identity, so it is written the same way whichever layer answered and whichever
//! shape that layer named; the status, the sentence and every other header stay as the
//! renderer wrote them, and a success — which names no shape — keeps every byte.
//!
//! The form itself, and the wrappers that complete a response with it, are
//! [`service_common::error_type_locator`]'s: the locator is DERIVED from this service's own
//! generated identity (`com.amazonaws.kinesisvideosignaling#AWSAcuitySignalingService`
//! carries the namespace that declares this service's shapes,
//! `smithy_query(query="service_info")`), so nothing about the value is written out here and
//! a model moved to another namespace follows.
//!
//! The header belongs to the RESPONSE, not to any modelled shape — no error shape of this
//! model declares it, so no handler can set it — so it is completed at the two layers every
//! response of this endpoint passes through, the same two [`super::rest_json_error_body`]
//! serves the error BODY at:
//!
//! * [`QualifiedErrorType`], a layer of each operation's own wrapping stack
//!   ([`super::EmulatedService::new`]), covers what an operation answers: a success
//!   (untouched) and each of its modelled errors;
//! * [`ErrorTypeLocatorDefinition`], the definition wrapper `Service::definition` hands back,
//!   covers every response rendered through the service definition instead: the front door's
//!   own refusal of a body, this service's modelled wording for a refusal the framework
//!   raised, a routing failure, and a transport failure detected up front.
//!
//! Qualifying is idempotent, so a response passing through both layers carries one locator.

/// The error shape the layer ahead of the service names for a body it would not accept.
///
/// Not a shape in this service's model, and deliberately so: the refusal happens ahead of the
/// code that owns the modelled errors, which is what the header then tells a client. The FORM
/// the header writes it in is the wire's, above, and is the same for every shape any layer of
/// this endpoint names.
pub use service_common::front_door::BAD_REQUEST_EXCEPTION as BODY_REJECTION_SHAPE;

/// This service's generated definition under the shared wrapper that qualifies the error
/// shape of every framework-level response it renders.
pub type ErrorTypeLocatorDefinition<D> =
    service_common::error_type_locator::QualifiedErrorTypeDefinition<D>;

/// One operation served so that the error shape of whatever it answers is qualified too.
pub type QualifiedErrorType<O> = service_common::error_type_locator::QualifiedErrorTypeLayer<O>;
