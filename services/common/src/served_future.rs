// SPDX-License-Identifier: CC0-1.0

//! The future a per-operation LAYER hands back, in ONE compiled copy for every operation it
//! serves.
//!
//! A layer a service serves its operations behind is an `ErasedOperation` wrapper generic over
//! the operation behind it, so everything inside its `run` is compiled once PER OPERATION. An
//! `async` block there is the expensive half of that: the compiler builds one future type and
//! one `poll` body for every operation the layer wraps, and a service with a hundred
//! operations carries a hundred copies of the same three lines. This emulator links every
//! service into one binary, so those copies are what that binary is made of.
//!
//! Both shapes a layer needs are stated here, taking and returning the erased
//! [`BoxFuture`] the trait already hands around, so neither is generic and each is compiled
//! ONCE for the whole workspace:
//!
//! * [`answered`], for a layer that answers the request ITSELF — a refusal it computed before
//!   the operation behind it ran, which needs no state machine at all;
//! * [`answered_through`], for a layer that serves the operation and then rewrites what it
//!   answered, which needs one await and nothing about the operation's own type.
//!
//! A layer that keeps its decision in a synchronous function (`fn refusal(&self, …) ->
//! Option<RtResponse>`, which is how every layer here already reads a request: the service
//! definition it borrows is not `Sync`, so nothing borrowed from it may be held across an
//! await) composes the two directly, and its `run` becomes a `match` that allocates no future
//! of its own for the admitted case — it hands back the one the operation behind it built.

use ::aws_smithy_runtime_api::http::Response as RtResponse;
use ::smithy_server_runtime::BoxFuture;

/// `response` as the future an `ErasedOperation::run` hands back: the answer is already
/// computed, so the future resolves to it on the first poll and holds nothing else.
pub fn answered<'r>(response: RtResponse) -> BoxFuture<'r, RtResponse> {
    Box::pin(::std::future::ready(response))
}

/// `served` — the future the operation behind a layer built — with `report` applied to what it
/// answers.
///
/// `report` is a plain function pointer rather than a closure, so this body is one copy for
/// every layer and every operation that reaches it: what a layer rewrites is data it carries,
/// not a type it is generic over.
pub fn answered_through<'r>(
    served: BoxFuture<'r, RtResponse>,
    report: fn(RtResponse) -> RtResponse,
) -> BoxFuture<'r, RtResponse> {
    Box::pin(async move { report(served.await) })
}

#[cfg(test)]
mod tests {
    use ::aws_smithy_runtime_api::http::StatusCode;
    use ::aws_smithy_types::body::SdkBody;

    use super::*;

    /// One response at `status` carrying `body`.
    fn response(status: u16, body: &str) -> RtResponse {
        RtResponse::new(
            StatusCode::try_from(status).expect("a test status"),
            SdkBody::from(body.to_string()),
        )
    }

    /// That response as a layer sees it: the status and the body text.
    fn seen(response: &RtResponse) -> (u16, String) {
        (
            response.status().as_u16(),
            String::from_utf8_lossy(response.body().bytes().unwrap_or_default()).to_string(),
        )
    }

    /// RULE: a layer's own answer is handed back byte for byte, whatever it is.
    ///
    /// The rows span what a layer answers with: a refusal, a success, and an empty body.
    #[tokio::test]
    async fn a_layers_own_answer_is_handed_back_unchanged() {
        // (case, the status, the body)
        for (case, status, body) in [
            ("a refusal", 400u16, "{\"Message\":\"refused\"}"),
            ("a success", 200, "{\"Items\":[]}"),
            ("no body at all", 204, ""),
        ] {
            let answer = answered(response(status, body)).await;
            assert_eq!(
                seen(&answer),
                (status, body.to_string()),
                "case {case:?}: expected the layer's own answer back unchanged, got {:?}",
                seen(&answer)
            );
        }
    }

    /// RULE: what the operation behind a layer answered is reported through the layer's own
    /// rewrite, exactly once.
    ///
    /// The rows span the rewrites a layer carries: one that rewrites the body, one that
    /// rewrites the status, and one that rewrites nothing.
    #[tokio::test]
    async fn the_served_answer_is_reported_through_the_layers_own_rewrite() {
        /// A rewrite that appends to the body, so a second application would be visible.
        fn noted(response: RtResponse) -> RtResponse {
            let body = String::from_utf8_lossy(response.body().bytes().unwrap_or_default())
                .to_string();
            let status = response.status();
            RtResponse::new(status, SdkBody::from(format!("{body}!")))
        }
        /// A rewrite that answers another status and keeps the body.
        fn restated(response: RtResponse) -> RtResponse {
            let body = String::from_utf8_lossy(response.body().bytes().unwrap_or_default())
                .to_string();
            RtResponse::new(
                StatusCode::try_from(400).expect("a test status"),
                SdkBody::from(body),
            )
        }
        /// A rewrite that changes nothing.
        fn unchanged(response: RtResponse) -> RtResponse {
            response
        }

        // (case, the rewrite, what the layer answers for a 200 "served")
        for (case, report, expected) in [
            ("a body the layer notes", noted as fn(RtResponse) -> RtResponse, (200u16, "served!")),
            ("a status the layer restates", restated, (400, "served")),
            ("a rewrite that changes nothing", unchanged, (200, "served")),
        ] {
            let served = answered(response(200, "served"));
            let answer = answered_through(served, report).await;
            assert_eq!(
                seen(&answer),
                (expected.0, expected.1.to_string()),
                "case {case:?}: expected {expected:?}, got {:?}",
                seen(&answer)
            );
        }
    }
}
