// SPDX-License-Identifier: CC0-1.0

//! The request bodies the gateway in front of this service's operations could not READ, and how
//! that gateway refuses one.
//!
//! Two refusals of a request body happen before a handler runs, and they are not the same class:
//!
//! * a member carrying a JSON value of a class the modelled type of that member cannot be read
//!   from — a number where the model declares a string, a string where it declares a list —
//!   never becomes a value at all, so nothing of the request was read. That is the gateway's
//!   own refusal, which it answers with the fixed sentence
//!   [`service_common::front_door::INVALID_REQUEST_BODY`] under its own error shape, naming
//!   neither the member nor the value ([`crate::service::wire`] states both, because the shape
//!   and the sentence belong to every REST front door rather than to this service);
//! * a value that WAS read and then broke a rule the model declares is a constraint refusal,
//!   worded by `crate::service::EmulatedService::override_refusal` for the operations that
//!   gateway fronts and by the validation envelope for every other.
//!
//! The framework renders BOTH as its own validation shape and, for a codec failure, with the
//! codec's own prose (`vendor/smithy-server-runtime/src/pre_dispatch.rs`, where every
//! `ProtocolError::Serde` takes that code and renders its own `Display`). That prose is
//! emulator-internal — it names the Rust-side type mismatch — and it reaches no caller of the
//! real service, which discloses nothing about WHICH member of a body it could not read. The
//! vendored tree is read-only from a service crate, so the split is made here, at the one seam a
//! service has before dispatch (`Service::override_operation`).
//!
//! Nothing about the model is written down here. WHICH operations this gateway fronts, and the
//! input schema each of them is read against, are [`crate::service::wire::GATEWAY_READ_BODY_MEMBERS`]
//! — the same table the refusal seam reads to place a violated member — and WHETHER a value can
//! be read into the member it is bound to is the workspace's one statement of that question
//! ([`service_common::json_wire_values::reads_as`]), so this layer cannot disagree with the
//! request layers of the other services that answer it.
//!
//! Only the body's own TOP level is read, as the codec reads it: a member `Schema` carries its
//! target's kind but not its target's own members, so a value nested inside a list, a map or a
//! structure is left to the codec exactly as it is today.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use serde_json::Value;
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// Whether this layer refuses `req`: the operation it addresses is one the gateway fronts, and
/// its body carries a member the modelled type of that member cannot be read from.
pub(super) fn refuses(svc: &dyn Service, req: &RtRequest) -> bool {
    input_schema(svc, req).is_some_and(|input| carries_an_unreadable_member(input, body_of(req)))
}

/// The input schema the body of `req` is read against, or `None` for a request this layer says
/// nothing about: one addressing an operation the model does not name, and one addressing an
/// operation no recording puts behind that gateway.
fn input_schema(svc: &dyn Service, req: &RtRequest) -> Option<&'static Schema> {
    let key = svc.definition().wire_protocol(req).protocol().routing_key(req).ok()?;
    super::wire::GATEWAY_READ_BODY_MEMBERS
        .iter()
        .find(|(named, _)| *named == key)
        .map(|(_, input)| *input)
}

/// The request's body bytes, or empty when the body is not buffered.
fn body_of(req: &RtRequest) -> &[u8] {
    req.body().bytes().unwrap_or_default()
}

/// Whether `body` carries a member whose JSON class the modelled type of the `input` member it
/// is bound to cannot be read from.
///
/// A key naming no member of the input is ignored, exactly as the codec ignores it, and a body
/// that is not a JSON object names no member at all — the framework's own rendering of such a
/// body stands, because no member of it can be placed.
fn carries_an_unreadable_member(input: &Schema, body: &[u8]) -> bool {
    let Ok(Value::Object(members)) = serde_json::from_slice::<Value>(body) else {
        return false;
    };
    members
        .iter()
        .filter_map(|(key, held)| {
            Some((
                ::service_common::json_wire_values::member_by_wire_name(input, key)?,
                held,
            ))
        })
        .any(|(member, held)| {
            !::service_common::json_wire_values::reads_as(member.shape_type(), held)
        })
}

/// The operation this service serves for a request whose body that gateway could not read.
///
/// An [`ErasedOperation`] rather than a response built in `Service::override_operation`, because
/// that seam hands the router a BORROWED operation. It holds no state: the refusal is re-derived
/// from the same request the router passes back into [`ErasedOperation::run`], so one value
/// serves every such request.
pub(super) struct UnreadableBody;

/// The one value of [`UnreadableBody`] this service hands back.
pub(super) static UNREADABLE_BODY: UnreadableBody = UnreadableBody;

impl ErasedOperation for UnreadableBody {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The same decision `Service::override_operation` made, re-derived from the same
        // request: this operation is reached only when it answered `Some`, so the refusal is
        // found again. Were it somehow not, the request is served exactly as the generated
        // routing table would serve it rather than refused in words nothing decided.
        if !refuses(svc, req) {
            return super::wire::layer().run(svc, req, ctx);
        }
        Box::pin(std::future::ready(rejection(svc, req)))
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", so a request this
        // layer refuses is still authenticated exactly as the operation it addressed is: a body
        // the gateway could not read is no reason to answer an unsigned caller.
        None
    }
}

/// The gateway's refusal document: the shape and the sentence every REST front door states
/// ([`service_common::front_door::rejection`]), in a document carrying that sentence ALONE —
/// the gateway's shape is named in `x-amzn-errortype` and never in the body, which is the one
/// fact about that document this service's own wire states
/// ([`crate::service::wire::restate`] drops the discriminator from the refusals the seam words,
/// and this is the same document).
///
/// The violation list is empty because nothing of the body was read: no member became a value,
/// so there is no member to report — and the sentence names none either way.
fn rejection(svc: &dyn Service, req: &RtRequest) -> RtResponse {
    ::service_common::error_type_locator::without_error_shape_in_body(
        ::service_common::front_door::rejection(svc, req, Vec::new()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a body member is READ from the one JSON class its modelled type takes on the wire,
    /// and a body carrying any member of another class is one the gateway could not read.
    ///
    /// The rows span the classes a caller can send for a string member — the number the recorded
    /// refusals carry, a flag, a list and an object — the classes that DO read into it, a key the
    /// input declares no member for, and the bodies that name no member at all.
    #[test]
    fn a_member_is_read_only_from_the_class_its_modelled_type_takes() {
        let input = crate::ops::types::STOP_CONTACT_MEDIA_PROCESSING_INPUT_SCHEMA;
        // (case, the body, whether the gateway could not read it)
        let rows: [(&str, &[u8], bool); 10] = [
            ("a string at a string member", br#"{"ContactId":"c-1"}"#, false),
            ("a number at a string member", br#"{"ContactId":1}"#, true),
            ("a fraction at a string member", br#"{"ContactId":1.5}"#, true),
            ("a flag at a string member", br#"{"ContactId":true}"#, true),
            ("a list at a string member", br#"{"ContactId":["c-1"]}"#, true),
            ("an object at a string member", br#"{"ContactId":{}}"#, true),
            (
                "a null at a string member, which is absence rather than a type",
                br#"{"ContactId":null}"#,
                false,
            ),
            (
                "a key the input declares no member for",
                br#"{"NotAMember":1}"#,
                false,
            ),
            ("a body that is not a JSON object", b"[1]", false),
            ("no body at all", b"", false),
        ];
        for (case, body, unreadable) in rows {
            assert_eq!(
                carries_an_unreadable_member(input, body),
                unreadable,
                "case {case:?}: expected unreadable={unreadable}, got {}",
                carries_an_unreadable_member(input, body)
            );
        }
    }

    /// RULE: the rule holds for every member the model binds to the body of an operation that
    /// gateway fronts, not for the one member a recording happens to carry — so a mistyped
    /// member of each such operation is a body it could not read.
    #[test]
    fn every_body_member_of_a_fronted_operation_is_read_against_its_own_type() {
        // (case, the operation's input schema, the body)
        let rows: [(&str, &'static Schema, &[u8]); 3] = [
            (
                "the instance of a media-processing stop",
                crate::ops::types::STOP_CONTACT_MEDIA_PROCESSING_INPUT_SCHEMA,
                br#"{"InstanceId":7,"ContactId":"c-1"}"#,
            ),
            (
                "the idempotency token of a test-case execution",
                crate::ops::types::START_TEST_CASE_EXECUTION_INPUT_SCHEMA,
                br#"{"ClientToken":7}"#,
            ),
            (
                "the attribute map of a contact-attribute update",
                crate::ops::types::UPDATE_CONTACT_ATTRIBUTES_INPUT_SCHEMA,
                br#"{"InitialContactId":"c-1","InstanceId":"i-1","Attributes":"not-a-map"}"#,
            ),
        ];
        for (case, input, body) in rows {
            assert!(
                carries_an_unreadable_member(input, body),
                "case {case:?}: expected a body the gateway could not read"
            );
        }
    }
}
