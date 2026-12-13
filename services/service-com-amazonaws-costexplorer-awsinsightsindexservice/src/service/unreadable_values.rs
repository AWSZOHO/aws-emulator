// SPDX-License-Identifier: CC0-1.0

//! This service's request-DESERIALIZATION layer: how a value the modelled member it is
//! bound to cannot be READ from is refused.
//!
//! Two refusals happen before a handler runs, and they are not the same error class:
//!
//! * a value whose JSON class the modelled type of its member cannot hold — a string where
//!   the model declares an integer, a number where it declares a string, a scalar where it
//!   declares a list — never becomes a value at all. Nothing of the request was read, so no
//!   operation ran and no member can be reported: it is a protocol-level SERIALIZATION
//!   failure, answered with [`SERIALIZATION_EXCEPTION`] at
//!   [`SERIALIZATION_EXCEPTION_STATUS`], stating the two facts the caller has to reconcile
//!   — the CLASS of value it sent and the modelled type that value could not become;
//! * a value that WAS read and then broke a rule (an absent `@required` member, a
//!   `@length`/`@range`/`@pattern`/enum violation, or one of the rules this service
//!   enforces in a handler) is a CONSTRAINT refusal, answered as `ValidationException`.
//!
//! The framework renders BOTH as `ValidationException` from the codec's own prose (see
//! `vendor/smithy-server-runtime/src/pre_dispatch.rs`, where every `ProtocolError::Serde`
//! takes that code), so a client branching on the error type to decide whether to fix its
//! serializer or fix a value takes the wrong branch — and that prose is carried in the
//! lowercase `message` member a modelled error uses rather than in the capitalized
//! [`MESSAGE_MEMBER`] this class states its reason in. The vendored tree is read-only from
//! a service crate, so the separation is made here, at the one seam a service has before
//! dispatch ([`crate::service::EmulatedService::override_operation`]), as
//! `services/service-com-amazonaws-keyspacesstreams-keyspacesstreams` does for its own
//! request layer.
//!
//! Nothing about the model is written down here: which members a body may carry comes off
//! the operation's own input schema ([`input_schema`]), WHETHER a value can be read into
//! the member it is bound to is the workspace's one statement of that question
//! (`service_common::json_wire_values::reads_as`), and so is the sentence
//! (`coercion_message`), so this layer cannot disagree with the request layers of the other
//! services that answer it. Only the body's own TOP level is read, as the codec reads it: a
//! member `Schema` in this framework carries its target's kind but not its target's schema,
//! so a value nested inside a structure, a list or a map is left to the codec exactly as it
//! is today.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use aws_smithy_schema::{Schema, ShapeId, ShapeType};
use serde_json::Value;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, OperationContext, Service,
};

/// The error code a request carrying a value that cannot be deserialized is refused with.
///
/// The PROTOCOL's error rather than one of this service's modelled shapes: the value never
/// became a value, so no operation ran to answer with an error of its own. The framework
/// already answers this code for an `awsJson` body it cannot process at all
/// (`pre_dispatch.rs`'s catch-all arm), which is the same refusal one unreadable member
/// earns.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// The status such a refusal is answered at: the caller sent something this API cannot
/// read, which is a fault in the request.
const SERIALIZATION_EXCEPTION_STATUS: u16 = 400;

/// The member that refusal carries its sentence in.
///
/// Spelled with a capital `M`, unlike the lowercase `message` the awsJson codec writes for
/// an error of this service's own model: a client reading a serialization refusal finds its
/// reason under no other name.
const MESSAGE_MEMBER: &str = "Message";

/// Whether this layer refuses `req`: its body carries a value the modelled member it is
/// bound to cannot be read from.
pub(super) fn refuses(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> bool {
    sentence(definition, req).is_some()
}

/// The sentence refusing `req`, when a value its body carries cannot be read into the
/// modelled type of the member it is bound to.
///
/// `None` is "nothing for THIS layer to refuse", which covers several outcomes
/// deliberately: the body reads cleanly; the body is not a JSON object, so no member of it
/// can be named (the framework's own rendering of an unreadable body stands); or the request
/// names no operation this service serves, which is the router's routing failure to answer.
fn sentence(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> Option<String> {
    let key = definition.protocol().routing_key(req).ok()?;
    unreadable_member(input_schema(key)?, req.body().bytes().unwrap_or_default())
}

/// The first member of `body` whose JSON class the modelled type of the member of `input` it
/// is bound to cannot be read from, as the sentence refusing it.
///
/// A key naming no member is ignored, exactly as the codec ignores it, and a JSON `null` is
/// ABSENCE rather than a type error — which the constraint layer answers for.
fn unreadable_member(input: &Schema, body: &[u8]) -> Option<String> {
    let Ok(Value::Object(members)) = serde_json::from_slice::<Value>(body) else {
        return None;
    };
    members
        .iter()
        .filter_map(|(key, held)| {
            Some((
                ::service_common::json_wire_values::member_by_wire_name(input, key)?,
                held,
            ))
        })
        .find_map(|(member, held)| {
            (!::service_common::json_wire_values::reads_as(member.shape_type(), held)).then(|| {
                ::service_common::json_wire_values::coercion_message(
                    ::service_common::json_wire_values::json_value_class(held),
                    member.shape_type(),
                )
            })
        })
}

/// Every operation's modelled input shape, as the generated types declare them.
///
/// Listed so [`input_schema`] can resolve one by the name a routing key carries; the
/// resolution reads the shape names off the schemas themselves, so nothing here restates
/// what the model says. Every operation this service serves is a row, because the codec
/// reads every one of their bodies the same way.
const INPUT_SCHEMAS: &[&Schema] = &[
    crate::ops::types::CREATE_ANOMALY_MONITOR_INPUT_SCHEMA,
    crate::ops::types::CREATE_ANOMALY_SUBSCRIPTION_INPUT_SCHEMA,
    crate::ops::types::CREATE_COST_CATEGORY_DEFINITION_INPUT_SCHEMA,
    crate::ops::types::DELETE_ANOMALY_MONITOR_INPUT_SCHEMA,
    crate::ops::types::DELETE_ANOMALY_SUBSCRIPTION_INPUT_SCHEMA,
    crate::ops::types::DELETE_COST_CATEGORY_DEFINITION_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_COST_CATEGORY_DEFINITION_INPUT_SCHEMA,
    crate::ops::types::GET_ANOMALIES_INPUT_SCHEMA,
    crate::ops::types::GET_ANOMALY_MONITORS_INPUT_SCHEMA,
    crate::ops::types::GET_ANOMALY_SUBSCRIPTIONS_INPUT_SCHEMA,
    crate::ops::types::GET_APPROXIMATE_USAGE_RECORDS_INPUT_SCHEMA,
    crate::ops::types::GET_COMMITMENT_PURCHASE_ANALYSIS_INPUT_SCHEMA,
    crate::ops::types::GET_COST_AND_USAGE_INPUT_SCHEMA,
    crate::ops::types::GET_COST_AND_USAGE_COMPARISONS_INPUT_SCHEMA,
    crate::ops::types::GET_COST_AND_USAGE_WITH_RESOURCES_INPUT_SCHEMA,
    crate::ops::types::GET_COST_CATEGORIES_INPUT_SCHEMA,
    crate::ops::types::GET_COST_COMPARISON_DRIVERS_INPUT_SCHEMA,
    crate::ops::types::GET_COST_FORECAST_INPUT_SCHEMA,
    crate::ops::types::GET_DIMENSION_VALUES_INPUT_SCHEMA,
    crate::ops::types::GET_RESERVATION_COVERAGE_INPUT_SCHEMA,
    crate::ops::types::GET_RESERVATION_PURCHASE_RECOMMENDATION_INPUT_SCHEMA,
    crate::ops::types::GET_RESERVATION_UTILIZATION_INPUT_SCHEMA,
    crate::ops::types::GET_RIGHTSIZING_RECOMMENDATION_INPUT_SCHEMA,
    crate::ops::types::GET_SAVINGS_PLAN_PURCHASE_RECOMMENDATION_DETAILS_INPUT_SCHEMA,
    crate::ops::types::GET_SAVINGS_PLANS_COVERAGE_INPUT_SCHEMA,
    crate::ops::types::GET_SAVINGS_PLANS_PURCHASE_RECOMMENDATION_INPUT_SCHEMA,
    crate::ops::types::GET_SAVINGS_PLANS_UTILIZATION_INPUT_SCHEMA,
    crate::ops::types::GET_SAVINGS_PLANS_UTILIZATION_DETAILS_INPUT_SCHEMA,
    crate::ops::types::GET_TAGS_INPUT_SCHEMA,
    crate::ops::types::GET_USAGE_FORECAST_INPUT_SCHEMA,
    crate::ops::types::LIST_COMMITMENT_PURCHASE_ANALYSES_INPUT_SCHEMA,
    crate::ops::types::LIST_COST_ALLOCATION_TAG_BACKFILL_HISTORY_INPUT_SCHEMA,
    crate::ops::types::LIST_COST_ALLOCATION_TAGS_INPUT_SCHEMA,
    crate::ops::types::LIST_COST_CATEGORY_DEFINITIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_COST_CATEGORY_RESOURCE_ASSOCIATIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_SAVINGS_PLANS_PURCHASE_RECOMMENDATION_GENERATION_INPUT_SCHEMA,
    crate::ops::types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::PROVIDE_ANOMALY_FEEDBACK_INPUT_SCHEMA,
    crate::ops::types::START_COMMITMENT_PURCHASE_ANALYSIS_INPUT_SCHEMA,
    crate::ops::types::START_COST_ALLOCATION_TAG_BACKFILL_INPUT_SCHEMA,
    crate::ops::types::START_SAVINGS_PLANS_PURCHASE_RECOMMENDATION_GENERATION_INPUT_SCHEMA,
    crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_ANOMALY_MONITOR_INPUT_SCHEMA,
    crate::ops::types::UPDATE_ANOMALY_SUBSCRIPTION_INPUT_SCHEMA,
    crate::ops::types::UPDATE_COST_ALLOCATION_TAGS_STATUS_INPUT_SCHEMA,
    crate::ops::types::UPDATE_COST_CATEGORY_DEFINITION_INPUT_SCHEMA,
];

/// How this model names the INPUT shape of an operation: the operation's own name with this
/// suffix, which is what [`input_schema`] resolves a routing key through.
const INPUT_SHAPE_SUFFIX: &str = "Request";

/// The input schema of the operation `operation` names, or `None` when this service serves
/// no operation by that name.
fn input_schema(operation: &str) -> Option<&'static Schema> {
    let shape = format!("{operation}{INPUT_SHAPE_SUFFIX}");
    INPUT_SCHEMAS
        .iter()
        .copied()
        .find(|input| input.shape_id().shape_name() == shape)
}

/// The `Message` member of the serialization refusal's shape.
///
/// The awsJson codec takes the wire key from the member NAME, so this protocol-level
/// refusal carries its sentence under the capitalized key AWS states it under.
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
.with_xml_name(MESSAGE_MEMBER)
.with_json_name(MESSAGE_MEMBER);

/// Schema for the serialization refusal's shape.
///
/// In the `smithy.framework` namespace for the same reason as the scaffold's synthetic
/// shapes ([`crate::scaffolded`]): this shape is in no service's model, so it must not
/// collide with a modelled one. The wire `__type` is the code handed to the protocol's own
/// error serializer, not this id.
static SERIALIZATION_SCHEMA: Schema = Schema::new_struct(
    ShapeId::from_static(
        "smithy.framework#SerializationException",
        "smithy.framework",
        SERIALIZATION_EXCEPTION,
    ),
    ShapeType::Structure,
    &[&SERIALIZATION_MESSAGE],
);

/// The body of a serialization refusal: the one sentence it states.
#[derive(Debug, Clone)]
struct Unreadable {
    /// The sentence — `service_common::json_wire_values::coercion_message`.
    message: String,
}

impl SerializableStruct for Unreadable {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(&SERIALIZATION_MESSAGE, self.message.as_str())?;
        Ok(())
    }
}

/// The operation this service serves for a request carrying a value it cannot read into the
/// modelled member that value is bound to.
///
/// An [`ErasedOperation`] rather than a response built in `Service::override_operation`,
/// because that seam hands the router a BORROWED operation. It holds no state: the refusal
/// is re-derived from the same request the router passes back into [`ErasedOperation::run`],
/// so one value serves every such request.
pub(super) struct UnreadableValues;

/// The one value of [`UnreadableValues`] this service hands back.
pub(super) static UNREADABLE_VALUES: UnreadableValues = UnreadableValues;

impl ErasedOperation for UnreadableValues {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        let definition = svc.definition();
        // The same decision `Service::override_operation` made, re-derived from the same
        // request: this operation is reached only when it answered `Some`, so the refusal is
        // found again. Were it somehow not, the request is served exactly as the generated
        // routing table would serve it rather than refused in words nothing decided.
        let Some(message) = sentence(definition, req) else {
            return match definition
                .protocol()
                .routing_key(req)
                .ok()
                .and_then(|key| definition.routing_table().get(key))
            {
                Some(op) => op.run(svc, req, ctx),
                None => Box::pin(std::future::ready(definition.routing_error_response(req))),
            };
        };
        let refused = definition
            .protocol()
            .serialize_error(
                &Unreadable {
                    message: message.clone(),
                },
                &SERIALIZATION_SCHEMA,
                SERIALIZATION_EXCEPTION,
                SERIALIZATION_EXCEPTION_STATUS,
            )
            // The protocol writes one string member into its own envelope, so this cannot
            // fail; a codec that somehow could not is answered in the envelope the framework
            // renders a malformed request in, at the same status.
            .unwrap_or_else(|_| {
                definition.framework_error_response(
                    ::aws_smithy_schema_server::ProtocolError::Malformed(message),
                    req,
                )
            });
        Box::pin(std::future::ready(refused))
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", so a request
        // this layer refuses is still authenticated exactly as the operation it addressed
        // is: an unreadable value is no reason to answer an unsigned caller.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a routing key resolves to the input shape the model gives that operation, and a
    /// name no operation of this service carries resolves to nothing.
    ///
    /// The rows span the operations this suite's rule is read through — a paginated read, a
    /// tagging operation, a create and an update — plus names that are no operation of this
    /// service.
    #[test]
    fn every_routing_key_resolves_to_its_modelled_input() {
        for operation in [
            "GetAnomalyMonitors",
            "TagResource",
            "CreateAnomalyMonitor",
            "UpdateAnomalySubscription",
        ] {
            let resolved = input_schema(operation).map(|input| input.shape_id().shape_name());
            assert_eq!(
                resolved,
                Some(format!("{operation}{INPUT_SHAPE_SUFFIX}")).as_deref(),
                "case {operation:?}: expected the modelled input shape, got {resolved:?}"
            );
        }
        for unknown in ["GetAnomalyMonitorsRequest", "NoSuchOperation", ""] {
            assert!(
                input_schema(unknown).is_none(),
                "case {unknown:?}: expected no input shape, got one"
            );
        }
    }

    /// Every input this layer reads a request against is reachable by the operation name its
    /// routing key carries: a model whose input shape is named otherwise would silently take
    /// this layer out of the path for that operation.
    #[test]
    fn every_input_is_reachable_by_its_operation_name() {
        for input in INPUT_SCHEMAS {
            let shape = input.shape_id().shape_name();
            let operation = shape
                .strip_suffix(INPUT_SHAPE_SUFFIX)
                .unwrap_or_else(|| panic!("case {shape}: expected an input shape name"));
            assert_eq!(
                input_schema(operation).map(|resolved| resolved.shape_id().shape_name()),
                Some(shape),
                "case {shape}: expected to resolve from {operation:?}"
            );
        }
    }

    /// RULE: the member a refusal is about is one of the body's own members the modelled
    /// input cannot read, the sentence names the CLASS of value sent and the modelled type
    /// it could not become, and a value the member CAN hold — `null` included, which is
    /// absence — is left to the layers behind this one.
    ///
    /// The rows span the classes a top-level member of this service's inputs can be sent as
    /// against the modelled types those members carry: a string where an integer is
    /// declared, a number and a flag where a string is declared, a scalar where a list is
    /// declared, and a scalar where a structure is declared.
    #[test]
    fn a_value_is_refused_only_where_its_class_cannot_be_read() {
        // One row: the case, the input shape, the body, and the sentence refusing it.
        type UnreadableRow<'a> = (&'a str, &'a Schema, &'a str, Option<&'a str>);
        let rows: &[UnreadableRow] = &[
            (
                "a string where the paginated read declares an integer",
                crate::ops::types::GET_ANOMALY_MONITORS_INPUT_SCHEMA,
                r#"{"MaxResults":"STRING_VALUE"}"#,
                Some("STRING_VALUE can not be converted to an Integer"),
            ),
            (
                "a whole number the integer member holds",
                crate::ops::types::GET_ANOMALY_MONITORS_INPUT_SCHEMA,
                r#"{"MaxResults":7}"#,
                None,
            ),
            (
                "a number where a string member is declared",
                crate::ops::types::DELETE_ANOMALY_MONITOR_INPUT_SCHEMA,
                r#"{"MonitorArn":7}"#,
                Some("NUMBER_VALUE can not be converted to a String"),
            ),
            (
                "a flag where a string member is declared",
                crate::ops::types::DELETE_ANOMALY_SUBSCRIPTION_INPUT_SCHEMA,
                r#"{"SubscriptionArn":true}"#,
                Some("BOOLEAN_VALUE can not be converted to a String"),
            ),
            (
                "a scalar where a list member is declared",
                crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
                r#"{"ResourceArn":"arn:aws:ce::000000000000:anomalymonitor/one","ResourceTags":"env"}"#,
                Some("STRING_VALUE can not be converted to a List"),
            ),
            (
                "a scalar where a structure member is declared",
                crate::ops::types::CREATE_ANOMALY_MONITOR_INPUT_SCHEMA,
                r#"{"AnomalyMonitor":"a monitor"}"#,
                Some("STRING_VALUE can not be converted to a Structure"),
            ),
            (
                "a null, which is absence rather than a type error",
                crate::ops::types::GET_ANOMALY_MONITORS_INPUT_SCHEMA,
                r#"{"MaxResults":null}"#,
                None,
            ),
            (
                "a key the input declares no member for",
                crate::ops::types::GET_ANOMALY_MONITORS_INPUT_SCHEMA,
                r#"{"NotAMember":[]}"#,
                None,
            ),
            (
                "a body that is not a JSON object",
                crate::ops::types::GET_ANOMALY_MONITORS_INPUT_SCHEMA,
                "[]",
                None,
            ),
            (
                "an absent body",
                crate::ops::types::GET_ANOMALY_MONITORS_INPUT_SCHEMA,
                "",
                None,
            ),
        ];
        for (case, input, body, expected) in rows {
            let refused = unreadable_member(input, body.as_bytes());
            assert_eq!(
                refused.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {refused:?}"
            );
        }
    }
}
