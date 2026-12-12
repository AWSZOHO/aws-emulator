// SPDX-License-Identifier: CC0-1.0

//! The modelled `ValidationException` this service answers for the refusal the FRAMEWORK
//! raised before any handler ran.
//!
//! `com.amazonaws.pcs#ValidationException` declares `message` and `reason` `@required` and
//! `fieldList` beside them, a list of `ValidationExceptionField{name, message}`
//! (`smithy_query(query="shape",shape="ValidationException,ValidationExceptionReason,ValidationExceptionField")`).
//! Every refusal a handler of this crate builds carries all of them, because the generated
//! type makes `reason` non-optional. The one refusal that does not come from a handler is the
//! one the framework raises while reading and validating the request — an absent `@required`
//! member, a value outside a declared `@length`/`@range`, a `@pattern` or enum violation, or
//! a body it cannot read at all. The seam a service has for that refusal
//! (`Service::override_refusal`) chooses an error code and a message and nothing else, so the
//! body reached the caller as `{"__type":"ValidationException","message":"…"}`: a client
//! deserializing the modelled shape has no value for a member the model requires, and one
//! that branches on `reason` or walks `fieldList` to tell the user which field was wrong has
//! nothing to read.
//!
//! This module is this service's half of closing that: WHICH body is completed, WITH WHAT, and
//! the shape it is stated as. The plumbing — the scope the answer is recorded in, the wrapper
//! that serves the routed operation, the body inspection and the protocol the answer is
//! rendered in — is the tree's one implementation of it
//! (`::service_common::restated_refusal`), so nothing of it is spelled here.
//!
//! The shape stated:
//!
//! * `message` is the one the response already carried, worded by
//!   [`super::validation_refusal`] for a refusal this service words;
//! * `reason` classifies the refusal — [`crate::state::REASON_FIELD_VALIDATION_FAILED`] for a
//!   member whose value broke a constraint, and [`crate::state::REASON_CANNOT_PARSE`] for a
//!   `ValidationException` the framework rendered for a body it could not read as the
//!   operation's input, which reached no member to check ([`unstated`]);
//! * `fieldList` carries one entry per refused member path, as the handler-side refusals of
//!   this service report theirs.
//!
//! What is deliberately left alone: the HTTP status, the error code, the message and the whole
//! success path; a body that already states its `reason` — every refusal a handler returned —
//! is returned untouched; and a failure answered before any operation is served (a request
//! naming no modelled operation, a transport-level failure, an authentication refusal) keeps
//! the framework's rendering, because none of those is this service's `ValidationException`.

use ::service_common::restated_refusal::{CompletedRefusalOperation, StatedRefusal};

use crate::ops::types::{ValidationException, SCHEMA_VALIDATION_EXCEPTION};

/// The error shape this module completes — the input-constraint error every operation of this
/// service declares, and the `__type` the framework's refusal rendering names.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The `@required` member a refusal rendered outside a handler arrives without, which is what
/// marks the body to complete.
const REASON: &str = "reason";

/// Record the `ValidationException` this service worded for a framework-level refusal, so the
/// refusal is answered as the whole modelled shape.
///
/// Called by `Service::override_refusal`, which can return only the code and the message; a
/// refusal raised outside an operation's run — an authentication refusal, which this service
/// does not reword — is recorded nowhere and changes nothing.
pub fn note_worded_refusal(refusal: &ValidationException) {
    ::service_common::restated_refusal::note_stated_refusal(answering_with(refusal.clone()));
}

/// `refusal` as the ANSWER it is stated with: serialized through the protocol this service
/// renders in, under the status the framework answered with and the shape's own name — the same
/// path every modelled error of this service takes, so one refused member answers one shape
/// whichever layer refused it.
fn answering_with(refusal: ValidationException) -> StatedRefusal {
    Box::new(move |protocol, status| {
        protocol
            .serialize_error(
                &refusal,
                &SCHEMA_VALIDATION_EXCEPTION,
                VALIDATION_EXCEPTION,
                status,
            )
            .ok()
    })
}

/// The refusal this service states for a `ValidationException` it worded nothing for: the
/// framework could not read the body as the operation's input, so no member was reached and
/// there is no field to list.
fn unstated(message: String) -> StatedRefusal {
    answering_with(ValidationException {
        message,
        reason: crate::state::REASON_CANNOT_PARSE.to_string(),
        field_list: None,
    })
}

/// The wrapper `Service::override_operation` hands back for every routable request: it serves
/// the operation the routing table names and completes a `ValidationException` body the
/// framework rendered without its `reason`.
#[must_use]
pub const fn completing_the_refusal() -> CompletedRefusalOperation {
    CompletedRefusalOperation::new(VALIDATION_EXCEPTION, REASON, unstated)
}

#[cfg(test)]
mod tests {
    use super::*;

    use ::aws_smithy_schema_server::protocol::ServerProtocol;
    use ::serde_json::Value;

    use crate::ops::types::ValidationExceptionField;

    /// RULE: the answer a refusal is stated with puts every member the model declares on the
    /// wire, under the names the model declares them by — which is what the framework's own
    /// refusal body cannot carry.
    ///
    /// The rows span what a refusal can carry: one offending member, two of them, and a
    /// refusal no member explains (the one [`unstated`] states).
    #[test]
    fn the_answer_states_every_modelled_member_on_the_wire() {
        let protocol = crate::service::wire::PcsJsonProtocol::new();
        let field = |name: &str, message: &str| ValidationExceptionField {
            name: name.to_string(),
            message: message.to_string(),
        };
        let cases: Vec<(&str, StatedRefusal, &str, Option<Vec<&str>>)> = vec![
            (
                "one offending member",
                answering_with(ValidationException {
                    message: "1 validation error detected: a clause".to_string(),
                    reason: crate::state::REASON_FIELD_VALIDATION_FAILED.to_string(),
                    field_list: Some(vec![field("slurmConfiguration.scaleDownIdleTimeInSeconds", "a clause")]),
                }),
                crate::state::REASON_FIELD_VALIDATION_FAILED,
                Some(vec!["slurmConfiguration.scaleDownIdleTimeInSeconds"]),
            ),
            (
                "two offending members",
                answering_with(ValidationException {
                    message: "2 validation errors detected: one; two".to_string(),
                    reason: crate::state::REASON_FIELD_VALIDATION_FAILED.to_string(),
                    field_list: Some(vec![
                        field("maxResults", "one"),
                        field("clientToken", "two"),
                    ]),
                }),
                crate::state::REASON_FIELD_VALIDATION_FAILED,
                Some(vec!["maxResults", "clientToken"]),
            ),
            (
                "a body no member explains",
                unstated("the body could not be read".to_string()),
                crate::state::REASON_CANNOT_PARSE,
                None,
            ),
        ];

        for (case, answer, reason, members) in cases {
            let answered = answer(&protocol, 400).unwrap_or_else(|| {
                panic!("case {case:?}: the modelled shape must serialize")
            });
            assert_eq!(
                answered.status().as_u16(),
                crate::service::wire::CLIENT_ERROR_STATUS,
                "case {case:?}: expected the client-error status, got {}",
                answered.status().as_u16()
            );
            let bytes = answered
                .body()
                .bytes()
                .unwrap_or_else(|| panic!("case {case:?}: the error body is built in memory"));
            let body: Value = ::serde_json::from_slice(bytes)
                .unwrap_or_else(|error| panic!("case {case:?}: the body must be JSON: {error}"));
            assert_eq!(
                body["reason"].as_str(),
                Some(reason),
                "case {case:?}: expected the reason {reason:?}, got {body}"
            );
            assert!(
                body["message"].as_str().is_some_and(|stated| !stated.is_empty()),
                "case {case:?}: expected the sentence to be stated, got {body}"
            );
            match members {
                Some(expected) => {
                    let named: Vec<String> = body["fieldList"]
                        .as_array()
                        .unwrap_or_else(|| panic!("case {case:?}: expected a fieldList in {body}"))
                        .iter()
                        .map(|entry| entry["name"].as_str().unwrap_or_default().to_string())
                        .collect();
                    assert_eq!(
                        named, expected,
                        "case {case:?}: expected one entry per offending member, got {body}"
                    );
                }
                None => assert!(
                    body.get("fieldList").is_none(),
                    "case {case:?}: expected no fieldList for a refusal no member explains, \
                     got {body}"
                ),
            }
            // The `__type` names the shape, so a client resolves the modelled error from it.
            assert!(
                body["__type"]
                    .as_str()
                    .is_some_and(|named| named.ends_with(VALIDATION_EXCEPTION)),
                "case {case:?}: expected the body to name {VALIDATION_EXCEPTION}, got {body}"
            );
            let _ = protocol.protocol_id();
        }
    }
}
