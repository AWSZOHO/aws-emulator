// SPDX-License-Identifier: CC0-1.0

//! WHICH error SHAPE this service names a refusal of a value that is not an IDENTIFIER with.
//!
//! RULE: a value outside the grammar one of this service's identifiers takes is refused, ahead
//! of any lookup, under the error class this service's own input check raises
//! ([`INVALID_INPUT_EXCEPTION`]) rather than under the `ValidationException` its model declares
//! for a value its CONSTRAINT walk refuses. The two refusal channels are distinct on the wire:
//! the constraint channel words a violation per member (`N validation error(s) detected: …`,
//! with the member path in `fieldList`), while this one states the grammar the identifier
//! follows in a sentence of its own and carries no `fieldList`.
//!
//! RECORDED behaviour, not modelled: this model declares no such shape — `ValidationException`
//! is the only client error it declares at HTTP 400
//! (`smithy_query(query="shape",shape="ValidationException")`) — and the operations that take
//! an `applicationId` declare no errors at all, so the class a refusal of one carries is a fact
//! of the service's wire. The recorded refusal of an `applicationId` outside that grammar
//! carries this class beside the sentence [`crate::state::application_id_violation`] words and
//! the status the handler already answers.
//!
//! The distinction is client-visible, because `restJson1` resolves the error SHAPE from the
//! `x-amzn-errortype` header: an SDK unmarshals a modelled `ValidationException` into that
//! typed error and this class into a generic service error, so a caller's
//! `catch ValidationException` fires for a value its constraint walk refused and not for a
//! value that is no identifier at all.
//!
//! Only the NAME moves. The status, the sentence the handler stated and every other member and
//! byte of the body stay exactly as the serializer wrote them, and the header and the body's
//! discriminator are rewritten TOGETHER, so a client reading one and a client reading the other
//! cannot disagree about what was refused.
//!
//! Two seams carry it, both of them the workspace's own rather than inlined here:
//!
//! * the NOTE — a handler cannot reach the rendering of its own error, and the only shape it
//!   can raise the refusal through is the `ValidationException` its model declares, so the
//!   handler records that this refusal is an identifier-grammar one
//!   ([`note_identifier_refusal`], via `service_common::restated_refusal::note_refusal`) while
//!   it raises it;
//! * the RESTATEMENT — [`restate`], which
//!   `service_common::restated_refusal::RestatedRefusalOperation` (the wrapper
//!   `crate::service::EmulatedService` serves its routable requests through) calls once the
//!   response exists, and which names the class through
//!   `service_common::error_type_locator::with_restated_error_shape`.
//!
//! A response no note was recorded for — every success, and every other refusal of every
//! operation — is returned byte for byte as the renderer wrote it.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_common::error_type_locator::with_restated_error_shape;
use ::service_common::restated_refusal::{note_refusal, RestatedRefusalOperation};

/// The error class this service's own input check refuses a value that is no identifier with.
///
/// RECORDED, not modelled (see the module docs): no operation of this model declares it, and
/// the recorded refusal of an identifier outside its grammar names it.
pub const INVALID_INPUT_EXCEPTION: &str = "InvalidInputException";

/// The shape such a refusal is RENDERED under: the only client error this model declares at
/// HTTP 400, and so the one a handler can raise a bad request through and the name the
/// serializer wrote.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// What a handler records for a refusal of this class, read back by [`restate`] once the
/// response exists. A note, not a sentence: the words are the handler's own.
const IDENTIFIER_REFUSAL_NOTE: &str = "identifier-grammar";

/// Record that the refusal this request is being answered with is an identifier-grammar one, so
/// the rendered response can name the class it carries.
///
/// Called by the handler that raises it, as it raises it. Outside a served request there is
/// nothing to record and this changes nothing.
pub(crate) fn note_identifier_refusal() {
    note_refusal(IDENTIFIER_REFUSAL_NOTE);
}

/// Why `value` is no `applicationId` at all, as the refusal of it states it
/// ([`crate::state::application_id_violation`]), noted for the response that follows — and
/// `None` when the value IS an identifier, which is the store's question rather than this one.
///
/// The one place the check and the note travel together, so no operation that takes an
/// `applicationId` can state the refusal without the class its wire names it with.
pub(crate) fn application_id_refusal(value: &str) -> Option<String> {
    let violation = crate::state::application_id_violation(value)?;
    note_identifier_refusal();
    Some(violation)
}

/// How this service answers one served request: the response the framework rendered, with a
/// refusal the handler noted as an identifier-grammar one naming [`INVALID_INPUT_EXCEPTION`] in
/// its header and its body alike.
///
/// Every other response — every success, and every refusal no note was recorded for — is
/// returned exactly as it was rendered.
pub(super) fn restate(_req: &RtRequest, resp: RtResponse, noted: Option<String>) -> RtResponse {
    if noted.as_deref() != Some(IDENTIFIER_REFUSAL_NOTE) {
        return resp;
    }
    with_restated_error_shape(resp, VALIDATION_EXCEPTION, INVALID_INPUT_EXCEPTION)
}

/// The per-operation wrapper `Service::override_operation` hands the router: it serves the
/// operation this service's own routing table names for the request, exactly as that table
/// would, and then states the class above over whatever it answered.
pub(super) const LAYER: RestatedRefusalOperation = RestatedRefusalOperation::new(restate);

#[cfg(test)]
mod tests {
    //! The restatement itself, over the classes a response can arrive naming. What the three
    //! operations that take an `applicationId` answer end to end is pinned on the wire in
    //! `tests/all/application_identifier_refusal_class.rs`.

    use super::*;
    use ::aws_smithy_runtime_api::http::StatusCode;
    use ::aws_smithy_types::body::SdkBody;
    use ::service_common::error_type_locator::ERROR_TYPE_HEADER;

    /// One rendered response: a status, and the shape its serializer named in the header and in
    /// the body, the way this service's JSON renderers write it.
    fn response(status: u16, shape: &str, message: &str) -> RtResponse {
        let mut resp = RtResponse::new(
            StatusCode::try_from(status).expect("a valid status"),
            SdkBody::from(format!(r#"{{"__type":"{shape}","message":"{message}"}}"#)),
        );
        resp.headers_mut()
            .insert(ERROR_TYPE_HEADER, shape.to_string());
        resp
    }

    /// The shape a response names in its body.
    fn body_shape(resp: &RtResponse) -> String {
        let document: serde_json::Value =
            serde_json::from_slice(resp.body().bytes().expect("an in-memory body"))
                .expect("the error body is JSON");
        document["__type"].as_str().unwrap_or_default().to_string()
    }

    /// The sentence a response states.
    fn message(resp: &RtResponse) -> String {
        let document: serde_json::Value =
            serde_json::from_slice(resp.body().bytes().expect("an in-memory body"))
                .expect("the error body is JSON");
        document["message"].as_str().unwrap_or_default().to_string()
    }

    /// What a handler that raised an identifier-grammar refusal recorded for it.
    fn noted() -> Option<String> {
        Some(IDENTIFIER_REFUSAL_NOTE.to_string())
    }

    /// RULE: a noted identifier-grammar refusal names the class in BOTH places, and only the
    /// name moves — the status and the sentence survive, however the serializer spelled the
    /// modelled shape.
    #[test]
    fn a_noted_identifier_refusal_keeps_everything_but_the_shape_name() {
        let sentence = crate::state::application_id_violation("not-an-identifier")
            .expect("a value outside the grammar is a violation");
        for (case, rendered) in [
            ("the bare shape", VALIDATION_EXCEPTION.to_string()),
            (
                "a namespaced shape",
                format!("com.amazonaws.securityagent#{VALIDATION_EXCEPTION}"),
            ),
        ] {
            let answer = restate(
                &RtRequest::new(SdkBody::empty()),
                response(400, &rendered, &sentence),
                noted(),
            );
            assert_eq!(
                answer.headers().get(ERROR_TYPE_HEADER),
                Some(INVALID_INPUT_EXCEPTION),
                "case {case:?}: expected the header {INVALID_INPUT_EXCEPTION:?}, got {:?}",
                answer.headers().get(ERROR_TYPE_HEADER)
            );
            assert_eq!(
                body_shape(&answer),
                INVALID_INPUT_EXCEPTION,
                "case {case:?}: expected the body to name {INVALID_INPUT_EXCEPTION:?}, got {:?}",
                body_shape(&answer)
            );
            assert_eq!(
                answer.status().as_u16(),
                400,
                "case {case:?}: the status must not move, got {}",
                answer.status().as_u16()
            );
            assert_eq!(
                message(&answer),
                sentence,
                "case {case:?}: the sentence must survive the restatement, got {:?}",
                message(&answer)
            );
        }
    }

    /// RULE: nothing else is restated — a success, a refusal of another class, and a refusal
    /// no note was recorded for are each answered exactly as the renderer wrote them.
    #[test]
    fn every_other_response_is_answered_as_the_renderer_wrote_it() {
        // (case, status, the shape the renderer named, what the handler noted)
        let rows: [(&str, u16, &str, Option<String>); 6] = [
            ("a success", 200, "", noted()),
            (
                "an application the account does not hold",
                404,
                "ResourceNotFoundException",
                None,
            ),
            (
                "a value the constraint walk refused",
                400,
                VALIDATION_EXCEPTION,
                None,
            ),
            (
                "a pack this service does not delete from",
                400,
                VALIDATION_EXCEPTION,
                None,
            ),
            ("the store being unavailable", 500, "InternalServerException", None),
            (
                "a refusal another rule noted",
                400,
                VALIDATION_EXCEPTION,
                Some("some other note".to_string()),
            ),
        ];

        for (case, status, shape, note) in rows {
            let arrived = response(status, shape, "whatever the renderer stated");
            let body = arrived.body().bytes().expect("an in-memory body").to_vec();
            let answer = restate(&RtRequest::new(SdkBody::empty()), arrived, note);
            assert_eq!(
                answer.headers().get(ERROR_TYPE_HEADER),
                Some(shape),
                "case {case:?}: expected the header left at {shape:?}, got {:?}",
                answer.headers().get(ERROR_TYPE_HEADER)
            );
            assert_eq!(
                answer.body().bytes().expect("an in-memory body"),
                body.as_slice(),
                "case {case:?}: expected the body left as the renderer wrote it"
            );
        }
    }

    /// RULE: the note travels with the check — a value outside the grammar is both refused and
    /// noted, and an identifier of either prefix the grammar admits is neither.
    #[test]
    fn only_a_value_outside_the_grammar_is_refused_and_noted() {
        // (case, the value, whether it is refused at all)
        // Source for the grammar: `crate::state::APPLICATION_ID_PATTERN`, the sentence the
        // service publishes it in.
        let rows: [(&str, &str, bool); 6] = [
            (
                "a minted id",
                "app-00000000-0000-4000-8000-000000000000",
                false,
            ),
            (
                "an id of the other prefix the grammar admits",
                "papp-123e4567-e89b-42d3-a456-426614174000",
                false,
            ),
            ("no value at all", "", true),
            ("a bare uuid", "123e4567-e89b-42d3-a456-426614174000", true),
            (
                "a prefixed value whose body is no uuid",
                "app-not-a-uuid",
                true,
            ),
            (
                "an uppercase body",
                "app-123E4567-E89B-42D3-A456-426614174000",
                true,
            ),
        ];

        for (case, value, refused) in rows {
            let stated = application_id_refusal(value);
            assert_eq!(
                stated.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {stated:?}"
            );
            if let Some(sentence) = stated {
                assert!(
                    sentence.ends_with(value),
                    "case {case:?}: expected the refused value quoted back, got {sentence:?}"
                );
            }
        }
    }
}
