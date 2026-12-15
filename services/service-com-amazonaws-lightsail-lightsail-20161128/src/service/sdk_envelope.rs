// SPDX-License-Identifier: CC0-1.0

//! The ONE request id a response names its request by: reported in the header this
//! protocol names a request in, and stated in the WORDS of the refusals whose recorded
//! message carries the envelope Lightsail's own SDK layer puts around a failed call.
//!
//! Most refusals of this service close at their sentence. The ones that do not state the
//! envelope that layer renders — the service that answered, the status the answer carries,
//! the class it is answered under and the id the answer names its request by
//! ([`crate::scaffolded::sdk_envelope_message`]) — and an SDK hands that whole sentence to
//! its caller, so a client parsing the id out of such a message reads the same value its
//! response reports.
//!
//! That is why the id cannot be minted as the answer is rendered: it is decided as this
//! layer is entered, held in scope while the request is served
//! (`service_common::query_error_envelope`'s `answered_under_one_request_id` /
//! `served_request_id`) and reported on the way out, so the id inside a message and the id
//! in the header are one value. Nothing else about the answer changes: the request is
//! served by exactly the operation that would have served it — this service's refusal-body
//! wrapper ([`super::refusal_class::REFUSAL_BODY`]), which in turn serves the operation the
//! routing table names — and the status, the other headers and every byte of the body stay
//! with the renderer that owns them.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_common::query_error_envelope::{
    answered_under_one_request_id, with_stated_request_id_header,
};
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// The wrapper this service hands back from `Service::override_operation`.
///
/// A `static` so the reference that seam returns outlives the call, and one value for the
/// whole process because it holds nothing per service.
pub static SDK_ENVELOPE: SdkEnvelopeOperation = SdkEnvelopeOperation;

/// Serves a request under ONE request id: decided as this layer is entered, readable by a
/// handler that states it in its own words, and reported on whatever was answered.
///
/// It holds no operation of its own and makes no routing decision: the request, the
/// service and the context are handed on unchanged, so deserialization, validation, the
/// handler and every status, code and sentence of the answer stay the framework's and the
/// operation's own.
///
/// It is the one layer every response an operation of this service produced passes
/// through — a success, a modelled refusal, and a constraint refusal raised while an
/// operation was being served — so none can state an id its response does not report.
pub struct SdkEnvelopeOperation;

impl ErasedOperation for SdkEnvelopeOperation {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(answered_under_one_request_id(
            super::refusal_class::REFUSAL_BODY.run(svc, req, ctx),
            with_stated_request_id_header,
        ))
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", which is the
        // operation this layer serves: wrapping must not change which schemes sign it.
        None
    }
}
