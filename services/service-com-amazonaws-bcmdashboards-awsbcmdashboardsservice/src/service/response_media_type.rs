// SPDX-License-Identifier: CC0-1.0

//! The media types this service's responses are announced under — there are two.
//!
//! # What the wire shows
//!
//! The model declares `aws.protocols#awsJson1_0`
//! (`smithy_query(query="service_info",model_path="services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json")`),
//! which implies `application/x-amz-json-1.0`, and the framework's renderers stamp exactly
//! that. The recorded wire of this service shows `application/x-amz-json-1.1` on the answers
//! of its dashboard, scheduled-report and resource-policy operations — their successes and
//! the errors their handlers raise about stored state alike — and the protocol-implied
//! `application/x-amz-json-1.0` on the answers of its resource-tagging operations and on a
//! refusal that reports the REQUEST ITSELF as invalid. So this service answers through two
//! announcers:
//!
//! * a front door announcing `application/x-amz-json-1.1` on what it returns: the successes
//!   of the dashboard, scheduled-report and resource-policy operations, and the modelled
//!   errors their handlers raise about stored state (a dashboard or a report that does not
//!   exist);
//! * the request validator in front of that front door, whose refusal of a member outside
//!   the constraint its shape declares announces the protocol-implied media type. So do the
//!   responses rendered in front of the service entirely — an unroutable request, a
//!   transport-level failure, the authentication refusal — and every response of the
//!   resource-tagging family, on every status.
//!
//! Which layer renders a refusal about the request is the EMULATOR's business and does not
//! change what it announces: the boundary validator refuses what the model's constraints
//! express and a handler refuses what they cannot (a name whose `@pattern` carries a
//! negative look-ahead, a pagination token this service never minted), so the predicate
//! below reads the refusal the client receives rather than the seam that produced it.
//!
//! The two lists are read on different things, each on what the wire record shows: the
//! tagging family is a fact of the OPERATION, so it is read off the routing key before the
//! walk runs, while the validator's refusal is a fact of the RESPONSE. The responses
//! rendered outside the walk reach neither list and keep what their own renderer stamped,
//! which is the protocol-implied value.
//!
//! The REQUEST side is untouched by all of it: the media type a caller sends is never
//! re-read, requests still route by `X-Amz-Target: AWSBCMDashboardsService.<Operation>`, and
//! the awsJson `1.0` and `1.1` codecs are the same JSON over the same body, so a call sent
//! under either one reads byte for byte.
//!
//! # Where the rule lives
//!
//! Not here. The mechanism — the one function that re-announces a response
//! ([`ResponseMediaType::announce`]), the operation-seam wrapper that carries it around the
//! centralized walk
//! ([`ResponseMediaTypeOperation`](service_common::response_media_type::ResponseMediaTypeOperation))
//! and the question "is this response the request validator's?"
//! ([`service_common::response_media_type::not_an_input_validation_refusal`]) — is
//! [`service_common::response_media_type`], the tree's one statement of it. This module holds
//! only what is this SERVICE's: the pair its front door announces across and which operations
//! that front door fronts, named once so every seam in [`crate::service`] reads the same
//! values. `tests/all/response_media_type.rs` pins both announcers over the wire.

use aws_smithy_runtime_api::http::Response as RtResponse;
use service_common::response_media_type::{ResponseMediaType, AWS_JSON_1_0, AWS_JSON_1_1};

/// The pair a response of this service's dashboard, scheduled-report and resource-policy
/// front door is re-announced across: the `application/x-amz-json-1.0` the model's protocol
/// trait implies — stamped by the framework's own renderers, and the ONLY value replaced —
/// and the `application/x-amz-json-1.1` that front door announces.
pub const RESPONSE_MEDIA_TYPE: ResponseMediaType =
    ResponseMediaType::new(AWS_JSON_1_0, AWS_JSON_1_1);

/// The resource-tagging operations this service models — the whole family, not a chosen few
/// (source: `smithy_query(query="list_operations")`, which binds these three and no other
/// tagging operation). Their responses are not the front door's.
const TAGGING_OPERATIONS: [&str; 3] = ["ListTagsForResource", "TagResource", "UntagResource"];

/// Whether `routing_key` — the operation name the protocol reads out of `X-Amz-Target` —
/// names an operation the dashboard front door answers for, as opposed to a resource-tagging
/// one.
pub fn fronted_by_the_dashboard_front_door(routing_key: &str) -> bool {
    !TAGGING_OPERATIONS.contains(&routing_key)
}

/// Whether `resp` is a response that front door produced, rather than one the request
/// validator in front of it answered.
///
/// The validator's is the refusal reporting the REQUEST ITSELF as invalid; everything else
/// the walk of a fronted operation answers — a success, an error about stored state, a
/// scaffold's 501 — is the front door's. The question is `service_common`'s, so this service
/// and every other one on that wire ask it the same way, and it reads the GROUND the refusal
/// states rather than the shape it is worded in.
pub fn produced_by_the_front_door(resp: &RtResponse) -> bool {
    service_common::response_media_type::not_an_input_validation_refusal(resp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_types::body::SdkBody;

    /// The front door answers for every operation this service models except the
    /// resource-tagging family.
    ///
    /// The rows are every operation the service binds (`smithy_query(query="digest")`),
    /// split into the two families, so an operation added to the model lands in one of them
    /// deliberately rather than by default.
    #[test]
    fn the_front_door_answers_for_everything_but_the_tagging_operations() {
        let tagging = ["ListTagsForResource", "TagResource", "UntagResource"];
        let fronted = [
            "CreateDashboard",
            "CreateScheduledReport",
            "DeleteDashboard",
            "DeleteScheduledReport",
            "ExecuteScheduledReport",
            "GetDashboard",
            "GetResourcePolicy",
            "GetScheduledReport",
            "ListDashboards",
            "ListScheduledReports",
            "UpdateDashboard",
            "UpdateScheduledReport",
        ];

        for operation in tagging {
            assert!(
                !fronted_by_the_dashboard_front_door(operation),
                "case {operation:?}: a resource-tagging operation is not answered by the \
                 front door, got true"
            );
        }
        for operation in fronted {
            assert!(
                fronted_by_the_dashboard_front_door(operation),
                "case {operation:?}: a dashboard, scheduled-report or resource-policy \
                 operation is answered by the front door, got false"
            );
        }
    }

    /// Which of the walk's responses the front door produced is read from the GROUND a
    /// refusal states: a refusal reporting a member of the request at fault is the request
    /// validator's, and every other response of the walk is the front door's.
    #[test]
    fn a_refusal_of_the_request_is_not_the_front_doors_response() {
        /// A response carrying `body` under `status`, as a layer of the walk renders one.
        fn answered(status: u16, body: &str) -> RtResponse {
            RtResponse::new(
                aws_smithy_runtime_api::http::StatusCode::try_from(status).expect("a status"),
                SdkBody::from(body.as_bytes().to_vec()),
            )
        }

        let cases: [(&str, RtResponse, bool); 4] = [
            ("a success", answered(200, r#"{"arn":"x"}"#), true),
            (
                "an error about stored state",
                answered(
                    400,
                    r#"{"__type":"ResourceNotFoundException","message":"x","resourceId":"y"}"#,
                ),
                true,
            ),
            (
                "the scaffold's 501",
                answered(501, r#"{"__type":"NotImplemented","message":"x"}"#),
                true,
            ),
            (
                "the refusal of a member outside its declared constraint",
                answered(
                    400,
                    r#"{"__type":"ValidationException","message":"1 validation error detected: x"}"#,
                ),
                false,
            ),
        ];

        for (case, resp, expected) in cases {
            let actual = produced_by_the_front_door(&resp);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected produced_by_the_front_door {expected}, got {actual}"
            );
        }
    }
}
