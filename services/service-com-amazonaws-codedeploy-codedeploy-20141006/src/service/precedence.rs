// SPDX-License-Identifier: CC0-1.0

//! The machinery the pre-dispatch layers of this service share: reading a
//! request the framework's validating walk would refuse, and answering it with
//! one of this service's own modelled errors instead.
//!
//! The framework validates a whole input against the operation's generated
//! schema and refuses a modelled constraint BEFORE `handle` runs
//! (`vendor/smithy-server-runtime/src/operation.rs`), so for a request that
//! breaks one of those constraints the member refusal reaches the caller first
//! — ahead of refusals CodeDeploy answers BEFORE it judges the body's member
//! values. The one seam a service has before dispatch
//! (`smithy_server_runtime::Service::override_operation`) is where that order is
//! restored, and the four layers that restore it —
//! [`super::role_precedence`] for the service role a deployment group runs as,
//! [`super::application_precedence`] for the application a request is
//! addressed to, [`super::enum_refusal_precedence`] for the two member refusals
//! the refusal seam cannot word, and [`super::deployment_precedence`] for a
//! deployment that can never be continued — read the request, decide, and answer
//! the same way:
//!
//! * the body is read through [`refused_input`], which runs the same
//!   `aws_smithy_schema_server::constraints::validate` and the same generated
//!   input schema the dispatch sequence runs, so a layer cannot disagree with
//!   the walk that would otherwise follow it. A request whose body the walk
//!   ACCEPTS is never claimed: its handler already answers in the right order;
//! * the answer is the service's own modelled shape ([`Answer`]), rendered
//!   through the same protocol call the framework's error tail makes, so a
//!   refusal worded here and one worded in a handler are indistinguishable on
//!   the wire;
//! * the request is served by [`serve`], which measures it exactly as the
//!   framework's dispatch sequence measures a modelled failure and falls through
//!   to the modelled operation when the layer turns out to owe no answer.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::serde::SerializableStruct;
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::validate;
use aws_smithy_schema_server::ProtocolError;
use smithy_server_runtime::{
    BoxFuture, DeserializableStruct, ErasedServiceDefinition, OperationContext, OperationError,
    Refused, ServerHttpProtocol, Service, Violation,
};

/// The status every refusal answered here carries: the modelled error shapes
/// these layers answer with are all `@httpError 400`
/// (`smithy_query(query="operation",operation="CreateDeploymentGroup")` and
/// `…="ListDeployments"` report it for each of them).
const REFUSAL_STATUS: u16 = 400;

/// One answer a pre-dispatch layer gives: the modelled exception shape, the
/// schema and `__type` it is reported under, and the sentence it states.
///
/// Holds the exception as a serializable shape rather than as an enum of the
/// shapes any one layer can answer, so a new layer answering another of this
/// service's modelled errors needs nothing here.
pub struct Answer {
    /// The modelled exception, as the protocol serializes it.
    exception: Box<dyn SerializableStruct + Send + Sync>,
    /// That shape's generated schema.
    schema: &'static Schema,
    /// The shape name a client branches on.
    shape_name: &'static str,
    /// The sentence the exception carries, kept beside it for the envelope the
    /// protocol cannot render the shape into.
    message: String,
}

impl Answer {
    /// The answer that reports `exception` under `shape_name`, stating
    /// `message`.
    pub fn new(
        exception: impl SerializableStruct + Send + Sync + 'static,
        schema: &'static Schema,
        shape_name: &'static str,
        message: String,
    ) -> Self {
        Self {
            exception: Box::new(exception),
            schema,
            shape_name,
            message,
        }
    }

    /// This answer as a response in the service's own protocol envelope,
    /// serialized through the same protocol call the framework's error tail
    /// makes.
    ///
    /// FAIL CLOSED: a request is claimed only when an answer fires, so it must
    /// never fall through to a handler that would report something else. Where
    /// the modelled envelope cannot be rendered at all, the same code and
    /// message are answered through the service's framework-refusal envelope
    /// instead.
    pub fn response(self, definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> RtResponse {
        let code = self.shape_name.to_string();
        let message = self.message.clone();
        // The codec of the protocol THIS request arrived in, so an answer worded
        // here travels in the same envelope the framework's error tail would
        // have used for it, whichever of the service's wire formats the client
        // speaks.
        definition
            .wire_protocol(req)
            .protocol()
            .serialize_error(
                self.as_serializable(),
                self.variant_schema(),
                self.shape_name(),
                self.http_status(),
            )
            .ok()
            .unwrap_or_else(|| {
                definition.refusal_response(
                    ProtocolError::Invalid(Vec::new()),
                    Some(Refused { code, message }),
                    req,
                )
            })
    }
}

impl OperationError for Answer {
    fn as_serializable(&self) -> &dyn SerializableStruct {
        &*self.exception
    }

    fn variant_schema(&self) -> &'static Schema {
        self.schema
    }

    fn shape_name(&self) -> &'static str {
        self.shape_name
    }

    fn http_status(&self) -> u16 {
        REFUSAL_STATUS
    }

    fn query_error_code(&self) -> Option<&'static str> {
        // Neither wire format this service declares carries an `awsQueryError`
        // code at all; every shape is reported by its own name.
        None
    }
}

impl std::fmt::Debug for Answer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Answer")
            .field("shape_name", &self.shape_name)
            .field("message", &self.message)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Display for Answer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.shape_name, self.message)
    }
}

impl std::error::Error for Answer {}

/// Read the request into `T` and report the violations the framework's own
/// validating walk finds in it, or `None` when the walk ACCEPTS the body — the
/// case no layer has a question about — or when the body cannot be read at all,
/// which is the framework's refusal and not a layer's question.
///
/// The read goes through the protocol and schema the dispatch sequence uses, so
/// a layer reads exactly the value the handler would be given.
pub fn refused_input<T: DeserializableStruct + SerializableStruct>(
    protocol: &dyn ServerHttpProtocol,
    schema: &'static Schema,
    req: &RtRequest,
) -> Option<(T, Vec<Violation>)> {
    let mut deserializer = protocol.deserialize_input(req, schema).ok()?;
    let input = T::deserialize(&mut *deserializer).ok()?;
    let violations = validate(&input, schema);
    if violations.is_empty() {
        return None;
    }
    Some((input, violations))
}

/// Serve one claimed request: the answer `answer_for` owes it, or the modelled
/// operation the routing key names when it owes none after all.
///
/// `answer_for` is handed the routing key, the protocol the request arrived in
/// and the request, which is everything the decision in
/// `Service::override_operation` was made from, so a layer re-derives the same
/// answer here rather than carrying it across the seam.
pub fn serve<'r, F>(
    svc: &'r dyn Service,
    req: &'r RtRequest,
    ctx: &'r OperationContext<'r>,
    answer_for: F,
) -> BoxFuture<'r, RtResponse>
where
    F: FnOnce(&str, &dyn ServerHttpProtocol, &RtRequest) -> Option<Answer> + Send + 'r,
{
    Box::pin(async move {
        // The service's model-derived half is read inside this block and not held
        // past it: `&dyn ErasedServiceDefinition` is not `Sync`, and the future
        // returned here is `Send`. Only the modelled operation — which is
        // `Send + Sync` — crosses the await below.
        let served = {
            let definition = svc.definition();
            // The protocol this request arrived in, not the first the model
            // declares: the key, the body and the answer all belong to it.
            let wire = definition.wire_protocol(req);
            let protocol = wire.protocol();
            let key = protocol.routing_key(req).ok();
            match key.and_then(|key| answer_for(key, protocol, req)) {
                Some(answer) => {
                    // An answer a layer gives is MEASURED exactly as the
                    // framework's own dispatch sequence measures a modelled
                    // failure, so a request served here is not invisible to a
                    // collector (`vendor/smithy-server-runtime/src/operation.rs`
                    // records the same row around its own handler call).
                    let recording = ::emulator_telemetry::recording_active();
                    let started = ::std::time::Instant::now();
                    let metadata = recording.then(|| {
                        ::smithy_server_runtime::RequestTelemetry::from_headers(
                            &ctx.parts().headers,
                        )
                        .into_metadata()
                    });
                    let _in_flight = recording
                        .then(::emulator_telemetry::global)
                        .flatten()
                        .map(::emulator_telemetry::TelemetryClient::begin_request);
                    let failure = ::emulator_telemetry::OperationFailure::classify(
                        answer.http_status(),
                        answer.shape_name(),
                    );
                    let response = answer.response(definition, req);
                    if let Some(metadata) = metadata {
                        let handle = ::emulator_telemetry::OperationHandle::folded(
                            ctx.identity().signing_name_static(),
                            key.unwrap_or_default(),
                        );
                        ::emulator_telemetry::record_generated_operation_with_handle(
                            &handle,
                            started.elapsed(),
                            Some(failure),
                            metadata,
                        );
                    }
                    Ok(response)
                }
                None => match key.and_then(|key| definition.routing_table().get(key)) {
                    // The modelled operation records its own row, so nothing is
                    // measured here for a request that falls through.
                    Some(operation) => Err(operation),
                    // Unreachable: a layer is only ever handed a request whose
                    // routing key named a modelled operation. It must not answer
                    // the framework's routing failure — that is a 501
                    // `NotImplemented`, which would report a request this service
                    // DOES serve as an operation nobody wrote — so the request is
                    // refused as the invalid input it was claimed for.
                    None => Ok(definition
                        .framework_error_response(ProtocolError::Invalid(Vec::new()), req)),
                },
            }
        };
        match served {
            Ok(response) => response,
            Err(operation) => operation.run(svc, req, ctx).await,
        }
    })
}
