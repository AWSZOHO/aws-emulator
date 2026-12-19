// SPDX-License-Identifier: CC0-1.0

//! The answer to a request whose BODY this service's wire could not READ.
//!
//! # Two different faults, two different classes
//!
//! A request can be wrong in two unrelated ways, and a client recovers from them
//! differently:
//!
//! * the body DESERIALIZES and a value in it is one the operation does not accept — a
//!   `@required` member absent, a value outside a declared `@range`, `@length` or
//!   `@pattern`. That is a fault in the VALUE, reported per member: the service words it
//!   through `Service::override_refusal` (see [`crate::state::validation_report`]), under
//!   the one client-input error this model declares;
//! * the body does not DESERIALIZE at all, because a value's JSON (or CBOR) type is not one
//!   the member's modelled shape can hold — a string where the model declares a number, a
//!   structure where it declares a scalar, a scalar where it declares a list — or because
//!   the document is not the input object at all. Nothing was built, so there is no member
//!   to report and no value to echo: the fault is in the caller's SERIALIZER, and it is
//!   never retryable.
//!
//! The second class is this module's. RECORDED: this service answers it HTTP 400 naming
//! its modelled [`InvalidParameterValueException`](crate::ops::types::InvalidParameterValueException)
//! — the `@error("client")`, `@httpError(400)` member of every operation's errors
//! (`smithy_query(query="shape",shape="InvalidParameterValueException")`) — with the fixed
//! sentence [`UNSERIALIZABLE_REQUEST_MESSAGE`], which interpolates nothing from the request.
//!
//! The framework instead renders that class under its own generic validation class, a shape
//! this model does not declare at all (`smithy_query(query="shape",shape="ValidationException")`
//! answers "not found"), carrying the codec's internal report of the mismatch as the message:
//! a client that branches on the service's modelled errors matches neither, so the failure
//! surfaces as an unknown service error.
//!
//! # Where the restatement happens
//!
//! The framework reads the body against the operation's input schema and renders a codec
//! failure OUTSIDE the per-operation sequence, from a code and a message alone
//! (`vendor/smithy-server-runtime/src/pre_dispatch.rs`), and `Service::override_refusal` is
//! not asked about it: that seam is handed the structured violations of a body that WAS read,
//! which such a request has none of. So the restatement is taken where the whole rendered
//! response can be seen — an operation wrapper handed back from
//! `Service::override_operation` ([`UnreadableBodyRefusal`]), which serves the modelled
//! operation the routing table names and leaves the framework owning the whole
//! deserialize → validate → handle → serialize walk.
//!
//! The ONE wrapper serves every operation, because the rule is the service's and not any
//! operation's: every operation of this API is read off its own input schema by the same
//! codec, so one restatement covers all of them — and an operation added later is covered
//! without an entry anywhere.
//!
//! Everything else passes through byte for byte: a success, a refusal of a value the body DID
//! carry (which the seam above has already worded in this service's own error class), every
//! answer a handler composed, and every response rendered outside an operation's run — an
//! unroutable request, the authentication refusal, a transport failure detected up front.
//!
//! Both halves read and answer through the protocol the request is SERVED in
//! (`ErasedServiceDefinition::wire_protocol`), so a client of either protocol this service
//! declares (`awsJson1_0` and `rpcv2Cbor`, `smithy_query(query="service_info")`) is refused
//! the same way in its own envelope.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType};
use ::aws_smithy_types::body::SdkBody;
use ::service_common::error_type_locator::{shape_named, SHAPE_DISCRIMINATOR};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, OperationContext, ServerHttpProtocol, Service,
};

/// The status a request this service could not read is answered under: the caller's
/// serializer wrote a body this API cannot read, which is a fault in the request — and the
/// status the model binds to the error shape it is restated under
/// (`@httpError(400)` on `InvalidParameterValueException`).
const UNREADABLE_REQUEST_STATUS: u16 = 400;

/// The class the framework renders a codec failure under — a shape this service's model does
/// not declare at all, which is what makes an answer naming it a failure this module
/// restates rather than one of this API's own refusals.
const FRAMEWORK_VALIDATION_CLASS: &str = "ValidationException";

/// The class this module restates that failure under, named by the error shape's OWN
/// accessor — the one the framework names a handler-raised error of the same shape with, so
/// a client that matches the discriminator literally reads one class for one modelled error
/// however the refusal was reached.
const UNREADABLE_BODY_CLASS: &str =
    crate::ops::types::InvalidParameterValueException::shape_name();

/// The sentence this service states a body it could not read in.
///
/// FIXED text for the whole class: it names neither the operation, the member nor the value,
/// because nothing of the request was read — so there is nothing of the request to name.
pub const UNSERIALIZABLE_REQUEST_MESSAGE: &str =
    "The request cannot be serialized. Please check the documentation for valid request \
     format.";

/// The namespace the read-only schema below names itself in.
///
/// It stands for the READ this module performs over a RENDERED ANSWER — whose members are
/// not those of any shape of the model, but whatever the layer that rendered it wrote — so it
/// is named after the read rather than after a shape of this service.
const RENDERED_ANSWER_NAMESPACE: &str = "emulator.refusal";

/// The member a rendered error document names its error SHAPE in, typed as the string it is
/// on the wire.
static RENDERED_SHAPE: Schema = Schema::new_member(
    ShapeId::from_static(
        "emulator.refusal#RenderedError$__type",
        RENDERED_ANSWER_NAMESPACE,
        SHAPE_DISCRIMINATOR,
    ),
    ShapeType::String,
    SHAPE_DISCRIMINATOR,
    0,
);

/// The document schema a rendered answer is read through: a structure declaring THAT ONE
/// member.
///
/// A codec skips every member a schema does not declare, so this reads the error class and
/// nothing else — the sentence the layer below wrote is not read at all, since the class
/// alone decides whether this module owns the answer.
static RENDERED_ERROR: Schema = Schema::new_struct(
    ShapeId::from_static(
        "emulator.refusal#RenderedError",
        RENDERED_ANSWER_NAMESPACE,
        "RenderedError",
    ),
    ShapeType::Structure,
    &[&RENDERED_SHAPE],
);

/// Serves the modelled operation this service's routing table names for the request, exactly
/// as that table would, and restates a refusal of a body the wire could not READ
/// ([`restated_unreadable_body`]) on the way out.
///
/// It holds no operation of its own and takes no routing decision: the operation run is the
/// one the table names for the request, so the framework still owns the whole
/// deserialize → validate → handle → serialize sequence and every status, code and message it
/// answers with. The same wrapper serves EVERY operation, so the one place a refusal the
/// framework rendered outside that sequence can be seen is the one place it is restated.
#[derive(Debug, Clone, Copy)]
pub(super) struct UnreadableBodyRefusal;

impl ErasedOperation for UnreadableBodyRefusal {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The definition is read and dropped inside this one statement: the operation it
            // hands back is `Send`, the `&dyn ErasedServiceDefinition` it was read from is
            // not, so holding it across the await below would make this future non-`Send`.
            let modelled = {
                let definition = svc.definition();
                definition
                    .wire_protocol(req)
                    .protocol()
                    .routing_key(req)
                    .ok()
                    .and_then(|key| definition.routing_table().get(key))
            };
            match modelled {
                Some(operation) => {
                    let answered = operation.run(svc, req, ctx).await;
                    restated_unreadable_body(svc, req, answered)
                }
                // Unreachable through a `Service::override_operation` that claims a request
                // only when the routing table holds its key
                // (`service_common::restated_refusal::routes`); answered as the framework
                // answers an unroutable request rather than guessed at.
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    /// `None` is "defer to the modelled operation the routing key names" — which is the
    /// operation this wrapper delegates to, so its model-declared schemes decide and
    /// wrapping cannot weaken them.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}

/// `answered` as this service states a request whose body its wire could not READ: its
/// modelled `InvalidParameterValueException`, named as this service's wire names that shape
/// ([`UNREADABLE_BODY_CLASS`]), carrying [`UNSERIALIZABLE_REQUEST_MESSAGE`].
///
/// Only that one class is restated. Every other answer is returned exactly as the layer that
/// produced it wrote it — a success, a refusal of a value the body did carry (already named
/// in this service's own error class by `Service::override_refusal`), and any failure under
/// another status.
fn restated_unreadable_body(
    svc: &dyn Service,
    req: &RtRequest,
    answered: RtResponse,
) -> RtResponse {
    if answered.status().as_u16() != UNREADABLE_REQUEST_STATUS {
        return answered;
    }
    let protocol = svc.definition().wire_protocol(req).protocol();
    // An error document is built in memory by its renderer, so its bytes are readable here;
    // a streamed body is not an error document and is left alone.
    let named = answered
        .body()
        .bytes()
        .and_then(|document| rendered_error_class(protocol, document));
    if named.as_deref().map(shape_named) != Some(FRAMEWORK_VALIDATION_CLASS) {
        return answered;
    }
    let refusal = crate::ops::types::InvalidParameterValueException {
        message: Some(UNSERIALIZABLE_REQUEST_MESSAGE.to_string()),
    };
    // The class is named by the shape's OWN accessor rather than written out here: that is
    // the one the framework writes into the discriminator when a HANDLER raises the same
    // modelled shape (its `OperationError::shape_name`), so the class a client matches is the
    // one spelling this service's wire carries for that error. The envelope, the media type
    // and the protocol marker are the serving protocol's, so this refusal is
    // indistinguishable on the wire from the same error raised by a handler.
    protocol
        .serialize_error(
            &refusal,
            &crate::ops::types::SCHEMA_INVALID_PARAMETER_VALUE_EXCEPTION,
            UNREADABLE_BODY_CLASS,
            UNREADABLE_REQUEST_STATUS,
        )
        // A refusal that cannot be serialized leaves the rendered answer as it stood: the
        // class is then still the framework's, which is the state this module improves on
        // rather than a failure of its own.
        .unwrap_or(answered)
}

/// The error class `document` names in its shape discriminator, read through the codec the
/// request is SERVED in — so the one reading covers both the JSON document one protocol of
/// this service renders an answer as and the CBOR map the other does.
///
/// `None` for a document that is not that codec's object, or that names no class: a success
/// body, a streamed body, the XML of no protocol this service declares.
fn rendered_error_class(protocol: &dyn ServerHttpProtocol, document: &[u8]) -> Option<String> {
    // The codec reads a BODY, so the rendered document is handed to it as one; nothing else
    // of this probe is read, which is why it carries no header and no URI.
    let probe = RtRequest::new(SdkBody::from(document.to_vec()));
    let mut reader = protocol.deserialize_input(&probe, &RENDERED_ERROR).ok()?;
    let mut named = None;
    reader
        .read_struct(&RENDERED_ERROR, &mut |member, value| {
            named = Some(value.read_string(member)?);
            Ok(())
        })
        .ok()?;
    named
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The read declares exactly the member a rendered answer names its class in, as the
    /// string it is on the wire, under this read's own namespace — so a codec reading a
    /// document through it reads that member and nothing else.
    #[test]
    fn the_read_declares_the_shape_discriminator_alone() {
        let named: Vec<Option<&str>> = RENDERED_ERROR
            .members()
            .iter()
            .map(|member| member.member_name())
            .collect();
        assert_eq!(
            named,
            vec![Some(SHAPE_DISCRIMINATOR)],
            "case the rendered-answer schema: expected the discriminator alone, got {named:?}"
        );
        assert_eq!(
            RENDERED_SHAPE.shape_type(),
            ShapeType::String,
            "case the discriminator: expected the string it is on the wire, got {:?}",
            RENDERED_SHAPE.shape_type()
        );
        assert_eq!(
            RENDERED_ERROR.shape_id().namespace(),
            RENDERED_ANSWER_NAMESPACE,
            "case the namespace: expected this read's own, got {:?}",
            RENDERED_ERROR.shape_id().namespace()
        );
    }

    /// The class this module restates a request under is the model's own, named the ONE way
    /// this service's wire names that shape: by the shape's own accessor, which is what the
    /// framework writes for a handler-raised error of the same shape — never a name spelled
    /// out here, and never a second spelling of it.
    #[test]
    fn the_restated_class_is_named_as_the_wire_names_that_shape() {
        let schema = &crate::ops::types::SCHEMA_INVALID_PARAMETER_VALUE_EXCEPTION;
        assert_eq!(
            UNREADABLE_BODY_CLASS,
            schema.shape_id().shape_name(),
            "case the restated class: expected the modelled shape's own name, got \
             {UNREADABLE_BODY_CLASS:?}"
        );
        assert_eq!(
            shape_named(UNREADABLE_BODY_CLASS),
            UNREADABLE_BODY_CLASS,
            "case the restated class: the class is already the bare shape name, got \
             {UNREADABLE_BODY_CLASS:?}"
        );
        assert_eq!(
            schema.shape_id().namespace(),
            "com.amazonaws.computeoptimizerautomation",
            "case the restated class: expected a shape of this service's model, got {:?}",
            schema.shape_id().namespace()
        );
        assert_ne!(
            UNREADABLE_BODY_CLASS, FRAMEWORK_VALIDATION_CLASS,
            "case the restated class: the framework's own class is what is being replaced"
        );
    }
}
