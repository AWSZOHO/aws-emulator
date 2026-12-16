// SPDX-License-Identifier: CC0-1.0

//! What this endpoint answers a call it can reach no authorization verdict for.
//!
//! The layer in front of this service decides WHO is calling and whether that caller may make
//! the call, before the application is reached — before the request's body is validated
//! against the model and before any handler runs. A call that layer does not pass is answered
//! by the layer itself, with its own answer rather than with any error this service's model
//! declares: HTTP 401, the wire code `UnauthorizedException` in `x-amzn-errortype` and the one
//! fixed sentence `Unauthorized` under a lowercase `message`, with nothing of the request in
//! the body — a refusal of the CALLER names no member, no value and no resource.
//!
//! The status, the code and the sentence are the workspace's one statement of that refusal
//! ([`::service_common::front_door::unauthorized_response`]); what this module adds is the
//! shape the pre-dispatch seam needs — one borrowed [`ErasedOperation`] that answers it, so a
//! request refused there is answered without the operation it named ever running.
//!
//! WHICH calls those are is decided elsewhere, by the stages that read the request: the
//! emulator verifies every signature centrally and a service never checks one itself ([`super`]
//! serves this service's definition wrapped in the refusal that layer's verdict earns), and the
//! resources a call is authorized AGAINST are the ones the request names
//! ([`super::searched_resources`]).
//!
//! Stateless: the answer is computed from nothing at all, and nothing this is handed is read
//! or written — a refused call changes nothing a later caller sees.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// The refusal above, as the one [`ErasedOperation`] this service hands back from its
/// pre-dispatch seam ([`smithy_server_runtime::Service::override_operation`]) for a call it
/// can reach no authorization verdict for.
#[derive(Debug, Clone, Copy)]
pub(super) struct UnauthorizedCaller;

impl ErasedOperation for UnauthorizedCaller {
    fn run<'r>(
        &'r self,
        _svc: &'r dyn Service,
        _req: &'r RtRequest,
        _ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        ::service_common::served_future::answered(
            ::service_common::front_door::unauthorized_response(),
        )
    }

    /// The modelled auth schemes of the operation the routing key names: answering for a call
    /// this stage refused must not change which schemes sign it, and `None` is "defer to that
    /// operation".
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}
