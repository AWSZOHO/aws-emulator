// SPDX-License-Identifier: CC0-1.0

//! The refusal the ACCESS MANAGEMENT and EKS Pod Identity reads answer a page size outside
//! their published bounds with, answered BEFORE the operation it was sent to runs.
//!
//! RULE: Amazon EKS words a page-size refusal per OPERATION — the reads of this API's access
//! entries and access policies and of its EKS Pod Identity associations state the published
//! bounds as `maxResults must be a number between <min> and <max>.`, where the listings of
//! the account's clusters and of the resources inside one state `maxResults needs to be
//! between <min> and <max>` for the same defect — so which sentence a request earns is a fact
//! about the operation it was sent to, not about the member
//! ([`super::parameter_contract::page_size_message`] owns that division, and
//! [`crate::state::max_results_number_range_message`] the sentence itself).
//!
//! WHERE it is answered: the per-service message seam the validating walk calls
//! ([`crate::service::EmulatedService::override_refusal`]) is handed the violations and no
//! operation identity, so it can state only one of the two sentences; the listings whose
//! refusal also carries other members of the payload are worded in the per-operation layer
//! beside this one ([`super::precedence`]). These four reads need neither — nothing of the
//! refusal but the sentence changes — so the page size is read off the REQUEST LINE through
//! the shared reader every pre-dispatch layer of this tree reads a query-bound member with
//! ([`::service_common::bound_query_parameter`]), exactly as the sibling layer reads the page
//! token ([`super::page_token_ceiling`]), and no input is deserialized to see it.
//!
//! It is answered BEFORE the page token's own ceiling and before the cluster the request is
//! addressed to: `maxResults` travels in the query string (`@httpQuery`), so it is part of
//! the request's own addressing, which this API judges first (see [`super::precedence`] for
//! the order).
//!
//! A value that is no `maxResults` at all is NOT claimed: the member is modelled as an
//! integer, so text the framework's own deserializer cannot read as one keeps the framework's
//! refusal of it rather than being told a range it never named a value in.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::ProtocolError;
use smithy_server_runtime::{ErasedServiceDefinition, Refused};

/// The error code this service states a refused request parameter in.
const INVALID_PARAMETER_EXCEPTION: &str = "InvalidParameterException";

/// The member a paginated request carries its page size in, as every operation of this API
/// that takes one spells it (`ListAccessEntries$maxResults`, `ListAccessPolicies$maxResults`,
/// …).
const MAX_RESULTS_MEMBER: &str = "maxResults";

/// The page size this request binds to [`MAX_RESULTS_MEMBER`] in its query string, as the
/// modelled integer it is — `None` when it binds none there and when what it binds is not a
/// value the framework's deserializer would read as that integer.
fn bound_page_size(req: &RtRequest) -> Option<i32> {
    let query = ::service_common::request_query(req.uri())?;
    ::service_common::bound_query_parameter(query, MAX_RESULTS_MEMBER)?
        .parse::<i32>()
        .ok()
}

/// The sentence the operation `key` names states for the page size this request asks for, or
/// `None` when that operation states none of its own, when the request binds no page size,
/// and when the page size is inside the bounds the model publishes for the member.
fn refusal_message(key: &str, req: &RtRequest) -> Option<String> {
    if !super::parameter_contract::states_the_number_range_page_size(key) {
        return None;
    }
    let asked = i64::from(bound_page_size(req)?);
    let inside = (crate::state::MIN_LIST_MAX_RESULTS..=crate::state::MAX_LIST_MAX_RESULTS)
        .contains(&asked);
    (!inside).then(|| super::parameter_contract::page_size_message(key))
}

/// The refusal such a request earns, rendered in this service's own envelope, or `None`
/// when this layer has no answer for it.
///
/// It is rendered through the same call the framework's refusal tail makes
/// (`ErasedServiceDefinition::refusal_response` with this service's chosen code and
/// message), so a page size refused here and one the validating walk refuses are
/// indistinguishable on the wire.
pub fn refusal_response(
    definition: &dyn ErasedServiceDefinition,
    key: &str,
    req: &RtRequest,
) -> Option<RtResponse> {
    let message = refusal_message(key, req)?;
    Some(definition.refusal_response(
        ProtocolError::Invalid(Vec::new()),
        Some(Refused {
            code: INVALID_PARAMETER_EXCEPTION.to_string(),
            message,
        }),
        req,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    use ::aws_smithy_types::body::SdkBody;

    use crate::state::{MAX_LIST_MAX_RESULTS, MIN_LIST_MAX_RESULTS};

    /// A `GET <uri>` with no body.
    fn request(uri: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_method("GET").expect("the method must be valid");
        req.set_uri(uri).expect("the uri must be valid");
        req
    }

    /// RULE: only a page size outside the published bounds, on one of the reads that state
    /// this sentence, is claimed — and the sentence it earns is that operation's.
    #[test]
    fn only_the_reads_that_state_this_sentence_are_claimed() {
        let over = MAX_LIST_MAX_RESULTS + 1;
        let under = MIN_LIST_MAX_RESULTS - 1;
        // (case, the operation, the uri, whether this layer answers it)
        let rows: Vec<(&str, &str, String, bool)> = vec![
            (
                "an access-entry read one past the maximum",
                "ListAccessEntries",
                format!("/clusters/a/access-entries?maxResults={over}"),
                true,
            ),
            (
                "an access-policy read one below the minimum",
                "ListAccessPolicies",
                format!("/access-policies?maxResults={under}"),
                true,
            ),
            (
                "a pod identity read at a negative page size",
                "ListPodIdentityAssociations",
                format!("/clusters/a/pod-identity-associations?maxResults={}", -over),
                true,
            ),
            (
                "an associated-policy read past the maximum, after another member",
                "ListAssociatedAccessPolicies",
                format!("/clusters/a/access-entries/p/access-policies?nextToken=t&maxResults={over}"),
                true,
            ),
            (
                "the same read at the published maximum",
                "ListAccessEntries",
                format!("/clusters/a/access-entries?maxResults={MAX_LIST_MAX_RESULTS}"),
                false,
            ),
            (
                "the same read at the published minimum",
                "ListAccessEntries",
                format!("/clusters/a/access-entries?maxResults={MIN_LIST_MAX_RESULTS}"),
                false,
            ),
            (
                "the same read binding no page size at all",
                "ListAccessEntries",
                "/clusters/a/access-entries".to_string(),
                false,
            ),
            (
                "the same read binding a page size that is no integer",
                "ListAccessEntries",
                "/clusters/a/access-entries?maxResults=many".to_string(),
                false,
            ),
            (
                "a listing that states the other sentence, past the same maximum",
                "ListNodegroups",
                format!("/clusters/a/node-groups?maxResults={over}"),
                false,
            ),
            (
                "an operation that pages nothing",
                "DescribeAddonVersions",
                format!("/addons/supported-versions?maxResults={over}"),
                false,
            ),
        ];

        for (case, operation, uri, claimed) in rows {
            let answered = refusal_message(operation, &request(&uri));
            assert_eq!(
                answered.is_some(),
                claimed,
                "case {case:?} ({operation}): expected claimed == {claimed}, got {answered:?}"
            );
            if claimed {
                assert_eq!(
                    answered.as_deref(),
                    Some(crate::state::max_results_number_range_message().as_str()),
                    "case {case:?} ({operation}): expected this family's sentence, got \
                     {answered:?}"
                );
            }
        }
    }
}
