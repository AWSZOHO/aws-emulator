// SPDX-License-Identifier: CC0-1.0

//! The seam that lets the ASSESSMENT FINDINGS listing read the page size it was asked
//! for itself.
//!
//! # Why a seam in front of the walk
//!
//! The framework's centralized walk is deserialize -> validate -> handle, and the
//! validate step enforces the `@range` the model declares on `MaxResults` before any
//! handler runs, in the service's generic wording. So no handler can state the
//! interval that member declares, and none can serve the one value outside it this
//! listing serves — zero, which names no page at all rather than a page of a size
//! ([`crate::state::SubmittedPageSize`]).
//!
//! So a page size this listing does not serve as asked is taken OFF the request line
//! this seam hands the walk — one the listing refuses, and the one that names no page
//! at all, which the walk would refuse just the same — and the handler reads what the
//! caller actually asked for off its own request parts, judges it by that one rule,
//! and states the refusal or serves the page. Nothing else about the request changes:
//! the path, the method, the headers, the body and every other query pair are carried
//! over byte for byte, and a request whose page size this listing does serve as asked
//! is handed to the walk exactly as it arrived.
//!
//! WHICH page sizes are served, and the sentence a refused one earns, are not here:
//! they are the service's rule, stated once in [`crate::state`]'s page-size module,
//! so this seam and the handler behind it cannot drift apart.

use std::marker::PhantomData;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{BoxFuture, ErasedOperation, Operation, OperationContext, Service};

/// The request the walk is handed for one call.
enum Served {
    /// This one instead of the one that arrived: its page size is one the listing
    /// does not serve as asked, so the member is dropped and the handler answers it.
    /// Boxed because a request is much the larger of the two.
    Rewritten(Box<RtRequest>),
    /// Nothing to do: the walk serves the request as it arrived.
    AsItArrived,
}

/// What this seam makes of `req` for the operation `O`, before the walk sees it.
///
/// A request this emulator cannot rebuild is traced and left as it arrived, because
/// it is the one path where the reading is not applied.
fn served_request<O: Operation>(req: &RtRequest) -> Served {
    let Some((path, query)) = req.uri().split_once('?') else {
        return Served::AsItArrived;
    };
    if !crate::state::submitted_page_size(Some(query), O::INPUT_SCHEMA)
        .kept_from_the_modelled_walk()
    {
        return Served::AsItArrived;
    }
    let served = query_without(query, crate::state::MAX_RESULTS_MEMBER);
    let Some(mut rebuilt) = req.try_clone() else {
        ::tracing::warn!(
            operation = O::NAME,
            "a page size was left for the modelled walk to refuse: the request cannot be rebuilt"
        );
        return Served::AsItArrived;
    };
    let target = if served.is_empty() {
        path.to_string()
    } else {
        format!("{path}?{served}")
    };
    match rebuilt.set_uri(target) {
        Ok(()) => Served::Rewritten(Box::new(rebuilt)),
        Err(_) => {
            ::tracing::warn!(
                operation = O::NAME,
                "a page size was left for the modelled walk to refuse: the rewritten URI does \
                 not parse"
            );
            Served::AsItArrived
        }
    }
}

/// `query` with every pair that binds `member` left out, and every other pair byte
/// for byte as the client wrote it.
///
/// The NAME is compared decoded, the way the protocol's own query deserializer binds
/// a member (`service_common::bound_query_parameter`), so whichever spelling the
/// client wrote the parameter in is the one dropped.
fn query_without(query: &str, member: &str) -> String {
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            let (name, _value) = pair.split_once('=').unwrap_or((pair, ""));
            ::smithy_server_runtime::percent_decode(name) != member
        })
        .collect();
    kept.join("&")
}

/// Serves `O` with its page size left to the handler, and hands every other request
/// to the generated walk untouched.
///
/// Generic over the OPERATION, not over this service: the member to read, the
/// interval to read it against and the name the dispatch is keyed by are the
/// operation's own, read off its `impl Operation` (`O::INPUT_SCHEMA`, `O::NAME`),
/// so this seam reads exactly what the generated walk would and cannot drift from
/// the model.
pub(crate) struct PageSizeOrder<O>(pub(crate) PhantomData<O>);

impl<O: Operation> ErasedOperation for PageSizeOrder<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let served = served_request::<O>(req);
            let walked = match &served {
                Served::Rewritten(rebuilt) => rebuilt,
                Served::AsItArrived => req,
            };
            // Reached through the routing table rather than through
            // `override_operation`, which would route straight back here — and that
            // table is the AUDITED one, so the call is recorded exactly as every
            // other call of this service is.
            match svc.definition().routing_table().get(O::NAME) {
                Some(operation) => operation.run(svc, walked, ctx).await,
                // Unreachable: the generated table holds every modelled operation of
                // this service under its own name.
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    /// No scheme of its own, so the router verifies the request against the MODELLED
    /// operation's schemes: this seam changes which request line the walk reads, not
    /// how the request is authenticated.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::aws_smithy_types::body::SdkBody;

    /// The operation this seam serves, as the service wires it.
    type Findings = crate::ops::list_assessment_findings::ListAssessmentFindings<
        ::engine::InMemoryEngine,
    >;

    /// A request for `uri`, as the router hands one to an operation.
    fn request(uri: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_uri(uri).expect("a target the test states");
        req
    }

    /// How a case was served, as a string the assertion can name.
    fn served_as(served: &Served) -> String {
        match served {
            Served::Rewritten(req) => format!("rewritten: {}", req.uri()),
            Served::AsItArrived => "as it arrived".to_string(),
        }
    }

    /// RULE: only a page size this listing does not serve AS ASKED — one it refuses,
    /// and the zero that names no page at all — is taken off the request line the
    /// walk reads; every other request line is handed on byte for byte.
    ///
    /// The rows differ along where the asked-for size sits relative to the declared
    /// interval, the form the value takes, and the other pairs the request carries.
    #[test]
    fn only_a_page_size_the_listing_does_not_serve_is_left_to_the_handler() {
        let findings = "/v1/clusters/c/assessments/a/findings";
        // (case, the target, how it is served)
        let rows: Vec<(&str, String, String)> = vec![
            (
                "above the declared maximum",
                format!("{findings}?maxResults=501"),
                format!("rewritten: {findings}"),
            ),
            (
                "zero, which names no page at all",
                format!("{findings}?maxResults=0"),
                format!("rewritten: {findings}"),
            ),
            (
                "negative",
                format!("{findings}?maxResults=-1"),
                format!("rewritten: {findings}"),
            ),
            (
                "outside it, beside the pairs the listing binds",
                format!("{findings}?severity=HIGH&maxResults=0&nextToken=a"),
                format!("rewritten: {findings}?severity=HIGH&nextToken=a"),
            ),
            (
                "at the declared maximum",
                format!("{findings}?maxResults=500"),
                "as it arrived".to_string(),
            ),
            (
                "at the declared minimum",
                format!("{findings}?maxResults=1"),
                "as it arrived".to_string(),
            ),
            (
                "a value that is no page size at all",
                format!("{findings}?maxResults=abc"),
                format!("rewritten: {findings}"),
            ),
            (
                "wider than the member's own type, and still past the maximum",
                format!("{findings}?maxResults=2147483648"),
                format!("rewritten: {findings}"),
            ),
            (
                "no page size bound at all",
                format!("{findings}?nextToken=a"),
                "as it arrived".to_string(),
            ),
            (
                "no query at all",
                findings.to_string(),
                "as it arrived".to_string(),
            ),
        ];

        for (case, uri, expected) in rows {
            let served = served_as(&served_request::<Findings>(&request(&uri)));
            assert_eq!(
                served, expected,
                "case {case:?}: expected the request served as {expected:?}, got {served:?}"
            );
        }
    }
}
