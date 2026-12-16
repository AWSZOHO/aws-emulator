// SPDX-License-Identifier: CC0-1.0

//! What EVERY client-error answer of this service carries beside the sentence, whichever layer
//! wrote it: the `Code` a client branches on and the `RequestId` the answer is correlated by.
//!
//! # The rule
//!
//! A request refused BEFORE any handler ran — a value outside a bound this model declares, an
//! absent `@required` member — is answered in the same error ENVELOPE as a refusal one of this
//! service's handlers raises:
//!
//! ```text
//! HTTP/1.1 400 Bad Request
//! x-amzn-errortype: BadRequestException
//!
//! {"Code":"BadRequest","message":"1 validation error detected: …","RequestId":"…"}
//! ```
//!
//! * `Code` is the value the model's `ErrorCode` enum publishes for the error shape the
//!   refusal is answered under (`smithy_query(query="shape", shape="ErrorCode")`), which is
//!   what a client dispatches on — botocore surfaces it as `e.response['Error']['Code']` — and
//!   which the handler-level refusals of this service already carry because the model declares
//!   the member (`smithy_query(query="shape", shape="BadRequestException")`). The framework's
//!   pre-handler renderer has an error code and a sentence and no channel for a modelled
//!   member, so it is written here.
//! * `RequestId` belongs to the error ENVELOPE and no shape of this model declares it, so no
//!   handler can set it either; it is minted per response by the shared report
//!   ([`service_common::query_error_envelope`]).
//!
//! A failure whose class is NOT one of this model's error shapes — the refusal the validation
//! layer in front of this service states under its own shape
//! ([`super::published_contract`]), the scaffold's 501 — carries no `Code`: a value guessed
//! for it would name a class this model does not declare.
//!
//! # Where it is applied
//!
//! At the two layers every response of this service passes through, so a response an operation
//! produced and a response no operation produced answer alike:
//!
//! * the per-operation wrapper handed back from `Service::override_operation`
//!   ([`service_common::restated_refusal::RestatedRefusalOperation`], whose scope is also what
//!   tells the refusal seam WHICH operation was addressed — see
//!   [`super::published_contract`]), covers everything an operation answers: a success
//!   (untouched), a modelled error, and a constraint refusal raised while it was being served;
//! * the definition wrapper `Service::definition` hands back covers a response NO operation
//!   produced: a routing failure, a transport failure detected up front, and a pre-dispatch
//!   refusal.
//!
//! Nothing else about an answer changes: the status, the sentence, the error shape the
//! `x-amzn-errortype` header names, the body's own discriminator and every other header stay
//! with the renderer that wrote them, and a success keeps every byte.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use service_common::error_detail_member::with_error_body_members;
use service_common::query_error_envelope::with_request_id_error_member_named;

/// The member this service's JSON error bodies name the request they answer in.
///
/// Capitalized, beside the `Code` and `Message` the model declares capitalized
/// (`smithy_query(query="shape", shape="BadRequestException")`). The id itself is minted per
/// response by the shared report; nothing here states its form.
const REQUEST_ID_MEMBER: &str = "RequestId";

/// The member a client branches on, which the model declares on every error shape of this
/// service beside the sentence.
const ERROR_CODE_MEMBER: &str = "Code";

/// The `Code` each error shape the framework's pre-handler renderers answer under publishes:
/// the value of the model's `ErrorCode` enum that names the same condition as the shape.
///
/// Source: `smithy_query(query="shape",
/// shape="ErrorCode,BadRequestException,ForbiddenException,UnauthorizedClientException")` —
/// each shape declares `Code` targeting `ErrorCode`, whose values include `BadRequest`,
/// `Forbidden` and `Unauthorized`. Keyed by the SHAPE, because what is published belongs to
/// the error class and so holds for every refusal answered under it, in any operation. A
/// class not listed keeps the body its renderer wrote: a code guessed for it would be one
/// this service never serves.
const PUBLISHED_ERROR_CODES: &[(&str, &str)] = &[
    ("BadRequestException", "BadRequest"),
    ("ForbiddenException", "Forbidden"),
    ("UnauthorizedClientException", "Unauthorized"),
];

/// `resp` with the `Code` its error class publishes written into its error body, where the
/// layer that rendered it had no channel for the modelled member.
///
/// Per class, and non-destructive: a body that already names a `Code` — one a handler
/// serialized from the model's own shape — keeps the value that handler stated, so this
/// cannot overwrite a code the service already chose.
fn with_published_error_code(resp: RtResponse) -> RtResponse {
    PUBLISHED_ERROR_CODES
        .iter()
        .fold(resp, |resp, (shape, code)| {
            with_error_body_members(resp, &[shape], &[(ERROR_CODE_MEMBER, code)])
        })
}

/// How one response of this service states the two members its error ENVELOPE carries: the
/// published `Code`, then the `RequestId` naming the request it answers.
///
/// A [`service_common::query_error_envelope::Report`], so the SAME function is handed to the
/// definition wrapper and read by the operation restatement below, and the two cannot drift. A
/// success is left untouched by both writers: its body is the modelled output.
pub(super) fn report_error_envelope(resp: RtResponse) -> RtResponse {
    with_request_id_error_member_named(with_published_error_code(resp), REQUEST_ID_MEMBER)
}

/// How this service answers one served request: whatever the operation answered, completed with
/// the envelope above.
///
/// A [`service_common::restated_refusal::Restatement`], so the operation this service serves a
/// request through is the one its own routing table names and the scope that wrapper opens is in
/// place for the whole walk — which is what lets the refusal seam read the operation it is
/// wording a refusal for ([`super::published_contract`]). Neither the request nor the words
/// noted for it are read here: this restatement is about the response alone.
pub(super) fn restate(req: &RtRequest, resp: RtResponse, noted: Option<String>) -> RtResponse {
    let _ = (req, noted);
    report_error_envelope(resp)
}
