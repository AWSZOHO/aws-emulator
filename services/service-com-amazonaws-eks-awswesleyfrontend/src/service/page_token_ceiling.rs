// SPDX-License-Identifier: CC0-1.0

//! The refusal a request carrying a page token longer than this API's ceiling earns,
//! answered BEFORE the operation it was sent to runs.
//!
//! RULE: Amazon EKS bounds the `nextToken` a request may carry at
//! [`crate::state::MAX_NEXT_TOKEN_LEN`] characters and refuses a longer one as the
//! malformed parameter it is — 400 `InvalidParameterException`, in the sentence this API
//! states for that parameter ([`crate::state::next_token_too_long_message`]) — before it
//! asks whether the token is one it issued, so a caller is told the one thing it has to
//! act on: the value it sent cannot be carried at all.
//!
//! WHERE it is answered: the ceiling is a property of the PARAMETER rather than of any
//! one listing, so it is judged once here, for every request of this service that binds
//! a `nextToken` to its query string, rather than in each listing's own handler. The
//! member is read off the REQUEST LINE through the shared reader every pre-dispatch
//! layer of this tree reads a query-bound member with
//! ([`::service_common::bound_query_parameter`]), so this layer and the deserializer
//! that follows it cannot disagree about what the request bound. The one listing of this
//! API that takes the member in its BODY rather than in the query string judges the same
//! ceiling in its handler, through the same state function.
//!
//! It is answered AFTER the contracts that word a request's own addressing (see
//! [`super::precedence`]): a path label that names no cluster any Region could hold, and
//! a page size outside its published bounds, are refusals those layers already give, and
//! nothing here changes what a request earns from them.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::ProtocolError;
use smithy_server_runtime::{ErasedServiceDefinition, Refused};

/// The error code this service states a refused request parameter in.
const INVALID_PARAMETER_EXCEPTION: &str = "InvalidParameterException";

/// The member a paginated request carries its page token in, as every operation of this
/// API that takes one spells it (`ListAddons$nextToken`, `ListClusters$nextToken`, …).
const NEXT_TOKEN_MEMBER: &str = "nextToken";

/// The page token this request binds to [`NEXT_TOKEN_MEMBER`] in its query string, or
/// `None` when it binds none there.
fn bound_next_token(req: &RtRequest) -> Option<String> {
    let query = ::service_common::request_query(req.uri())?;
    ::service_common::bound_query_parameter(query, NEXT_TOKEN_MEMBER)
}

/// Whether the page token this request carries is past the ceiling — the question
/// [`super::request_pipeline`] asks before it hands the request on.
pub fn has_a_question(req: &RtRequest) -> bool {
    bound_next_token(req).is_some_and(|token| crate::state::next_token_too_long(&token))
}

/// The refusal such a request earns, rendered in this service's own envelope, or `None`
/// when the request carries no page token past the ceiling.
///
/// It is rendered through the same call the framework's refusal tail makes
/// (`ErasedServiceDefinition::refusal_response` with this service's chosen code and
/// message), so a parameter refused here and one the validating walk refuses are
/// indistinguishable on the wire.
pub fn refusal_response(
    definition: &dyn ErasedServiceDefinition,
    req: &RtRequest,
) -> Option<RtResponse> {
    has_a_question(req).then(|| {
        definition.refusal_response(
            ProtocolError::Invalid(Vec::new()),
            Some(Refused {
                code: INVALID_PARAMETER_EXCEPTION.to_string(),
                message: crate::state::next_token_too_long_message(),
            }),
            req,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use ::aws_smithy_types::body::SdkBody;

    use crate::state::{encode_addon_page_token, MAX_NEXT_TOKEN_LEN};

    /// A `GET <uri>` with no body.
    fn request(uri: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_method("GET").expect("the method must be valid");
        req.set_uri(uri).expect("the uri must be valid");
        req
    }

    /// RULE: only a `nextToken` past the ceiling is claimed, whatever else the query
    /// carries and whichever listing it is addressed to.
    #[test]
    fn only_a_page_token_past_the_ceiling_is_claimed() {
        let over = "9".repeat(MAX_NEXT_TOKEN_LEN + 1);
        let at = "9".repeat(MAX_NEXT_TOKEN_LEN);
        let minted = encode_addon_page_token("coredns");
        // (case, the uri, whether this layer answers it)
        let rows: Vec<(&str, String, bool)> = vec![
            ("no query string at all", "/clusters".to_string(), false),
            (
                "a query string binding no page token",
                "/clusters?maxResults=1".to_string(),
                false,
            ),
            (
                "a short token",
                "/clusters?nextToken=deadbeefdeadbeef".to_string(),
                false,
            ),
            (
                "a token at the ceiling",
                format!("/clusters?nextToken={at}"),
                false,
            ),
            (
                "a token one character past the ceiling",
                format!("/clusters?nextToken={over}"),
                true,
            ),
            (
                "that token after another member",
                format!("/clusters?maxResults=1&nextToken={over}"),
                true,
            ),
            (
                "that token before another member",
                format!("/clusters?nextToken={over}&include=all"),
                true,
            ),
            (
                "the add-on listing's own token, sent back",
                format!("/clusters/probe/addons?maxResults=1&nextToken={minted}"),
                true,
            ),
            (
                "the member spelled percent-encoded, as the deserializer reads it",
                format!("/clusters?next%54oken={over}"),
                true,
            ),
        ];

        for (case, uri, claimed) in rows {
            assert_eq!(
                has_a_question(&request(&uri)),
                claimed,
                "case {case:?}: expected has_a_question == {claimed}"
            );
        }
    }
}
