// SPDX-License-Identifier: CC0-1.0

//! WHERE a failure of this signaling endpoint names its error SHAPE, and WHICH shape each
//! layer names there.
//!
//! `restJson1` carries a failure's error shape in the `x-amzn-errortype` response header —
//! the header a client of that protocol resolves the shape from — so every failure of this
//! endpoint names a shape there, in the bare form that protocol defines
//! ([`super::error_type_header`], which owns the FORM and nothing else), and its body carries
//! the shape's own modelled members and nothing else ([`super::rest_json_error_body`], which
//! owns that rule and the layers it is applied at).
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

/// The error shape the layer ahead of the service names for a body it would not accept: the
/// one THIS model declares for a value outside a modelled constraint, which is the class such
/// a body broke.
///
/// It is the service's own [`super::channel_refusal::INVALID_ARGUMENT`] and not the shared
/// front-door constant some endpoints of this tree name there, because a shape absent from
/// this model is a name no client generated from it can resolve. Only the ENVELOPE marks the
/// door's refusal apart from the service's ([`super::body_rejection`]); the FORM the header
/// writes the shape in is the protocol's own bare name
/// ([`super::error_type_header`]), the same for every shape any layer of this endpoint names.
pub use super::channel_refusal::INVALID_ARGUMENT as BODY_REJECTION_SHAPE;
