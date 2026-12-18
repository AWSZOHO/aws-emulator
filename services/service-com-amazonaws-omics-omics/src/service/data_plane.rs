// SPDX-License-Identifier: CC0-1.0

//! The layer every modelled operation of this service is served through, and the media type
//! this API's READ/WRITE DATA PLANE labels a stored file's bytes with.
//!
//! # Why a layer at all
//!
//! Two of this service's answers depend on WHICH operation the request addressed, and neither
//! seam that produces them is handed the request:
//!
//! * a boundary refusal is worded by the plane that serves the operation
//!   ([`super::planes`]), and `Service::override_refusal` sees the violations alone;
//! * the two reads whose body is a stored file's bytes are labelled with the media type this
//!   API's storage endpoint announces rather than with the one the payload's blob implies
//!   ([`super::payload_media_type`]).
//!
//! A third needs the whole rendered response: this API's tagging plane answers a resource its
//! ARN resolves to and this service does not hold with the modelled `ValidationException` at
//! the NOT-FOUND status ([`crate::state::TAGGING_RESOURCE_NOT_FOUND_STATUS`]), a pair no
//! `@httpError` expresses, so the status is restated once the walk has rendered that error
//! ([`answered_as_this_api_answers_it`]).
//!
//! None of the plumbing that closes that gap is this service's:
//! [`service_common::restated_refusal`] is the fleet's one home for it, and
//! [`SERVED_OPERATION_LAYER`] is its wrapper, handed back from `Service::override_operation`
//! for every request this service's routing table names an operation for. It serves that very
//! operation — so the framework keeps the whole deserialize → validate → handle → serialize
//! walk and every status, code and word it answers with — with the served operation in scope
//! for the run, read back by [`super::planes`] when the refusal seam is asked for the words.
//!
//! It is NOT a re-route and it holds no operation of its own: the operation it delegates to is
//! the one the generated routing table names for the request.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use service_common::restated_refusal::{served_operation, RestatedRefusalOperation};

/// `resp` as this service answers it, for a request the layer below served: the media type
/// this API's storage endpoint labels a stored file's bytes with, on the two reads that
/// answer with one ([`super::payload_media_type`]), and the status this API's tagging plane
/// answers a missing resource at, on the refusal that noted those words
/// ([`crate::state::tagging_resource_not_found`]).
///
/// Every other answer — every status, header and body byte of it — is handed back exactly as
/// the walk rendered it: `noted` is empty unless this service's own code put the words there,
/// and the media type is replaced only on a blob payload the renderer labelled from its type.
fn answered_as_this_api_answers_it(
    req: &RtRequest,
    resp: RtResponse,
    noted: Option<String>,
) -> RtResponse {
    let resp = at_the_tagging_planes_not_found_status(resp, noted.as_deref());
    match served_operation() {
        Some(served) if super::payload_media_type::answers_with_a_file_payload(&served) => {
            super::payload_media_type::ANNOUNCED_FILE_PAYLOAD.announce_for(req, resp)
        }
        _ => resp,
    }
}

/// `resp` at the status this API's tagging plane answers a missing resource at, when `noted`
/// says that is the refusal the walk rendered; `resp` untouched otherwise.
///
/// Only the status line moves: the error code, the message and every header the renderer wrote
/// are the modelled ones, which is what makes this a status the model cannot express rather
/// than an answer written here.
fn at_the_tagging_planes_not_found_status(mut resp: RtResponse, noted: Option<&str>) -> RtResponse {
    if noted != Some(crate::state::TAGGING_RESOURCE_NOT_FOUND_MESSAGE) {
        return resp;
    }
    if let Ok(status) = StatusCode::try_from(crate::state::TAGGING_RESOURCE_NOT_FOUND_STATUS) {
        *resp.status_mut() = status;
    }
    resp
}

/// The layer every modelled operation of this service is served through: the fleet's wrapper,
/// which puts the served operation in scope for the whole run and answers what that run
/// rendered through [`answered_as_this_api_answers_it`].
///
/// A `static` so the reference `Service::override_operation` hands back outlives the call, and
/// one value for the whole process because the wrapper holds nothing per service but that one
/// function.
pub(crate) static SERVED_OPERATION_LAYER: RestatedRefusalOperation =
    RestatedRefusalOperation::new(answered_as_this_api_answers_it);

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_types::body::SdkBody;

    /// One rendered response at `status`.
    fn response(status: u16) -> RtResponse {
        RtResponse::new(
            StatusCode::try_from(status).expect("a test status"),
            SdkBody::from("{}"),
        )
    }

    /// Outside a served operation there is no operation's wording or labelling to apply — the
    /// refusal the router raises before an operation is reached.
    #[tokio::test]
    async fn no_served_operation_names_no_operation_at_all() {
        assert!(
            served_operation().is_none(),
            "expected no served operation outside a served request"
        );
    }

    /// RULE: only the refusal that noted the tagging plane's missing-resource words is
    /// answered at that plane's not-found status; every other answer keeps the status the walk
    /// rendered.
    #[test]
    fn only_the_tagging_planes_missing_resource_refusal_is_restated() {
        // (the words noted for the request, the status the walk rendered, the status answered)
        let rows: &[(Option<&str>, u16, u16)] = &[
            (
                Some(crate::state::TAGGING_RESOURCE_NOT_FOUND_MESSAGE),
                400,
                crate::state::TAGGING_RESOURCE_NOT_FOUND_STATUS,
            ),
            (Some("some other refusal of this service"), 400, 400),
            (None, 400, 400),
            (None, 204, 204),
            (None, 200, 200),
        ];
        for (noted, rendered, expected) in rows {
            let answered = at_the_tagging_planes_not_found_status(response(*rendered), *noted)
                .status()
                .as_u16();
            assert_eq!(
                answered, *expected,
                "case {noted:?}/{rendered}: expected {expected}, got {answered}"
            );
        }
    }
}
