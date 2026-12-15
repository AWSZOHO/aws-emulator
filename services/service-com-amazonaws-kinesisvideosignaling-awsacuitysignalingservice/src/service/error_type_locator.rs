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
//! WHICH shape is named is decided by the FAILURE CLASS and never by the layer that
//! happened to answer: every shape this endpoint names is one THIS model declares
//! (`smithy_query(query="digest")` lists them: `ClientLimitExceededException`,
//! `InvalidArgumentException`, `NotAuthorizedException`, `ResourceNotFoundException`,
//! `InvalidClientException`, `SessionExpiredException`), because a `restJson1` client
//! resolves the shape out of this header against the model it was generated from and has no
//! branch for a name that model does not carry.
//!
//! So a value outside a modelled constraint is named by the shape this model declares for
//! that class — `InvalidArgumentException`, "The value for this input parameter is invalid"
//! ([`super::channel_refusal::INVALID_ARGUMENT`]) — whether the layer AHEAD of the service
//! refused the body ([`BODY_REJECTION_SHAPE`], [`super::body_rejection`]), the framework's
//! constraint walk refused it ([`super::EmulatedService::override_refusal`]), or the
//! service's own code did. What still tells a client WHICH layer answered is the envelope,
//! not the identity: the door's sentence travels under the lowercase member rather than
//! under the `Message` this model's error shapes declare
//! ([`super::rest_json_error_body`]).
//!
//! No shape name is written out here: each is its model's, named through
//! [`super::channel_refusal`] or through the handlers' own modelled errors.
//!
//! # The FORM the header names it in
//!
//! The framework's renderers write the shape's BARE name into that header. What this
//! endpoint's wire carries is the QUALIFIED form: the shape name, the separator, and then the
//! locator of the namespace that declares the shape, under the service stack's locator root —
//!
//! ```text
//! HTTP/1.1 400 Bad Request
//! x-amzn-errortype: InvalidArgumentException:http://internal.amazon.com/coral/com.amazonaws.kinesisvideosignaling/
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

/// The error shape the layer ahead of the service names for a body it would not accept: the
/// one THIS model declares for a value outside a modelled constraint, which is the class such
/// a body broke.
///
/// It is the service's own [`super::channel_refusal::INVALID_ARGUMENT`] and not the shared
/// front-door constant some endpoints of this tree name there, because a shape absent from
/// this model is a name no client generated from it can resolve. Only the ENVELOPE marks the
/// door's refusal apart from the service's ([`super::body_rejection`]); the FORM the header
/// writes the shape in is the wire's, above, and is the same for every shape any layer of
/// this endpoint names.
pub use super::channel_refusal::INVALID_ARGUMENT as BODY_REJECTION_SHAPE;

/// This service's generated definition under the shared wrapper that qualifies the error
/// shape of every framework-level response it renders.
pub type ErrorTypeLocatorDefinition<D> =
    service_common::error_type_locator::QualifiedErrorTypeDefinition<D>;

/// One operation served so that the error shape of whatever it answers is qualified too.
pub type QualifiedErrorType<O> = service_common::error_type_locator::QualifiedErrorTypeLayer<O>;
