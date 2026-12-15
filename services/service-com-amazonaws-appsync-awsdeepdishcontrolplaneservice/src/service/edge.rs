// SPDX-License-Identifier: CC0-1.0

//! The FRONT DOOR in front of this control plane: the two refusals the layer AHEAD of every
//! operation answers, before the request is routed, authorized or read.
//!
//! AppSync's control-plane endpoint is published behind the CloudFront edge, so the first
//! thing a request meets is that edge and not this service. Two classes of request never
//! reach an operation at all:
//!
//! * a request whose URI is longer than the edge accepts ([`MAX_REQUEST_URI_BYTES`]), which
//!   is answered with the edge's own HTML document under `content-type: text/html` — not
//!   with this service's `restJson1` error envelope, because no operation of this service
//!   was reached to state one ([`uri_too_long_response`]);
//! * a request whose method and path place it on NO operation of the model, which the
//!   authorization layer in front of the service cannot derive an action to authorize from,
//!   so it answers an authorization failure rather than a report that the service has yet to
//!   implement something ([`unauthorizable_request_response`]).
//!
//! Both are properties of the REQUEST LINE rather than of anything an operation owns, which
//! is why they are taken here: [`BehindTheEdge`] wraps every operation this service
//! publishes — in front of the gate IAM's decision is taken in
//! ([`super::authorization::Gated`]) — and the same reading answers the request that reached
//! no operation at all (`Service::override_routing_error`), so the door cannot be open for
//! some operations and shut for others.

use ::aws_smithy_runtime_api::http::{
    Request as RtRequest, Response as RtResponse, StatusCode,
};
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// The longest request target — the path and its query string, the part of the request line
/// that carries the URL — the edge in front of this service admits, in bytes.
///
/// Source: CloudFront's own quota for the "maximum length of a URL" it will forward, 8,192
/// bytes. It is a ceiling on what is ADMITTED, so a target of exactly that length is served
/// and one byte more is refused.
pub const MAX_REQUEST_URI_BYTES: usize = 8_192;

/// The status the edge refuses such a request with: the URI itself was too long to be
/// forwarded, rather than the body being unreadable (400) or the caller unverified (401).
const URI_TOO_LONG_STATUS: u16 = 414;

/// The detail line the edge's generated page states for a request line it would not forward:
/// the edge got no further than reading the request, so it reports the request as bad and
/// names nothing of it.
const URI_TOO_LONG_DETAIL: &str = "Bad request.";

/// How many bytes of request target `uri` carries: the path and, where there is one, the
/// `?` and the query string after it.
///
/// `aws_smithy_runtime_api::http::Request::uri` hands over whichever form arrived — the
/// origin form a server usually sees, or the absolute form an SDK given an endpoint can send
/// — so the authority is dropped first (`::service_common::request_path`) and what is
/// measured is the part that travels on the request line either way.
fn request_target_bytes(uri: &str) -> usize {
    let path = ::service_common::request_path(uri);
    let query = ::service_common::request_query(uri).map_or(0, |query| query.len() + 1);
    path.len() + query
}

/// Whether the edge would refuse `req` for the length of its URI alone.
#[must_use]
pub fn over_long_request_target(uri: &str) -> bool {
    request_target_bytes(uri) > MAX_REQUEST_URI_BYTES
}

/// The edge's answer to a request whose URI it would not forward: its own generated page,
/// announced as the HTML document it is.
///
/// The page is the tree's one CloudFront error document
/// (`::service_common::cloudfront_error_page`) — the same one the edge's own service renders
/// — carrying this failure's status and detail line. Its `Request ID` names the request the
/// edge answered: a fresh opaque token per response, 32 lowercase hex characters, the form
/// the edge stamps on a request it serves, so nothing of the refused request is echoed into
/// the page.
#[must_use]
pub fn uri_too_long_response() -> RtResponse {
    let page = ::service_common::cloudfront_error_page::generated_page(
        URI_TOO_LONG_STATUS,
        URI_TOO_LONG_DETAIL,
        &edge_request_id(),
    );
    let mut response = RtResponse::new(
        StatusCode::try_from(URI_TOO_LONG_STATUS).expect("the refusal's status is a constant"),
        SdkBody::from(page.into_bytes()),
    );
    response.headers_mut().insert(
        "content-type",
        ::service_common::cloudfront_error_page::GENERATED_PAGE_MEDIA_TYPE,
    );
    response
}

/// The identifier the edge names ONE request it answered by: an opaque token drawn fresh for
/// every response, so two refusals are distinguishable and neither carries anything of the
/// request. Rendered as 32 lowercase hex characters, which is the form this emulator's edge
/// stamps on a request it serves.
fn edge_request_id() -> String {
    ::uuid::Uuid::new_v4().simple().to_string()
}

/// The status the layer in front of this service refuses a request it could not place on an
/// operation with: the request was not authorized, rather than naming something this
/// emulator has yet to implement (501) or a resource that does not exist (404).
const UNAUTHORIZABLE_REQUEST_STATUS: u16 = 403;

/// The error class that refusal names in `x-amzn-errortype`, the header `restJson1` resolves
/// an error shape from: the decision was taken by the authorization layer ahead of the
/// service rather than by an operation, so the class is that layer's own and no shape of
/// this model stands behind it.
const UNAUTHORIZABLE_REQUEST_CODE: &str = "AccessDeniedException";

/// The whole sentence that refusal carries: fixed text naming neither the method, the URI
/// nor any operation, because the layer got as far as looking for an action to authorize and
/// no further.
const UNAUTHORIZABLE_REQUEST_MESSAGE: &str =
    "Unable to determine service/operation name to be authorized";

/// The media type that refusal's body carries: this service speaks `restJson1`, and the
/// sentence is written here rather than through a modelled error shape because the refusal is
/// made ahead of any operation.
const JSON_MEDIA_TYPE: &str = "application/json";

/// The refusal of a request that reached this service's endpoint but names no operation of
/// its model: the authorization layer's status, class and fixed sentence.
///
/// The body carries the one `message` member and nothing else — lowercase, the way the layer
/// ahead of the service writes it — and the sentence is a constant, so nothing of the request
/// is echoed back into it.
#[must_use]
pub fn unauthorizable_request_response() -> RtResponse {
    let body = ::serde_json::json!({ "message": UNAUTHORIZABLE_REQUEST_MESSAGE });
    let mut response = RtResponse::new(
        StatusCode::try_from(UNAUTHORIZABLE_REQUEST_STATUS)
            .expect("the refusal's status is a constant"),
        SdkBody::from(body.to_string()),
    );
    let headers = response.headers_mut();
    headers.insert("content-type", JSON_MEDIA_TYPE);
    headers.insert("x-amzn-errortype", UNAUTHORIZABLE_REQUEST_CODE);
    response
}

/// The edge's answer to `req`, or `None` for a request it forwards.
///
/// Read off the request line alone: nothing of the body, the caller or the operation takes
/// part, because the edge answers before any of them is reached.
#[must_use]
pub fn refused_at_the_edge(req: &RtRequest) -> Option<RtResponse> {
    over_long_request_target(req.uri()).then(uri_too_long_response)
}

/// One operation served BEHIND the front door: a request the edge would refuse is answered
/// here and the operation behind it never runs.
///
/// It holds the operation erased rather than generically, so this layer is compiled ONCE for
/// the whole service instead of once per operation it wraps, and the admitted request is
/// served by the very future the operation behind the door built
/// (`::service_common::served_future`).
pub struct BehindTheEdge {
    inner: Box<dyn ErasedOperation>,
}

impl BehindTheEdge {
    /// Serve `inner` behind the front door.
    #[must_use]
    pub fn new(inner: Box<dyn ErasedOperation>) -> Self {
        Self { inner }
    }
}

impl ErasedOperation for BehindTheEdge {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        match refused_at_the_edge(req) {
            Some(refusal) => ::service_common::served_future::answered(refusal),
            None => self.inner.run(svc, req, ctx),
        }
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The door is not an operation of its own: a request it forwards is signed as the
        // MODEL says for the operation it names.
        self.inner.auth_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the edge measures the request TARGET — the path and its query — whatever form
    /// the URI arrived in, and refuses only a target past the published maximum.
    ///
    /// The rows differ along the form the URI arrived in (origin and absolute), along where
    /// the length sits (a short target, the maximum itself, one byte past it) and along which
    /// part carries it (the path, and the query string).
    #[test]
    fn the_edge_measures_the_request_target_against_its_published_maximum() {
        let label = |len: usize| "d".repeat(len);
        // `/v1/apis/<id>/datasources/` is 26 bytes before the label below.
        let path = |len: usize| format!("/v1/apis/abc/datasources/{}", label(len));
        for (case, uri, refused) in [
            ("a short origin-form target", path(8), false),
            (
                "a short absolute-form target",
                format!("https://appsync.us-east-1.amazonaws.com{}", path(8)),
                false,
            ),
            (
                "a target of exactly the maximum",
                path(MAX_REQUEST_URI_BYTES - 25),
                false,
            ),
            (
                "a target one byte past the maximum",
                path(MAX_REQUEST_URI_BYTES - 24),
                true,
            ),
            (
                "a target one byte past the maximum in absolute form",
                format!(
                    "https://appsync.us-east-1.amazonaws.com{}",
                    path(MAX_REQUEST_URI_BYTES - 24)
                ),
                true,
            ),
            (
                "a path within the maximum whose QUERY carries it past",
                format!("/v1/apis?nextToken={}", label(MAX_REQUEST_URI_BYTES)),
                true,
            ),
        ] {
            assert_eq!(
                over_long_request_target(&uri),
                refused,
                "case {case:?}: expected the edge to {} a {}-byte target",
                if refused { "refuse" } else { "forward" },
                request_target_bytes(&uri)
            );
        }
    }

    /// RULE: the edge's refusal is its own HTML document under `text/html`, carrying the
    /// status of the refusal and naming nothing of the request but a per-response identifier.
    #[test]
    fn the_over_long_request_line_is_answered_with_the_edges_own_page() {
        let answer = uri_too_long_response();
        assert_eq!(
            answer.status().as_u16(),
            URI_TOO_LONG_STATUS,
            "case \"an over-long request line\": expected {URI_TOO_LONG_STATUS}"
        );
        assert_eq!(
            answer.headers().get("content-type"),
            Some("text/html"),
            "case \"an over-long request line\": expected the page's own media type"
        );
        let body = String::from_utf8_lossy(answer.body().bytes().unwrap_or_default()).to_string();
        for stated in [
            "<TITLE>ERROR: The request could not be satisfied</TITLE>",
            "<H1>414 ERROR</H1>",
            "<H2>The request could not be satisfied.</H2>",
            URI_TOO_LONG_DETAIL,
            "Generated by cloudfront (CloudFront)",
        ] {
            assert!(
                body.contains(stated),
                "case \"an over-long request line\": expected the page to state {stated:?}, got \
                 {body:?}"
            );
        }
        // The identifier is per response, so two refusals are distinguishable.
        let second = uri_too_long_response();
        let second = String::from_utf8_lossy(second.body().bytes().unwrap_or_default()).to_string();
        assert_ne!(
            body, second,
            "case \"two refusals\": expected each to name its own request"
        );
    }

    /// RULE: a request the layer could not place on an operation is an authorization failure
    /// carrying only the layer's fixed sentence.
    #[test]
    fn an_unplaceable_request_is_an_authorization_failure() {
        let answer = unauthorizable_request_response();
        assert_eq!(
            (
                answer.status().as_u16(),
                answer.headers().get("x-amzn-errortype")
            ),
            (
                UNAUTHORIZABLE_REQUEST_STATUS,
                Some(UNAUTHORIZABLE_REQUEST_CODE)
            ),
            "case \"a request on no operation\": expected the layer's own class"
        );
        let body = String::from_utf8_lossy(answer.body().bytes().unwrap_or_default()).to_string();
        assert_eq!(
            body,
            format!(r#"{{"message":"{UNAUTHORIZABLE_REQUEST_MESSAGE}"}}"#),
            "case \"a request on no operation\": expected the layer's one sentence"
        );
    }
}
