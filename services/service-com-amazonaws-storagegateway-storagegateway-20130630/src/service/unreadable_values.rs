// SPDX-License-Identifier: CC0-1.0

//! This service's request-DESERIALIZATION layer: how a body value the modelled member it is
//! bound to cannot be read from is refused.
//!
//! Two refusals happen before a handler runs, and they are not the same error class:
//!
//! * a value whose JSON class the modelled type of the member it is bound to cannot be read
//!   from — a quoted literal where the model declares a boolean, a number where it declares
//!   a string — never becomes a value at all. Nothing was converted and no rule the model
//!   declares was reached, so the request is refused at the DESERIALIZATION layer, under the
//!   protocol's own [`SERIALIZATION_EXCEPTION`] (HTTP 400), whose sentence states the two
//!   facts the caller has to reconcile: the CLASS of JSON value it sent and what that value
//!   could not be read as;
//! * a value that WAS read and then broke a rule the model declares (an absent `@required`
//!   member, a `@length`/`@range`/`@pattern`/enum break) is a CONSTRAINT refusal, which this
//!   service words itself ([`super::invalid_input`]) and answers under that layer's own code.
//!
//! The framework renders BOTH as `ValidationException` carrying the codec's own prose
//! (`vendor/smithy-server-runtime/src/pre_dispatch.rs`, where every `ProtocolError::Serde`
//! takes that code), and under the LOWERCASE `message` member, so a client branching on the
//! error code to decide whether to fix its serializer or fix a value takes the wrong branch
//! and finds no sentence under the member a serialization refusal states it in. The vendored
//! tree is read-only from a service crate, so the separation is made here, in front of
//! dispatch, as `services/service-com-amazonaws-glue-awsglue` and
//! `services/service-com-amazonaws-xray-awsxray` do for their own request layers.
//!
//! Nothing about the model is written down here. The members a body may carry, and what each
//! one is read from, come off the operation's own input schema — the one the framework reads
//! a request into ([`smithy_server_runtime::Operation::INPUT_SCHEMA`], resolved per request by
//! [`super::invalid_input`], which is the one place this service matches a routing key to its
//! operation). WHETHER a value can be read into the member it is bound to, the NAME its class
//! is stated under and the SENTENCE itself are the workspace's one statement of those
//! questions (`service_common::json_wire_values`), so this layer cannot disagree with the
//! request layers of the other services that answer them.
//!
//! Two deliberate limits:
//!
//! * only the body's own TOP level is read, as a member `Schema` in this framework carries
//!   its target's kind but not its target's schema, so a value nested inside a list, a map or
//!   a structure is left to the codec exactly as it is today;
//! * only a member whose modelled type this protocol carries in exactly ONE JSON form is
//!   answered here ([`coercion_sentence`]); every other target keeps the codec's own answer.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use aws_smithy_schema::{Schema, ShapeId, ShapeType};
use aws_smithy_schema_server::ProtocolError;
use serde_json::Value;
use smithy_server_runtime::ErasedServiceDefinition;

/// The wire error code (`__type`) a value nothing could be read from is refused under.
///
/// It is the PROTOCOL's own error rather than one of this service's modelled shapes — the
/// model declares none for it, because the request never became an input and no operation ran
/// to answer with an error of its own. A client reads it to learn that what it has to fix is
/// the request's FORM rather than one of its values.
pub const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// The status such a refusal carries: the caller sent something that cannot be read, so it is
/// a client error — the same 400 every refusal of this service's input carries.
pub const SERIALIZATION_EXCEPTION_STATUS: u16 = 400;

/// What the sentence states a BOOLEAN target as, article included.
///
/// Recorded for this service with "an" though `Boolean` opens on a consonant, so the phrase is
/// stated here rather than taken from the shared grammatical article, which writes every other
/// target's ([`coercion_sentence`]).
const BOOLEAN_TARGET: &str = "an Boolean";

/// The sentence refusing `req`, when a value its body carries at the top level cannot be read
/// into the modelled type of the member of `input` it is bound to.
///
/// `None` is "nothing for THIS layer to refuse", which covers several outcomes deliberately:
/// every value of the body reads; the body is not a JSON object, so no member of it can be
/// named (the framework's own rendering of a body it cannot read at all stands); or the value
/// is bound to a target this layer states nothing about.
///
/// A key naming no member of the input is ignored, exactly as the codec ignores it. One
/// unreadable member is named — the first the body states, which is the order the codec would
/// have read them in, and a deterministic member of the same body under any reader — because
/// the refusal is the protocol's single marshalling failure rather than a list of breaks.
#[must_use]
pub fn unreadable_value(input: &Schema, body: &[u8]) -> Option<String> {
    let Ok(Value::Object(members)) = serde_json::from_slice::<Value>(body) else {
        return None;
    };
    members.iter().find_map(|(key, held)| {
        let member = ::service_common::json_wire_values::member_by_wire_name(input, key)?;
        if ::service_common::json_wire_values::reads_as(member.shape_type(), held) {
            return None;
        }
        coercion_sentence(
            ::service_common::json_wire_values::json_value_class(held),
            member.shape_type(),
        )
    })
}

/// The sentence a value of `class` bound to a member the model types as `target` is refused
/// with, and `None` for a target this layer states nothing about.
///
/// Stated for the types this protocol carries in exactly ONE JSON form, so a value of any
/// other class was converted to nothing at all. Not stated, deliberately:
///
/// * `Float` and `Double` — this protocol carries a floating-point member's non-finite values
///   (`NaN`, `Infinity`, `-Infinity`) as STRINGS, so a quoted literal bound to one is readable
///   and a layer that refused it would refuse a request the codec accepts;
/// * `Blob` and `Timestamp` — read from more than one form too (base64 text, and either an
///   epoch number or a `@timestampFormat` string), and what a refusal of one states is the
///   FORM rather than the type;
/// * `Document`, which every JSON value reads into, and the aggregates (`List`, `Map`,
///   `Structure`, `Union`), where no conversion is attempted at all: those are stated in other
///   words than this sentence.
///
/// The CLASS naming and the sentence are the shared ones
/// (`service_common::json_wire_values`): the class is named by its JSON type, never by the
/// value, so a caller is never told its own value back and one wording answers every value of
/// that class.
fn coercion_sentence(class: &str, target: ShapeType) -> Option<String> {
    match target {
        ShapeType::Boolean => Some(::service_common::json_wire_values::unreadable_message(
            class,
            BOOLEAN_TARGET,
        )),
        ShapeType::Byte
        | ShapeType::Short
        | ShapeType::Integer
        | ShapeType::Long
        | ShapeType::String => Some(::service_common::json_wire_values::coercion_message(
            class, target,
        )),
        _ => None,
    }
}

/// The `Message` member of the serialization refusal's shape.
///
/// Spelled `Message`: this service speaks `awsJson1_1`, whose codec takes the wire key from
/// the member name, and the protocol-level serialization refusal carries its sentence under
/// that capitalized key — unlike the framework's refusal body and this service's own modelled
/// errors, whose member is the lowercase `message`. A client reading a serialization refusal
/// finds the sentence under no other name.
static SERIALIZATION_MESSAGE: Schema = Schema::new_member(
    ShapeId::from_static(
        "smithy.framework#SerializationException$Message",
        "smithy.framework",
        "Message",
    ),
    ShapeType::String,
    "Message",
    0,
)
.with_json_name("Message");

/// Schema for the serialization refusal's shape.
///
/// In the `smithy.framework` namespace for the same reason as the scaffold's synthetic shapes
/// ([`crate::scaffolded`]): this shape is in no service's model, so it must not collide with a
/// modelled one. The wire `__type` is the code handed to the protocol's own error serializer,
/// not this id.
static SERIALIZATION_SCHEMA: Schema = Schema::new_struct(
    ShapeId::from_static(
        "smithy.framework#SerializationException",
        "smithy.framework",
        "SerializationException",
    ),
    ShapeType::Structure,
    &[&SERIALIZATION_MESSAGE],
);

/// The body of a serialization refusal: the one sentence it states.
#[derive(Debug, Clone)]
struct Unreadable {
    /// The sentence — [`unreadable_value`].
    message: String,
}

impl SerializableStruct for Unreadable {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(&SERIALIZATION_MESSAGE, self.message.as_str())?;
        Ok(())
    }
}

/// The wire answer to a value this service could not read: the protocol's own
/// [`SERIALIZATION_EXCEPTION`] at [`SERIALIZATION_EXCEPTION_STATUS`], with `message` under the
/// capitalized member, in the envelope of the protocol `req` is served in.
///
/// The protocol writes one string member into its own envelope, so this cannot fail; a codec
/// that somehow could not is answered in the envelope the framework renders a malformed
/// request in, at the same status.
#[must_use]
pub fn refusal_response(
    definition: &dyn ErasedServiceDefinition,
    req: &RtRequest,
    message: &str,
) -> RtResponse {
    let wire = definition.wire_protocol(req);
    wire.protocol()
        .serialize_error(
            &Unreadable {
                message: message.to_string(),
            },
            &SERIALIZATION_SCHEMA,
            SERIALIZATION_EXCEPTION,
            SERIALIZATION_EXCEPTION_STATUS,
        )
        .unwrap_or_else(|_| {
            definition.framework_error_response(ProtocolError::Malformed(message.to_string()), req)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a top-level body value whose JSON class the modelled type of the member it is
    /// bound to cannot be read from is refused with the sentence naming that class and what it
    /// could not be read as; a value that reads, a key the input declares no member for, and a
    /// target this layer states nothing about state nothing.
    ///
    /// The rows differ along what the rule generalises over: the class of value sent, the
    /// modelled type of the member it is bound to, and whether that pair reads at all — over
    /// three input shapes of this service, including members the issue's own fixtures do not
    /// reach.
    #[test]
    fn the_refusal_names_the_class_and_the_modelled_target() {
        // (case, the input schema, the body, the sentence the refusal states)
        let rows: [(&str, &Schema, &str, Option<&str>); 14] = [
            (
                "a quoted literal bound to a boolean member",
                crate::ops::types::DELETE_FILE_SHARE_INPUT_SCHEMA,
                r#"{"FileShareARN":"arn","ForceDelete":"true"}"#,
                Some("STRING_VALUE can not be converted to an Boolean"),
            ),
            (
                "a number bound to a boolean member",
                crate::ops::types::DELETE_FILE_SHARE_INPUT_SCHEMA,
                r#"{"FileShareARN":"arn","ForceDelete":1}"#,
                Some("NUMBER_VALUE can not be converted to an Boolean"),
            ),
            (
                "an object bound to a boolean member",
                crate::ops::types::DELETE_FILE_SHARE_INPUT_SCHEMA,
                r#"{"ForceDelete":{"ForceDelete":true}}"#,
                Some("OBJECT_VALUE can not be converted to an Boolean"),
            ),
            (
                "a flag bound to a boolean member reads",
                crate::ops::types::DELETE_FILE_SHARE_INPUT_SCHEMA,
                r#"{"FileShareARN":"arn","ForceDelete":false}"#,
                None,
            ),
            (
                "a number bound to a string member",
                crate::ops::types::DESCRIBE_MAINTENANCE_START_TIME_INPUT_SCHEMA,
                r#"{"GatewayARN":7}"#,
                Some("NUMBER_VALUE can not be converted to a String"),
            ),
            (
                "a flag bound to a string member",
                crate::ops::types::DESCRIBE_MAINTENANCE_START_TIME_INPUT_SCHEMA,
                r#"{"GatewayARN":true}"#,
                Some("BOOLEAN_VALUE can not be converted to a String"),
            ),
            (
                "a list bound to a string member",
                crate::ops::types::DESCRIBE_MAINTENANCE_START_TIME_INPUT_SCHEMA,
                r#"{"GatewayARN":["arn"]}"#,
                Some("ARRAY_VALUE can not be converted to a String"),
            ),
            (
                "text bound to a string member reads",
                crate::ops::types::DESCRIBE_MAINTENANCE_START_TIME_INPUT_SCHEMA,
                r#"{"GatewayARN":"arn"}"#,
                None,
            ),
            (
                "a quoted literal bound to an integer member",
                crate::ops::types::CREATE_TAPE_POOL_INPUT_SCHEMA,
                r#"{"PoolName":"p","RetentionLockTimeInDays":"7"}"#,
                Some("STRING_VALUE can not be converted to an Integer"),
            ),
            (
                "a fraction bound to an integer member",
                crate::ops::types::CREATE_TAPE_POOL_INPUT_SCHEMA,
                r#"{"RetentionLockTimeInDays":7.5}"#,
                Some("NUMBER_VALUE can not be converted to an Integer"),
            ),
            (
                "a whole number past the member's width",
                crate::ops::types::CREATE_TAPE_POOL_INPUT_SCHEMA,
                r#"{"RetentionLockTimeInDays":2147483648}"#,
                Some("NUMBER_VALUE can not be converted to an Integer"),
            ),
            (
                "an explicit null is no value of the wrong class",
                crate::ops::types::DELETE_FILE_SHARE_INPUT_SCHEMA,
                r#"{"FileShareARN":"arn","ForceDelete":null}"#,
                None,
            ),
            (
                "a key the input declares no member for",
                crate::ops::types::DELETE_FILE_SHARE_INPUT_SCHEMA,
                r#"{"FileShareARN":"arn","NotAMember":7}"#,
                None,
            ),
            (
                "a body that is no JSON object names no member",
                crate::ops::types::DELETE_FILE_SHARE_INPUT_SCHEMA,
                "[]",
                None,
            ),
        ];
        for (case, input, body, expected) in rows {
            let stated = unreadable_value(input, body.as_bytes());
            assert_eq!(
                stated.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a target this protocol reads in more than one JSON form, and one no conversion is
    /// attempted for, is left to the codec; the single-form scalars each state their own
    /// phrase.
    #[test]
    fn only_a_single_form_target_states_a_sentence() {
        // (the modelled type of the member, the sentence a STRING_VALUE bound to it states)
        let rows: [(ShapeType, Option<&str>); 12] = [
            (
                ShapeType::Boolean,
                Some("STRING_VALUE can not be converted to an Boolean"),
            ),
            (
                ShapeType::Byte,
                Some("STRING_VALUE can not be converted to a Byte"),
            ),
            (
                ShapeType::Short,
                Some("STRING_VALUE can not be converted to a Short"),
            ),
            (
                ShapeType::Integer,
                Some("STRING_VALUE can not be converted to an Integer"),
            ),
            (
                ShapeType::Long,
                Some("STRING_VALUE can not be converted to a Long"),
            ),
            (
                ShapeType::String,
                Some("STRING_VALUE can not be converted to a String"),
            ),
            (ShapeType::Float, None),
            (ShapeType::Double, None),
            (ShapeType::Timestamp, None),
            (ShapeType::Blob, None),
            (ShapeType::Document, None),
            (ShapeType::List, None),
        ];
        for (target, expected) in rows {
            let stated = coercion_sentence(
                ::service_common::json_wire_values::STRING_VALUE,
                target,
            );
            assert_eq!(
                stated.as_deref(),
                expected,
                "case {target:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
