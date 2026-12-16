// SPDX-License-Identifier: CC0-1.0

//! The wire this service answers on: its model's own `restJson1`, with the framing an answer
//! that carries NO CONTENT needs.
//!
//! `TagResource` and `UntagResource` are this model's two members-less output structures
//! (`smithy_query(query="shape", shape="TagResourceResponse,UntagResourceResponse")`), so a
//! successful tag mutation leaves its caller nothing to parse and the success carries no
//! content. The STATUS is stated on each of those operations (`Operation::SUCCESS_STATUS`);
//! what an operation cannot state is the BODY, because the protocol's serializer renders a
//! members-less output structure as the empty JSON object — it is a `structure`, not
//! `smithy.api#Unit`, which is the one shape the renderers treat as bodyless.
//! `service_common::no_content_responses` is this tree's one reading of that framing and is
//! called rather than restated.
//!
//! [`Inspector2RestJson`] is where this service takes it: `Service::override_protocol`, the one
//! seam every response a modelled operation produces passes through. Everything else is the
//! protocol's own — routing, request deserialization, every answer that CARRIES content, and
//! every modelled failure, byte for byte.

use ::aws_smithy_runtime_api::http::{Request as WireRequest, Response as WireResponse};
use ::aws_smithy_schema::serde::{SerializableStruct, ShapeDeserializer};
use ::aws_smithy_schema::{Schema, ShapeId};
use ::aws_smithy_schema_server::{ProtocolError, RestJsonServerProtocol, ServerProtocol};
use ::service_common::no_content_responses::without_content;

/// This service's wire protocol: the model's `restJson1` with a response at the no-content
/// status framed as one that carries no content.
#[derive(Debug)]
pub struct Inspector2RestJson {
    inner: RestJsonServerProtocol,
}

impl Inspector2RestJson {
    /// Build the protocol once, at service construction: `Service::override_protocol` hands
    /// back a borrow of it and must never build one per request.
    ///
    /// The route table is EMPTY by design. A protocol's routes are read by
    /// [`ServerProtocol::routing_key`] alone, and the router resolves a request's operation
    /// through the generated `ServiceDefinition`'s own protocol (whose table is the model's);
    /// an author-overridden protocol drives only the modelled sequence —
    /// `deserialize_input`, `serialize_output`, `serialize_error` — none of which consults
    /// routes.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: RestJsonServerProtocol::new(&[]),
        }
    }
}

impl Default for Inspector2RestJson {
    fn default() -> Self {
        Self::new()
    }
}

impl ServerProtocol for Inspector2RestJson {
    type Request = WireRequest;
    type Response = WireResponse;

    fn protocol_id(&self) -> &ShapeId {
        self.inner.protocol_id()
    }

    fn routing_key<'a>(&self, request: &'a Self::Request) -> Result<&'a str, ProtocolError> {
        self.inner.routing_key(request)
    }

    fn deserialize_input<'a>(
        &self,
        request: &'a Self::Request,
        input_schema: &Schema,
    ) -> Result<Box<dyn ShapeDeserializer + 'a>, ProtocolError> {
        // The request side is the protocol's own.
        self.inner.deserialize_input(request, input_schema)
    }

    /// The protocol's own rendering of the modelled success, framed as an answer that carries
    /// no content when that is what its status says it is. A success whose output carries
    /// members is returned exactly as rendered.
    fn serialize_output(
        &self,
        output: &dyn SerializableStruct,
        output_schema: &Schema,
        operation_name: &str,
        success_status: u16,
    ) -> Result<Self::Response, ProtocolError> {
        let rendered =
            self.inner
                .serialize_output(output, output_schema, operation_name, success_status)?;
        Ok(without_content(rendered))
    }

    /// A modelled failure is returned exactly as the protocol rendered it: the framing above
    /// is the SUCCESS rule — an output structure with no member — and an error body is
    /// content, at whatever status its shape declares.
    fn serialize_error(
        &self,
        error: &dyn SerializableStruct,
        error_schema: &Schema,
        error_code: &str,
        http_status: u16,
    ) -> Result<Self::Response, ProtocolError> {
        self.inner
            .serialize_error(error, error_schema, error_code, http_status)
    }

    fn serialize_event_stream_message(
        &self,
        event_type: &str,
        is_exception: bool,
        event: &dyn SerializableStruct,
        event_schema: &Schema,
    ) -> Result<Self::Response, ProtocolError> {
        self.inner
            .serialize_event_stream_message(event_type, is_exception, event, event_schema)
    }
}
