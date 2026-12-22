// SPDX-License-Identifier: CC0-1.0

//! `ConnectorServerException`, as the WIRE carries it: the modelled message, plus the error
//! code AppFlow reports beside it.
//!
//! WHY THIS MODULE EXISTS. `#[smithy_macros::smithy(shape = ...)]` derives an error
//! structure's `Schema`, its `shape_name`, its `Display` and its serializer from the on-disk
//! model's member list, and it admits EXACTLY that list: a Rust field with no member behind it
//! is a compile error, so a member the service really reports but the published model omits
//! cannot be declared through the derive at all. AppFlow reports one such member on this
//! shape — `errorCode`, the code that classifies a connector failure for a client branching on
//! it rather than on the sentence — so this module emits for `ConnectorServerException` the
//! same items the derive emits: one member schema per member (index = its position in the
//! member list), the `SCHEMA_CONNECTOR_SERVER_EXCEPTION` static each operation's generated
//! error enum references by name, `shape_name` (the wire `x-amzn-errortype`, the model's shape
//! name unchanged), `Display`, `Error` and `SerializableStruct`. The connector configuration
//! beside it needs the same treatment for the same reason (see
//! [`super::connector_configuration_wire`]).
//!
//! The model's own member keeps the index and the name the model gives it; the member it does
//! not declare is appended LAST, with its shape id in a namespace of its own
//! ([`RECORDED_NAMESPACE`]), so it can neither claim to be modelled nor collide with a member
//! the model may declare later — a model refresh only has to move it into place and put the
//! derive back. The ids never leave the process: the JSON codec writes a member's NAME as the
//! object key.
//!
//! WHAT IS DELIBERATELY ABSENT, for the same reason the derive's own output would be inert
//! here: the constraint traits (the validating walk runs on operation INPUTS only, and an
//! error shape is output-only) and a deserializer (nothing reads an error of this service back
//! off the wire). The status (400) and the `x-amzn-errortype` still come from the model,
//! through the generated error enum.

use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType};

/// The namespace the model's own shapes sit in.
const MODEL_NAMESPACE: &str = "com.amazonaws.appflow";

/// The namespace a member the published model does not declare sits in: NOT this service's
/// own, so a hand-written member can never be mistaken for a modelled one.
const RECORDED_NAMESPACE: &str = "com.amazonaws.appflow.recorded";

/// The model's `message` member. `with_xml_name("Message")` is what the derive puts on a
/// member named `message`, so the XML envelopes keep their own casing — inert for this
/// restJson1 service, and kept so this static is what the derive would emit.
static CONNECTOR_SERVER_EXCEPTION_M_MESSAGE: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.appflow#ConnectorServerException$message",
        MODEL_NAMESPACE,
        "message",
    ),
    ShapeType::String,
    "message",
    0,
)
.with_xml_name("Message");

/// The member the published model does not declare: the same schema, with its shape id in
/// [`RECORDED_NAMESPACE`].
static CONNECTOR_SERVER_EXCEPTION_M_ERROR_CODE: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.appflow.recorded#ConnectorServerException$errorCode",
        RECORDED_NAMESPACE,
        "errorCode",
    ),
    ShapeType::String,
    "errorCode",
    1,
);

/// The schema of `ConnectorServerException`, named as the derive names it so the generated
/// per-operation error enums resolve it unchanged.
pub static SCHEMA_CONNECTOR_SERVER_EXCEPTION: Schema = Schema::new_struct(
    ShapeId::from_static(
        "com.amazonaws.appflow#ConnectorServerException",
        MODEL_NAMESPACE,
        "ConnectorServerException",
    ),
    ShapeType::Structure,
    &[
        &CONNECTOR_SERVER_EXCEPTION_M_MESSAGE,
        &CONNECTOR_SERVER_EXCEPTION_M_ERROR_CODE,
    ],
);

/// "An error occurred when retrieving data from the connector endpoint."
///
/// `error_code` is reported only where AppFlow reports one: it is the member beyond the
/// published model, so a failure this service raises without one puts nothing on the wire for
/// it rather than an empty value.
#[derive(Debug, Clone, Default)]
pub struct ConnectorServerException {
    pub message: Option<String>,
    pub error_code: Option<String>,
}

impl ConnectorServerException {
    /// The wire error code (`x-amzn-errortype`): the model's shape name, unchanged.
    pub const fn shape_name() -> &'static str {
        "ConnectorServerException"
    }
}

impl ::std::fmt::Display for ConnectorServerException {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        write!(f, "ConnectorServerException")?;
        if let Some(message) = &self.message {
            write!(f, ": {message}")?;
        }
        Ok(())
    }
}

impl ::std::error::Error for ConnectorServerException {}

impl SerializableStruct for ConnectorServerException {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        if let Some(message) = self.message.as_ref() {
            s.write_string(&CONNECTOR_SERVER_EXCEPTION_M_MESSAGE, message.as_str())?;
        }
        if let Some(error_code) = self.error_code.as_ref() {
            s.write_string(&CONNECTOR_SERVER_EXCEPTION_M_ERROR_CODE, error_code.as_str())?;
        }
        Ok(())
    }
}
