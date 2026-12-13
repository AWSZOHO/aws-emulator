// SPDX-License-Identifier: CC0-1.0

//! The operations this service's DATA endpoint publishes no route for, and the answer a
//! request naming one of them gets.
//!
//! # The rule
//!
//! A model binds every operation of a service, including the ones an endpoint does not
//! actually publish yet. A request naming an operation the endpoint publishes no route for
//! never reaches that operation's code: the endpoint answers from the request line alone,
//! with its own unknown-operation answer — [`UNKNOWN_OPERATION_STATUS`], the bare
//! [`UNKNOWN_OPERATION_MESSAGE`] document under [`UNKNOWN_OPERATION_MEDIA_TYPE`], and no
//! `x-amzn-errortype`, because the answer names no modelled shape. Nothing of the request
//! appears in it, nothing is deserialized, no constraint is measured and no resource is
//! resolved — so a caller probing which features the endpoint serves can tell "this
//! operation is not published here" from "that resource does not exist", which is the one
//! thing a resource refusal cannot say.
//!
//! The answer differs from the framework's routing failure on purpose: that one is for a
//! request whose route key this service resolves to NOTHING, while these requests resolve
//! to an operation the model does bind. So the rule is applied where the service picks the
//! operation to run ([`smithy_server_runtime::Service::override_operation`]), ahead of the
//! generated routing table.
//!
//! # Which operations those are
//!
//! A fact of this service's own wire, not of its model: the model carries each of them
//! complete, with input, output and errors. [`UNPUBLISHED_DATA_OPERATIONS`] names them in
//! one place — the operations this service's recorded wire answers this way, and the
//! operations that address a resource only one of THOSE can mint, which is the same fact
//! read one step on: a route whose resource can never come into existence serves nothing,
//! and answering it with that resource's absence would dress an unpublished route as a
//! resource refusal. Nothing else is in the census: an operation whose wire shows it SERVED
//! keeps its handler, whichever resource family it belongs to.
//!
//! The names are checked against the model (the census below is read from the shipped
//! model, as [`super::endpoints`] reads the endpoint hosting an operation), so a name that
//! no longer matches an operation of this service is a failing test rather than a rule that
//! silently applies to nothing.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use aws_smithy_types::body::SdkBody;
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// The status an endpoint answers a request for an operation it publishes no route for:
/// the request named something this endpoint does not serve, which is a missing route and
/// not a request an operation read and refused (400) or a resource a caller may not reach
/// (403).
pub const UNKNOWN_OPERATION_STATUS: u16 = 404;

/// The whole message that answer carries: fixed text, with no variable part — no
/// operation, no path, no member and no value of the request reaches it.
pub const UNKNOWN_OPERATION_MESSAGE: &str = "Unknown Operation";

/// The media type that answer is announced under, parameter included: the endpoint states
/// the charset its JSON document is spelled in, where this service's modelled errors carry
/// the protocol's bare `application/json`.
pub const UNKNOWN_OPERATION_MEDIA_TYPE: &str = "application/json; charset=utf-8";

/// The operations of this service's DATA endpoint that endpoint publishes no route for:
/// the two workspace-scoped query operations whose requests its wire answers with the
/// unknown-operation document above, and the whole pipeline-execution surface.
///
/// Each is an operation of this model (`smithy_query(query="operation", operation=…)`
/// reports its `@endpoint` host prefix `data.` and its `/workspaces/{workspaceName}/…`
/// route), kept here as ONE list so no handler and no seam can answer for a published
/// route and an unpublished one differently.
///
/// The wire shows the first five answered this way. The last three are in the census
/// because each addresses ONE pipeline execution by the `pipelineExecutionId` that only
/// `StartPipelineExecution` mints: with the start unpublished, no execution can come into
/// existence, so a cancel, a re-drive or an artifacts delete of one serves nothing — and
/// reporting the execution as absent would state a resource refusal where the route itself
/// is not published.
///
/// The query operations' published siblings — `StartQuery`, which mints a query,
/// `ListQueries` and `GetQueryResults`, which report the queries it minted — are
/// deliberately NOT here: this service's wire does not show them answered this way, and an
/// operation is unpublished only on that evidence or on the one derived above.
pub const UNPUBLISHED_DATA_OPERATIONS: [&str; 8] = [
    "CancelQuery",
    "DescribeQuery",
    "DescribePipelineExecution",
    "ListPipelineExecutions",
    "StartPipelineExecution",
    "CancelPipelineExecution",
    "RedrivePipelineExecution",
    "DeletePipelineExecutionArtifacts",
];

/// Whether `operation` — the routing key this service's protocol resolved for a request,
/// which for `restJson1` is the operation's own name — names an operation this endpoint
/// publishes no route for.
#[must_use]
pub fn is_unpublished(operation: &str) -> bool {
    UNPUBLISHED_DATA_OPERATIONS.contains(&operation)
}

/// The endpoint's unknown-operation answer: the status, the fixed message as a one-member
/// JSON document, and the media type that document is announced under.
///
/// Built here rather than through the framework's error renderer because that renderer
/// answers a MODELLED error — a code in the body and an `x-amzn-errortype` header naming
/// the shape — and this answer names no shape at all.
#[must_use]
pub fn unknown_operation_response() -> RtResponse {
    let document = ::serde_json::json!({ "message": UNKNOWN_OPERATION_MESSAGE }).to_string();
    let mut response = RtResponse::new(
        StatusCode::try_from(UNKNOWN_OPERATION_STATUS)
            .expect("the unknown-operation status is a constant"),
        SdkBody::from(document),
    );
    response
        .headers_mut()
        .insert("content-type", UNKNOWN_OPERATION_MEDIA_TYPE);
    response
}

/// What this service serves a request naming an operation its endpoint publishes no route
/// for, as the one [`ErasedOperation`] [`super::EmulatedService::override_operation`] hands
/// back for such a request.
///
/// Stateless: the answer is computed from nothing at all, and nothing handed to `run` is
/// read or written — no stored state of this service is touched for a request no route
/// serves.
#[derive(Debug, Clone, Copy)]
pub struct UnpublishedOperation;

impl ErasedOperation for UnpublishedOperation {
    fn run<'r>(
        &'r self,
        _svc: &'r dyn Service,
        _req: &'r RtRequest,
        _ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        service_common::served_future::answered(unknown_operation_response())
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` defers to the modelled operation the request's routing key names, so a
        // request for an unpublished route is signed exactly as this model declares it:
        // answering one cannot weaken any scheme.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every name in the census is an operation THIS model binds, and the model
    /// hosts each of them on the data endpoint — so the census cannot drift into naming
    /// something that never routes.
    #[test]
    fn the_census_names_data_endpoint_operations_of_this_model() {
        for operation in UNPUBLISHED_DATA_OPERATIONS {
            let input = format!("{operation}Request");
            let prefix = super::super::endpoints::host_prefix_of_input(&input);
            assert_eq!(
                prefix,
                Some(super::super::endpoints::DATA_ENDPOINT_PREFIX),
                "case {operation:?}: the census must name an operation this model hosts on \
                 the data endpoint, got {prefix:?} for its input shape {input:?}"
            );
        }
    }

    /// RULE: the census answers for exactly the operations it names, and for nothing else.
    ///
    /// The rows are every censused operation, plus the neighbouring operations of the same
    /// two route families that the wire shows served, plus this service's other endpoints'
    /// operations.
    #[test]
    fn only_a_censused_operation_is_unpublished() {
        // (case, the routing key, whether the endpoint publishes no route for it)
        let rows: [(&str, &str, bool); 15] = [
            ("the query cancel", "CancelQuery", true),
            ("the query read", "DescribeQuery", true),
            ("the execution read", "DescribePipelineExecution", true),
            ("the execution listing", "ListPipelineExecutions", true),
            ("the execution start", "StartPipelineExecution", true),
            ("the execution cancel", "CancelPipelineExecution", true),
            ("the execution re-drive", "RedrivePipelineExecution", true),
            (
                "the execution artifacts delete",
                "DeletePipelineExecutionArtifacts",
                true,
            ),
            ("the query start", "StartQuery", false),
            ("the query listing", "ListQueries", false),
            ("the query results read", "GetQueryResults", false),
            ("the pipeline listing", "ListPipelines", false),
            ("the account-wide workspace listing", "ListWorkspaces", false),
            ("a control-plane read", "DescribeAssetModel", false),
            ("an operation of no model", "NotAnOperation", false),
        ];
        for (case, operation, unpublished) in rows {
            let answered = is_unpublished(operation);
            assert_eq!(
                answered, unpublished,
                "case {case:?}: expected is_unpublished({operation:?}) == {unpublished}, got \
                 {answered}"
            );
        }
    }

    /// RULE: the answer is the status, the fixed document and the media type above, and
    /// carries no error type naming a modelled shape.
    #[test]
    fn the_answer_is_the_fixed_document_under_its_own_media_type() {
        let response = unknown_operation_response();
        assert_eq!(
            response.status().as_u16(),
            UNKNOWN_OPERATION_STATUS,
            "expected the unknown-operation status, got {}",
            response.status().as_u16()
        );
        let body = String::from_utf8_lossy(response.body().bytes().unwrap_or_default()).to_string();
        let document: ::serde_json::Value =
            ::serde_json::from_str(&body).expect("the answer is a JSON document");
        assert_eq!(
            document,
            ::serde_json::json!({ "message": UNKNOWN_OPERATION_MESSAGE }),
            "expected the one-member fixed document, got {body}"
        );
        assert_eq!(
            response.headers().get("content-type"),
            Some(UNKNOWN_OPERATION_MEDIA_TYPE),
            "expected the endpoint's own media type, got {:?}",
            response.headers().get("content-type")
        );
        assert_eq!(
            response.headers().get("x-amzn-errortype"),
            None,
            "the answer names no modelled shape, got {:?}",
            response.headers().get("x-amzn-errortype")
        );
    }
}
