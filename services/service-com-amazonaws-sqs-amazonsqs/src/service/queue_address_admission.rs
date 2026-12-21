// SPDX-License-Identifier: CC0-1.0

//! The QUEUE ADDRESS ADMISSION in front of every request this endpoint serves: whether the
//! queue a request addresses is one this endpoint holds at all.
//!
//! A `QueueUrl` is the queue's whole ADDRESS — the endpoint it is served by and the
//! `/<accountId>/<QueueName>` path naming it ([`crate::state::queue_addressing`]) — so a
//! request carrying one is a request ABOUT the queue it resolves to, exactly as a REST request
//! is about the resource in its path. Resolving that address therefore comes before anything
//! the request carries is judged, and it is decided here, in the two wrappers every request
//! this service claims passes through ([`super::QueryCompatibleErrors`] for the JSON request
//! form and [`super::query_protocol::QueryServedApi`] for the AWS Query one), rather than in
//! each handler: a request naming no queue of this endpoint is refused for the queue whatever
//! else it got wrong, so a caller polling a queue that is gone is told the queue is gone and
//! not that one of its parameters needs fixing.
//!
//! RECORDED: a receive against a url naming no queue AND carrying a batch size outside the
//! range that member publishes is refused for the QUEUE, and so is a read of one queue's
//! attributes naming an attribute that does not exist beside a url naming no queue — two
//! operations and two classes of value fault, each answered for the address.
//!
//! The refusal itself is the one every operation that resolves a `QueueUrl` already answers
//! ([`crate::state::unresolved_queue_address`], and
//! [`crate::state::unresolved_send_address`] for the operations that deliver a message to the
//! queue the address names): `QueueDoesNotExist` for an address whose queue
//! is absent and `InvalidAddress` for a value that is no queue address of this endpoint, each
//! with that classification's own sentence. Nothing about the answer changes by being decided
//! here — only WHEN it is decided — and each handler keeps resolving its own url, since a
//! handler is what serves a request whose queue IS there.
//!
//! A READ of the queue store and of nothing else: a refused request reaches no handler, so it
//! takes nothing out of a queue, stores nothing and counts for nothing.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::OperationContext;

/// The modelled class this endpoint refuses a value that is no queue address of this endpoint
/// with, whose qualified shape id and legacy query code are both read off the model
/// ([`super::modelled_query_error_code`]), exactly as every other class of this
/// `awsQueryCompatible` endpoint is named.
const INVALID_ADDRESS: &str = "InvalidAddress";

/// The status each of the two classes carries, as this service's model binds it: `InvalidAddress`
/// is "HTTP 404" and `QueueDoesNotExist` "HTTP 400" (the `@httpError` each error shape declares,
/// restated in every `src/ops` header that binds them).
const INVALID_ADDRESS_STATUS: u16 = 404;
const QUEUE_DOES_NOT_EXIST_STATUS: u16 = 400;

/// The answer a request addressing a queue this endpoint does not hold is given, or `None`
/// when it addresses one it holds — and for a request that addresses no address at all, which
/// has no address to resolve (an account-wide listing, a create, a lookup by name, a message
/// movement task named by ARN).
///
/// `operation` is the operation the request named, as the wrapper that called this already
/// resolved it through the protocol's own routing key: WHICH refusal an unresolved address
/// earns is the operation's own ([`crate::state::delivers_to_the_addressed_queue`]).
pub(super) fn refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    req: &RtRequest,
    ctx: &OperationContext<'_>,
    operation: Option<&str>,
) -> Option<RtResponse> {
    let addressed = addressed_queue_url(req)?;
    // A queue url resolves in the region the request addressed: the same url against another
    // region's endpoint names that region's queue of the same name, and nothing at all where
    // it holds none — the reading every handler of this service resolves its own url with.
    let region = crate::state::request_region(ctx.parts());
    let store = crate::state::service_state(engine)?;
    let holds = store.lock().queue_by_url(&region, &addressed).is_some();
    if holds {
        return None;
    }
    Some(refusal_response(req, &addressed, ctx.parts(), operation))
}

/// The `QueueUrl` the request SUPPLIED, read out of the body the request arrived in, or `None`
/// when it carries no such member at all.
///
/// Read ahead of the codec rather than through it, because this decision is taken before any
/// input is deserialized: the JSON wire's document names the member as the model spells it
/// (`super::QUEUE_URL_MEMBER`), and the AWS Query form binds it as one form field of the same
/// name, read with the decoding that protocol's own deserializer binds a member with
/// (`::aws_smithy_schema_server::parse_form_urlencoded`). A body neither reading can read
/// supplies no address, which is the `None` that leaves the request to its operation.
fn addressed_queue_url(req: &RtRequest) -> Option<String> {
    let body = req.body().bytes()?;
    if super::query_protocol::addresses_the_query_api(req) {
        return ::aws_smithy_schema_server::parse_form_urlencoded(body)
            .into_iter()
            .find(|(name, _)| name == super::QUEUE_URL_MEMBER)
            .map(|(_, value)| value);
    }
    ::serde_json::from_slice::<::serde_json::Value>(body)
        .ok()?
        .get(super::QUEUE_URL_MEMBER)?
        .as_str()
        .map(str::to_string)
}

/// That refusal as this endpoint answers it: the class, the status and the sentence this
/// service's ONE classification of an unresolved address gives it
/// ([`crate::state::unresolved_queue_address`]), in the error envelope of the request form the
/// request ARRIVED in — the AWS Query form's XML document, restated in the serialization such
/// a caller asked for ([`super::query_json::answered_as_asked`]), or the JSON wire's own with
/// this endpoint's envelope completed on it ([`super::completing_the_envelope`], which states
/// the class in full and reports its legacy query code beside it).
fn refusal_response(
    req: &RtRequest,
    url: &str,
    parts: &::http::request::Parts,
    operation: Option<&str>,
) -> RtResponse {
    use crate::state::UnresolvedQueueAddress;

    let unresolved = match operation {
        Some(operation) if crate::state::delivers_to_the_addressed_queue(operation) => {
            crate::state::unresolved_send_address(url, parts)
        }
        _ => crate::state::unresolved_queue_address(url, parts),
    };
    let (class, status, message) = match unresolved {
        UnresolvedQueueAddress::NotForThisEndpoint(error) => (
            INVALID_ADDRESS,
            INVALID_ADDRESS_STATUS,
            error.message.unwrap_or_default(),
        ),
        UnresolvedQueueAddress::NoSuchQueue(error) => (
            super::QUEUE_DOES_NOT_EXIST,
            QUEUE_DOES_NOT_EXIST_STATUS,
            error.message.unwrap_or_default(),
        ),
    };
    if super::query_protocol::addresses_the_query_api(req) {
        // The AWS Query vocabulary knows the class by the legacy code the model binds to it,
        // which is what that document's `<Code>` states.
        let code = super::modelled_query_error_code(class).unwrap_or(class);
        let body = ::aws_smithy_schema_server::query_error_body(false, code, &message);
        let mut resp = rendered(status, body);
        let _ = resp.headers_mut().try_insert("content-type", "text/xml");
        return super::query_json::answered_as_asked(req, resp);
    }
    let body = ::serde_json::json!({ "__type": class, "message": message }).to_string();
    let mut resp = rendered(status, body);
    let _ = resp
        .headers_mut()
        .try_insert("content-type", super::JSON_CONTENT_TYPE);
    let answered = super::completing_the_envelope(resp);
    ::service_common::query_error_envelope::with_request_id_header(answered)
}

/// One refusal document as a response carrying `status`.
fn rendered(status: u16, body: String) -> RtResponse {
    RtResponse::new(
        aws_smithy_runtime_api::http::StatusCode::try_from(status)
            .expect("a modelled error's status is a status code"),
        aws_smithy_types::body::SdkBody::from(body),
    )
}
