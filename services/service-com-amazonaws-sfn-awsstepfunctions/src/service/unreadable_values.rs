// SPDX-License-Identifier: CC0-1.0

//! This service's request-DESERIALIZATION layer: how a body value the modelled member it is
//! bound to cannot be READ from is refused.
//!
//! # The rule
//!
//! Two refusals happen before a handler runs, and they are not the same error class:
//!
//! * a value whose JSON class the modelled type of the member it is bound to cannot be read
//!   from — a quoted literal where the model declares a boolean, an object where it declares
//!   a list — never becomes a value at all. Nothing was converted and no rule the model
//!   declares was reached, so the request is refused at the DESERIALIZATION layer, under the
//!   protocol's own [`SERIALIZATION_EXCEPTION`] at [`SERIALIZATION_EXCEPTION_STATUS`], whose
//!   sentence states the two facts the caller has to reconcile: the CLASS of JSON value it
//!   sent and what that value could not be read as;
//! * a value that WAS read and then broke a rule the model declares (an absent `@required`
//!   member, a `@length`/`@range`/`@pattern`/enum break) is a CONSTRAINT refusal, which this
//!   service words itself ([`super::validation`]) and answers under that layer's own code.
//!
//! The framework renders BOTH as `ValidationException` carrying the codec's own prose
//! (`vendor/smithy-server-runtime/src/pre_dispatch.rs`, where every `ProtocolError::Serde`
//! takes that code), so a client branching on the error code to decide whether to fix its
//! serializer or fix a value takes the wrong branch, and the sentence it reads is one no
//! service states. The vendored tree is read-only from a service crate, so the separation is
//! made here, in front of dispatch, as the request layers of
//! `services/service-com-amazonaws-xray-awsxray` and
//! `services/service-com-amazonaws-storagegateway-storagegateway-20130630` do for their own
//! services.
//!
//! # Nothing about the model is written down here
//!
//! WHETHER a body can be read is decided by running the framework's OWN deserializer over it
//! ([`unreadable_value`]): the same protocol, the same input schema and the same generated
//! `DeserializableStruct` the dispatch sequence uses, so this layer cannot disagree with the
//! read that follows it, and it reaches a value at ANY depth — a member of a structure a
//! request nests inside another is read by that same deserializer. [`Probe`] wraps the
//! deserializer only to learn WHICH read failed — the failing read is handed the `Schema` of
//! the member it is reading, which names the modelled target type — and leaves the error
//! itself untouched.
//!
//! The CLASS naming and the sentence are the workspace's one statement of those questions
//! (`service_common::json_wire_values`), so this layer cannot disagree with the request
//! layers of the other services that answer them.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::serde::{
    SerdeError, SerializableStruct, ShapeDeserializer, ShapeSerializer,
};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType};
use ::aws_smithy_schema_server::ProtocolError;
use ::aws_smithy_types::{BigDecimal, BigInteger, Blob, DateTime, Document};
use ::smithy_server_runtime::{
    DeserializableStruct, ErasedServiceDefinition, Operation, ServerHttpProtocol,
};
use ::std::cell::RefCell;

/// The wire error code (`__type`) a value nothing could be read from is refused under.
///
/// It is the PROTOCOL's own error rather than one of this service's modelled shapes — the
/// model declares none for it, because the request never became an input and no operation
/// ran to answer with an error of its own — so it is named in the namespace of the front
/// end that answers it rather than in this service's model namespace, which is why it passes
/// through [`super::wire::error_shape_id`] unchanged. A client reads it to learn that what
/// it has to fix is the request's FORM rather than one of its values.
pub const SERIALIZATION_EXCEPTION: &str = "com.amazon.coral.service#SerializationException";

/// The status such a refusal carries: the caller sent something that cannot be read, so it
/// is a client error — the one status this endpoint answers every client refusal with
/// ([`super::wire::CLIENT_ERROR_STATUS`]).
pub const SERIALIZATION_EXCEPTION_STATUS: u16 = super::wire::CLIENT_ERROR_STATUS;

/// What the sentence states a BOOLEAN target as for a value that arrived as a QUOTED
/// LITERAL, article included.
///
/// RECORDED, and the one phrase of this sentence that is not the grammatical article of the
/// target type: a quoted literal bound to a boolean member is refused with "an" though
/// `Boolean` opens on a consonant, while the same member carrying a value of any other class
/// is refused with the grammatical "a Boolean" — so the front end states the two refusals in
/// two different words, and the phrase cannot be derived from the target alone. (The same
/// non-grammatical phrase is recorded for a quoted literal by
/// `services/service-com-amazonaws-storagegateway-storagegateway-20130630`.) Every other
/// target is stated with its grammatical article, which is what every recorded refusal of
/// this tree shows ([`coercion_sentence`]).
const BOOLEAN_TARGET_FOR_A_QUOTED_LITERAL: &str = "an Boolean";

/// The member of the refusal's shape the sentence is carried under.
///
/// Capitalised: the protocol-level refusal states its reason under `Message`, unlike the
/// lowercase `message` of this service's own modelled errors and of the framework's
/// constraint envelope. A client reading a serialization refusal finds the sentence under no
/// other name.
const MESSAGE_MEMBER: &str = "Message";

/// The READ of one request's body as one operation's input shape, as this layer hands it
/// over: a function pointer per input TYPE, so the body below is compiled once for every
/// operation of this service instead of once per operation.
pub(super) type ReadInput = fn(&mut dyn ShapeDeserializer) -> Result<(), SerdeError>;

/// Read a request's body as `Op`'s own input shape — the generated
/// `DeserializableStruct::deserialize` the dispatch sequence reads it with, so this layer
/// reads exactly what that sequence would.
///
/// The ONLY thing about the input type in this layer, which is why it is the only thing
/// named per operation: the built input is dropped, because what this layer reports is
/// whether the read SUCCEEDED and, when it did not, which read failed.
pub(super) fn reading_the_input_of<Op: Operation>(
    deserializer: &mut dyn ShapeDeserializer,
) -> Result<(), SerdeError> {
    <Op::Input as DeserializableStruct>::deserialize(deserializer).map(|_built| ())
}

/// The sentence refusing `req`, when a value its body carries — at any depth — cannot be
/// read into the modelled type of the member it is bound to.
///
/// `None` is "nothing for THIS layer to refuse", which covers several outcomes
/// deliberately: the body read cleanly; the body could not be reached at all, so there is no
/// value to describe and the framework's own rendering stands; or the read failed for a
/// reason that is NOT a coercion — an absent `@required` member, a document the grammar
/// cannot hold — which is the constraint layer's refusal or the framework's, unchanged by
/// this layer.
///
/// One unreadable value is named — the FIRST read that failed, which is the one the caller
/// has to fix first and the one the codec stopped at — because the refusal is the protocol's
/// single marshalling failure rather than a list of breaks.
pub(super) fn unreadable_value(
    read: ReadInput,
    protocol: &dyn ServerHttpProtocol,
    input_schema: &Schema,
    req: &RtRequest,
) -> Option<String> {
    let mut deserializer = protocol.deserialize_input(req, input_schema).ok()?;
    let found: RefCell<Option<String>> = RefCell::new(None);
    let read = {
        let mut probe = Probe {
            inner: &mut *deserializer,
            found: &found,
        };
        read(&mut probe)
    };
    drop(deserializer);
    // A read that SUCCEEDED refuses nothing here: whatever the values then break is the
    // constraint layer's to state.
    read.err()?;
    found.into_inner()
}

/// The framework's deserializer, watched.
///
/// Every method forwards to the real deserializer and returns its answer unchanged — this is
/// not a codec, and it reimplements no part of one. The ONE thing it adds is that a read
/// which fails on a JSON type mismatch is recorded with the modelled target type that read
/// was handed, which the error alone does not carry. The first such read wins: it is the one
/// the caller has to fix first, and the reads after it are reading a body the parser has
/// already left.
struct Probe<'d, 'f> {
    inner: &'d mut (dyn ShapeDeserializer + 'd),
    found: &'f RefCell<Option<String>>,
}

/// Record `error` as a coercion failure of `schema`'s modelled type, when that is what it
/// is, and return it untouched.
///
/// A free function rather than a method, so a failing read can hand it the recorder while
/// the deserializer it is reading through is still borrowed. The first record wins, which is
/// why a nested read's own failure is never overwritten by the container it propagates
/// through.
fn note_in(found: &RefCell<Option<String>>, schema: &Schema, error: SerdeError) -> SerdeError {
    let Some(class) = value_class(&error) else {
        return error;
    };
    let mut held = found.borrow_mut();
    if held.is_none() {
        *held = Some(coercion_sentence(class, schema.shape_type()));
    }
    error
}

/// The CLASS of JSON value a codec refusal is about, or `None` when the refusal is not about
/// a value's type.
///
/// The codec states a type mismatch as "expected <the type it wanted>, got <the JSON type it
/// found>" and a number outside the modelled integral width as "number … does not fit in
/// <width>" (`vendor/smithy-schema-server/src/json.rs`, where `TokenKind`'s `Display` is the
/// vocabulary of the tail). Those are the two refusals a value's own type earns; every other
/// codec failure — an absent member, text that is not a timestamp, a truncated body — says
/// nothing about a JSON type and is left to the layers that word it.
///
/// JSON `null` is deliberately NOT a class: a null is absence, not a type error, and an
/// absent member is the constraint layer's refusal.
///
/// The wordings this reads are PINNED by [`tests::the_codec_wordings_this_layer_reads`], so
/// a change to them in the vendored codec fails loudly here instead of silently sending
/// every coercion failure back to the framework's `ValidationException`.
fn value_class(error: &SerdeError) -> Option<&'static str> {
    use ::service_common::json_wire_values as classes;
    let stated = error.to_string();
    if stated.contains("does not fit in") {
        return Some(classes::NUMBER_VALUE);
    }
    let found = stated.strip_prefix("expected ")?.split(", got ").nth(1)?;
    match found {
        "string" => Some(classes::STRING_VALUE),
        "number" => Some(classes::NUMBER_VALUE),
        "boolean" => Some(classes::BOOLEAN_VALUE),
        "array start" => Some(classes::ARRAY_VALUE),
        "object start" => Some(classes::OBJECT_VALUE),
        // "null", and the framing tokens ("object key", "array end", …), which describe
        // where the parser is rather than a value a caller sent.
        _ => None,
    }
}

/// The sentence a value of `class` bound to a member the model types as `target` is refused
/// with: the class of value the request sent and the modelled type it could not be read as.
///
/// The sentence and the class vocabulary are the shared ones
/// (`service_common::json_wire_values`), which states the target with its GRAMMATICAL
/// article — what every recorded refusal of this tree shows — with the one pair this front
/// end words its own way ([`BOOLEAN_TARGET_FOR_A_QUOTED_LITERAL`]). The refusal names the
/// CLASS and never the value: that is what the service states, and it keeps a caller from
/// amplifying a long value into a long response.
fn coercion_sentence(class: &str, target: ShapeType) -> String {
    if matches!(target, ShapeType::Boolean)
        && class == ::service_common::json_wire_values::STRING_VALUE
    {
        return ::service_common::json_wire_values::unreadable_message(
            class,
            BOOLEAN_TARGET_FOR_A_QUOTED_LITERAL,
        );
    }
    ::service_common::json_wire_values::coercion_message(class, target)
}

/// Forward one scalar read to the real deserializer, recording a JSON type mismatch against
/// the modelled type that read was handed.
///
/// `found` is copied out of `self` BEFORE the read starts, so the recorder is still reachable
/// while the deserializer underneath is mutably borrowed.
macro_rules! watched_reads {
    ($($method:ident -> $value:ty),+ $(,)?) => {
        $(
            fn $method(&mut self, schema: &Schema) -> Result<$value, SerdeError> {
                let found = self.found;
                self.inner
                    .$method(schema)
                    .map_err(|error| note_in(found, schema, error))
            }
        )+
    };
}

impl ShapeDeserializer for Probe<'_, '_> {
    fn read_struct(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(&Schema, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        let found = self.found;
        let mut watched = |member: &Schema, inner: &mut dyn ShapeDeserializer| {
            let mut probe = Probe { inner, found };
            consumer(member, &mut probe)
        };
        self.inner
            .read_struct(schema, &mut watched)
            .map_err(|error| note_in(found, schema, error))
    }

    fn read_list(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(&mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        let found = self.found;
        let mut watched = |inner: &mut dyn ShapeDeserializer| {
            let mut probe = Probe { inner, found };
            consumer(&mut probe)
        };
        self.inner
            .read_list(schema, &mut watched)
            .map_err(|error| note_in(found, schema, error))
    }

    fn read_map(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(String, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        let found = self.found;
        let mut watched = |key: String, inner: &mut dyn ShapeDeserializer| {
            let mut probe = Probe { inner, found };
            consumer(key, &mut probe)
        };
        self.inner
            .read_map(schema, &mut watched)
            .map_err(|error| note_in(found, schema, error))
    }

    // Every value read, forwarded and watched. The list is the trait's own scalar surface;
    // the modelled target type is the one each read is handed.
    watched_reads! {
        read_boolean -> bool,
        read_byte -> i8,
        read_short -> i16,
        read_integer -> i32,
        read_long -> i64,
        read_float -> f32,
        read_double -> f64,
        read_big_integer -> BigInteger,
        read_big_decimal -> BigDecimal,
        read_string -> String,
        read_blob -> Blob,
        read_timestamp -> DateTime,
        read_document -> Document,
    }

    fn read_null(&mut self) -> Result<(), SerdeError> {
        self.inner.read_null()
    }

    fn is_null(&self) -> bool {
        self.inner.is_null()
    }

    fn container_size(&self) -> Option<usize> {
        self.inner.container_size()
    }
}

/// Schema for the member the refusal's sentence is carried under.
///
/// The awsJson codec takes a member's wire key from its `@jsonName` or its member name, so
/// the name given here IS the key written ([`MESSAGE_MEMBER`]).
static SERIALIZATION_MESSAGE: Schema = Schema::new_member(
    ShapeId::from_static(
        "smithy.framework#SerializationException$Message",
        "smithy.framework",
        MESSAGE_MEMBER,
    ),
    ShapeType::String,
    MESSAGE_MEMBER,
    0,
)
.with_json_name(MESSAGE_MEMBER);

/// Schema for the serialization refusal's shape.
///
/// In the `smithy.framework` namespace for the same reason as the scaffold's synthetic
/// shapes ([`crate::scaffolded`]): this shape is in no service's model, so it must not
/// collide with a modelled one — and the namespace is what keeps the wire `__type` the code
/// this layer hands the serializer ([`SERIALIZATION_EXCEPTION`]) rather than a shape id in
/// this service's own model namespace ([`super::wire::error_shape_id`]).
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
/// [`SERIALIZATION_EXCEPTION`] at [`SERIALIZATION_EXCEPTION_STATUS`], with the sentence under
/// the capitalised member, in the envelope of the protocol `req` is served in.
///
/// The protocol writes one string member into its own envelope, so this cannot fail; a codec
/// that somehow could not is answered in the envelope the framework renders a malformed
/// request in, at the same status.
pub(super) fn refusal_response(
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
    use ::aws_smithy_schema::codec::Codec;
    use ::aws_smithy_schema_server::json::JsonCodec;

    /// Read `body` into `T` through the same watching probe the request layer drives, and
    /// report what it recorded — the JSON codec alone, so the case is about the codec's
    /// refusal and nothing else.
    fn recorded<T: DeserializableStruct>(body: &str) -> Option<String> {
        // The awsJson configuration, which is this service's
        // ([`super::super::wire::SwfJsonProtocol`]): a member's wire key is its Smithy
        // member name.
        let codec = JsonCodec::new();
        let mut deserializer = codec.create_deserializer(body.as_bytes());
        let found: RefCell<Option<String>> = RefCell::new(None);
        {
            let mut probe = Probe {
                inner: &mut deserializer,
                found: &found,
            };
            if T::deserialize(&mut probe).is_ok() {
                return None;
            }
        }
        found.into_inner()
    }

    /// One row's read: the input shape of the operation the body is sent to, bound to the
    /// probe above.
    type Recorded = fn(&str) -> Option<String>;

    /// RULE: a body value whose JSON class the modelled type of the member it is bound to
    /// cannot be read from is recorded with the sentence naming that class and that type —
    /// at the TOP level of the request and inside a structure it nests, since the codec
    /// reads both; a value that reads, and a read that failed for a reason that is not a
    /// type mismatch, record nothing.
    ///
    /// The rows span what the rule generalises over: the class of value sent, the modelled
    /// type of the member it is bound to, the DEPTH the member sits at (a member of the
    /// request, a member of a structure nested in it, a member of a list's element) and
    /// whether that pair reads at all — over four input shapes of this service, including
    /// members no recording of this API reaches.
    #[test]
    fn the_refusal_names_the_class_and_the_modelled_target() {
        use crate::ops::types::{
            CreateStateMachineInput, StartExecutionInput, TagResourceInput, UpdateStateMachineInput,
        };

        // (case, the read, the body, the sentence the probe records)
        let rows: [(&str, Recorded, &str, Option<&str>); 11] = [
            (
                "a quoted literal bound to a nested boolean member",
                recorded::<UpdateStateMachineInput>,
                r#"{"stateMachineArn":"arn","tracingConfiguration":{"enabled":"true"}}"#,
                Some("STRING_VALUE can not be converted to an Boolean"),
            ),
            (
                "a number bound to a nested boolean member",
                recorded::<UpdateStateMachineInput>,
                r#"{"stateMachineArn":"arn","tracingConfiguration":{"enabled":1}}"#,
                Some("NUMBER_VALUE can not be converted to a Boolean"),
            ),
            (
                "a flag bound to a nested boolean member reads",
                recorded::<UpdateStateMachineInput>,
                r#"{"stateMachineArn":"arn","tracingConfiguration":{"enabled":true}}"#,
                None,
            ),
            (
                "a quoted literal bound to a boolean member of the request",
                recorded::<UpdateStateMachineInput>,
                r#"{"stateMachineArn":"arn","publish":"true"}"#,
                Some("STRING_VALUE can not be converted to an Boolean"),
            ),
            (
                "a list where a structure is modelled",
                recorded::<UpdateStateMachineInput>,
                r#"{"stateMachineArn":"arn","tracingConfiguration":[true]}"#,
                Some("ARRAY_VALUE can not be converted to a Structure"),
            ),
            (
                "a number bound to a string member",
                recorded::<UpdateStateMachineInput>,
                r#"{"stateMachineArn":7}"#,
                Some("NUMBER_VALUE can not be converted to a String"),
            ),
            (
                "a flag bound to a string member",
                recorded::<CreateStateMachineInput>,
                r#"{"name":true,"definition":"{}"}"#,
                Some("BOOLEAN_VALUE can not be converted to a String"),
            ),
            (
                "text where a list is modelled",
                recorded::<TagResourceInput>,
                r#"{"resourceArn":"arn","tags":"team"}"#,
                Some("STRING_VALUE can not be converted to a List"),
            ),
            (
                "a number bound to a string member of a list's element",
                recorded::<TagResourceInput>,
                r#"{"resourceArn":"arn","tags":[{"key":7,"value":"x"}]}"#,
                Some("NUMBER_VALUE can not be converted to a String"),
            ),
            (
                "a body whose every value reads",
                recorded::<StartExecutionInput>,
                r#"{"stateMachineArn":"arn","name":"run"}"#,
                None,
            ),
            (
                // An absent `@required` member is the constraint layer's refusal: the read
                // fails, and this layer records nothing for it.
                "a member the request does not carry",
                recorded::<StartExecutionInput>,
                r#"{"name":"run"}"#,
                None,
            ),
        ];
        for (case, read, body, expected) in rows {
            let stated = read(body);
            assert_eq!(
                stated.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// The codec wordings [`value_class`] reads, pinned.
    ///
    /// This layer learns the CLASS of value a caller sent from the text of the vendored
    /// codec's own refusal ("expected <type>, got <json type>", "number … does not fit in
    /// <width>"), which is the only place it is stated. The tree it comes from is read-only
    /// from here, so this case is what makes a change to those wordings fail loudly instead
    /// of quietly sending every coercion failure back to the framework's
    /// `ValidationException`.
    #[test]
    fn the_codec_wordings_this_layer_reads() {
        // (case, the class the codec's own refusal names, the class this layer reads)
        for (case, stated, expected) in [
            (
                "a string where a boolean is modelled",
                "expected boolean, got string",
                Some(::service_common::json_wire_values::STRING_VALUE),
            ),
            (
                "a boolean where a number is modelled",
                "expected number, got boolean",
                Some(::service_common::json_wire_values::BOOLEAN_VALUE),
            ),
            (
                "a number where a string is modelled",
                "expected string, got number",
                Some(::service_common::json_wire_values::NUMBER_VALUE),
            ),
            (
                "an array where a structure is modelled",
                "expected object start, got array start",
                Some(::service_common::json_wire_values::ARRAY_VALUE),
            ),
            (
                "an object where a list is modelled",
                "expected array start, got object start",
                Some(::service_common::json_wire_values::OBJECT_VALUE),
            ),
            (
                "a number past the modelled integral width",
                "number 2147483648 does not fit in i32",
                Some(::service_common::json_wire_values::NUMBER_VALUE),
            ),
            // Not a statement about a value a caller sent.
            ("a null", "expected boolean, got null", None),
            ("a framing token", "expected object key or end, got array end", None),
            ("an absent member", "missing required member 'name'", None),
        ] {
            let read = value_class(&SerdeError::custom(stated));
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: the sentence names the class, then what the value could not be read into — the
    /// modelled type with its grammatical article, with the one pair this front end words
    /// its own way: a QUOTED LITERAL bound to a boolean member, which is refused with the
    /// non-grammatical phrase it is recorded with, where every other class bound to that
    /// same member is refused with the grammatical one.
    #[test]
    fn the_sentence_states_the_target_as_this_service_words_it() {
        use ::service_common::json_wire_values as classes;

        // (the class sent, the modelled type of the member, the sentence it states)
        for (class, target, expected) in [
            (
                classes::STRING_VALUE,
                ShapeType::Boolean,
                "STRING_VALUE can not be converted to an Boolean",
            ),
            (
                classes::NUMBER_VALUE,
                ShapeType::Boolean,
                "NUMBER_VALUE can not be converted to a Boolean",
            ),
            (
                classes::OBJECT_VALUE,
                ShapeType::Boolean,
                "OBJECT_VALUE can not be converted to a Boolean",
            ),
            (
                classes::STRING_VALUE,
                ShapeType::Integer,
                "STRING_VALUE can not be converted to an Integer",
            ),
            (
                classes::STRING_VALUE,
                ShapeType::Long,
                "STRING_VALUE can not be converted to a Long",
            ),
            (
                classes::NUMBER_VALUE,
                ShapeType::String,
                "NUMBER_VALUE can not be converted to a String",
            ),
            (
                classes::STRING_VALUE,
                ShapeType::List,
                "STRING_VALUE can not be converted to a List",
            ),
            (
                classes::ARRAY_VALUE,
                ShapeType::Structure,
                "ARRAY_VALUE can not be converted to a Structure",
            ),
        ] {
            let stated = coercion_sentence(class, target);
            assert_eq!(
                stated, expected,
                "case {class}/{target:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
