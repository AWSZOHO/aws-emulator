// SPDX-License-Identifier: CC0-1.0

//! This service's request-DESERIALIZATION layer: how a body value the modelled member it is
//! bound to cannot be READ from is refused.
//!
//! Two refusals happen before a handler runs, and they are not the same error class:
//!
//! * a value whose JSON class the modelled type of its member admits no reading of — a string
//!   where the model declares an integer, a number where it declares a string, a list where it
//!   declares a structure — never becomes a value at all. That is the PROTOCOL's
//!   deserialization failure, answered under [`SERIALIZATION_EXCEPTION`] at
//!   [`SERIALIZATION_EXCEPTION_STATUS`], stating the two facts the caller has to reconcile:
//!   the CLASS of value it sent and the modelled type that value could not become
//!   (`::service_common::json_wire_values::coercion_message`). Its sentence is carried in the
//!   capitalised `Message` member this layer's own error shape declares, not in the lowercase
//!   `message` every modelled error of this service carries;
//! * a value that WAS read and then broke a rule the model declares (an absent `@required`
//!   member, a `@length`, `@range`, `@pattern` or enum violation) is a CONSTRAINT refusal,
//!   which this service answers as its modelled `ValidationException`
//!   ([`super::EmulatedService::override_refusal`]).
//!
//! The framework renders BOTH as `ValidationException`, with the codec's own parser
//! diagnostic as the message (`vendor/smithy-server-runtime/src/pre_dispatch.rs`, whose every
//! `ProtocolError::Serde` arm takes that code), so a client branching on the error class to
//! decide whether to fix its serializer or fix a value takes the wrong branch. The vendored
//! tree is read-only from a service crate, so the separation is made here, at the one seam a
//! service has before dispatch ([`super::EmulatedService::override_operation`]), exactly as
//! `services/service-com-amazonaws-opensearch-amazonopensearchservice` and
//! `services/service-com-amazonaws-keyspacesstreams-keyspacesstreams` do for their own request
//! layers.
//!
//! Nothing about the model is written down here beyond the one table of modelled input shapes
//! ([`INPUT_SCHEMAS`]), and that table names no member and no type: which members a body may
//! carry, under which wire name each arrives and what each is modelled as is read off those
//! schemas, and WHETHER a value can be read into the member it is bound to is this tree's one
//! statement of that question (`::service_common::json_wire_values::reads_as`), so this layer
//! cannot disagree with the request layers of the other services that answer it. Only the
//! WORDS and the error class are this service's.
//!
//! Two SCOPE boundaries, both deliberate:
//!
//! * only the body's own TOP level is read, as the codec reads it: a member `Schema` in this
//!   framework carries its target's KIND but not its target's schema, so a value nested inside
//!   a structure, a list or a map is left exactly as the codec reads it today;
//! * a member bound to the URI, the query string or a header carries no value in the body, so
//!   nothing is decided about it here ([`bound_to_the_request`]).

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType};
use ::serde_json::Value;
use ::service_common::json_wire_values::{coercion_message, json_value_class, member_by_wire_name, reads_as};
use ::service_common::response_media_type::ResponseMediaTypeOperation;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, OperationContext, Service,
};

/// The error code a request carrying a value that cannot be deserialized is refused with.
///
/// It is the PROTOCOL's error rather than one of this service's modelled shapes: the value
/// never became a value, so no operation ran to answer with an error of its own. A value that
/// WAS read and then broke a rule the model declares keeps the modelled
/// `ValidationException`, and a client branches on the difference.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// The status such a refusal is answered at: the caller sent something that cannot be read, so
/// it is a client fault — the same 400 the framework answers a body it cannot process at all
/// with.
const SERIALIZATION_EXCEPTION_STATUS: u16 = 400;

/// How this service announces the media type of what this layer answers: the same pair and the
/// same request-side question every other response of this front end is announced under (see
/// the [`super`] module header), so a refusal from this layer is labelled exactly as the
/// refusal a routed request earns.
const ANNOUNCED: ResponseMediaTypeOperation =
    ResponseMediaTypeOperation::announcing_to_a_request_declaring_another(
        super::RESPONSE_MEDIA_TYPE,
    );

/// How the model names the INPUT shape of an operation: the operation's own name with this
/// suffix, which is what [`input_schema`] resolves a routing key through
/// (`smithy_query(query="digest")` — every one of this model's 107 operations takes an input
/// shape named this way).
const INPUT_SHAPE_SUFFIX: &str = "Request";

/// Whether this layer refuses `req`: its body carries a value the modelled member it is bound
/// to cannot be read from.
pub(super) fn refuses(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> bool {
    sentence(definition, req).is_some()
}

/// The sentence refusing `req`, when a value its body carries cannot be read into the modelled
/// type of the member it is bound to.
///
/// `None` is "nothing for THIS layer to refuse", which covers several outcomes deliberately:
/// the body reads cleanly; the body is not a JSON object, so no member of it can be named (the
/// framework's own rendering of a body it cannot parse stands); or the request names no
/// operation this service serves, which is the router's routing failure to answer.
fn sentence(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> Option<String> {
    let key = definition.protocol().routing_key(req).ok()?;
    unreadable_member(input_schema(key)?, req.body().bytes().unwrap_or_default())
}

/// The first member of `body` whose JSON class the modelled type of the member of `input` it is
/// bound to admits no reading of, as the sentence refusing it.
///
/// Reads the shape, not the request: a member's wire name and its modelled target type both
/// come off `input`. A key naming no member is ignored, exactly as the codec ignores it, and a
/// member read from the URI, the query string or a header carries no value in the body.
///
/// An operation whose input binds a member to the raw body (`@httpPayload`) is left alone: the
/// body is then that member's own value rather than a document of members, so nothing here
/// could name which member a value belongs to.
fn unreadable_member(input: &Schema, body: &[u8]) -> Option<String> {
    if input
        .members()
        .iter()
        .any(|member| member.http_payload().is_some())
    {
        return None;
    }
    let Ok(Value::Object(members)) = ::serde_json::from_slice::<Value>(body) else {
        return None;
    };
    members
        .iter()
        .filter_map(|(key, held)| Some((member_by_wire_name(input, key)?, held)))
        .filter(|(member, _)| !bound_to_the_request(member))
        .find_map(|(member, held)| {
            (!reads_as(member.shape_type(), held))
                .then(|| coercion_message(json_value_class(held), member.shape_type()))
        })
}

/// Whether a member is read from the request rather than from the body, so the body carries no
/// value for it.
fn bound_to_the_request(member: &Schema) -> bool {
    member.http_label().is_some()
        || member.http_query().is_some()
        || member.http_query_params().is_some()
        || member.http_header().is_some()
        || member.http_prefix_headers().is_some()
}

/// The input schema of the operation `operation` names, or `None` when this service serves no
/// operation by that name.
///
/// The resolution reads the shape name off the schema itself, so nothing here restates what the
/// model says about which shape an operation takes.
fn input_schema(operation: &str) -> Option<&'static Schema> {
    let shape = format!("{operation}{INPUT_SHAPE_SUFFIX}");
    INPUT_SCHEMAS
        .iter()
        .copied()
        .find(|input| input.shape_id().shape_name() == shape)
}

/// The modelled INPUT shape of every operation this service serves — the one place this module
/// enumerates the service's surface, so an operation whose input gains a member is covered
/// without a change here.
///
/// Every entry is a generated schema constant, so no member name, wire name or type is written
/// down: a name this list gets wrong does not compile. Regenerate with `ls src/ops/*.rs`, which
/// names exactly these operations.
const INPUT_SCHEMAS: &[&Schema] = &[
    crate::ops::types::BATCH_CREATE_CUSTOM_VOCABULARY_ITEM_INPUT_SCHEMA,
    crate::ops::types::BATCH_DELETE_CUSTOM_VOCABULARY_ITEM_INPUT_SCHEMA,
    crate::ops::types::BATCH_UPDATE_CUSTOM_VOCABULARY_ITEM_INPUT_SCHEMA,
    crate::ops::types::BUILD_BOT_LOCALE_INPUT_SCHEMA,
    crate::ops::types::CREATE_BOT_INPUT_SCHEMA,
    crate::ops::types::CREATE_BOT_ALIAS_INPUT_SCHEMA,
    crate::ops::types::CREATE_BOT_LOCALE_INPUT_SCHEMA,
    crate::ops::types::CREATE_BOT_REPLICA_INPUT_SCHEMA,
    crate::ops::types::CREATE_BOT_VERSION_INPUT_SCHEMA,
    crate::ops::types::CREATE_EXPORT_INPUT_SCHEMA,
    crate::ops::types::CREATE_INTENT_INPUT_SCHEMA,
    crate::ops::types::CREATE_RESOURCE_POLICY_INPUT_SCHEMA,
    crate::ops::types::CREATE_RESOURCE_POLICY_STATEMENT_INPUT_SCHEMA,
    crate::ops::types::CREATE_SLOT_INPUT_SCHEMA,
    crate::ops::types::CREATE_SLOT_TYPE_INPUT_SCHEMA,
    crate::ops::types::CREATE_TEST_SET_DISCREPANCY_REPORT_INPUT_SCHEMA,
    crate::ops::types::CREATE_UPLOAD_URL_INPUT_SCHEMA,
    crate::ops::types::DELETE_BOT_INPUT_SCHEMA,
    crate::ops::types::DELETE_BOT_ALIAS_INPUT_SCHEMA,
    crate::ops::types::DELETE_BOT_ANALYZER_RECOMMENDATION_INPUT_SCHEMA,
    crate::ops::types::DELETE_BOT_LOCALE_INPUT_SCHEMA,
    crate::ops::types::DELETE_BOT_REPLICA_INPUT_SCHEMA,
    crate::ops::types::DELETE_BOT_VERSION_INPUT_SCHEMA,
    crate::ops::types::DELETE_CUSTOM_VOCABULARY_INPUT_SCHEMA,
    crate::ops::types::DELETE_EXPORT_INPUT_SCHEMA,
    crate::ops::types::DELETE_IMPORT_INPUT_SCHEMA,
    crate::ops::types::DELETE_INTENT_INPUT_SCHEMA,
    crate::ops::types::DELETE_RESOURCE_POLICY_INPUT_SCHEMA,
    crate::ops::types::DELETE_RESOURCE_POLICY_STATEMENT_INPUT_SCHEMA,
    crate::ops::types::DELETE_SLOT_INPUT_SCHEMA,
    crate::ops::types::DELETE_SLOT_TYPE_INPUT_SCHEMA,
    crate::ops::types::DELETE_TEST_SET_INPUT_SCHEMA,
    crate::ops::types::DELETE_UTTERANCES_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_BOT_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_BOT_ALIAS_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_BOT_ANALYZER_RECOMMENDATION_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_BOT_LOCALE_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_BOT_RECOMMENDATION_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_BOT_REPLICA_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_BOT_RESOURCE_GENERATION_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_BOT_VERSION_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_CUSTOM_VOCABULARY_METADATA_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_EXPORT_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_IMPORT_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_INTENT_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_RESOURCE_POLICY_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_SLOT_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_SLOT_TYPE_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_TEST_EXECUTION_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_TEST_SET_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_TEST_SET_DISCREPANCY_REPORT_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_TEST_SET_GENERATION_INPUT_SCHEMA,
    crate::ops::types::GENERATE_BOT_ELEMENT_INPUT_SCHEMA,
    crate::ops::types::GET_TEST_EXECUTION_ARTIFACTS_URL_INPUT_SCHEMA,
    crate::ops::types::LIST_AGGREGATED_UTTERANCES_INPUT_SCHEMA,
    crate::ops::types::LIST_BOT_ALIAS_REPLICAS_INPUT_SCHEMA,
    crate::ops::types::LIST_BOT_ALIASES_INPUT_SCHEMA,
    crate::ops::types::LIST_BOT_ANALYZER_HISTORY_INPUT_SCHEMA,
    crate::ops::types::LIST_BOT_LOCALES_INPUT_SCHEMA,
    crate::ops::types::LIST_BOT_RECOMMENDATIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_BOT_REPLICAS_INPUT_SCHEMA,
    crate::ops::types::LIST_BOT_RESOURCE_GENERATIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_BOT_VERSION_REPLICAS_INPUT_SCHEMA,
    crate::ops::types::LIST_BOT_VERSIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_BOTS_INPUT_SCHEMA,
    crate::ops::types::LIST_BUILT_IN_INTENTS_INPUT_SCHEMA,
    crate::ops::types::LIST_BUILT_IN_SLOT_TYPES_INPUT_SCHEMA,
    crate::ops::types::LIST_CUSTOM_VOCABULARY_ITEMS_INPUT_SCHEMA,
    crate::ops::types::LIST_EXPORTS_INPUT_SCHEMA,
    crate::ops::types::LIST_IMPORTS_INPUT_SCHEMA,
    crate::ops::types::LIST_INTENT_METRICS_INPUT_SCHEMA,
    crate::ops::types::LIST_INTENT_PATHS_INPUT_SCHEMA,
    crate::ops::types::LIST_INTENT_STAGE_METRICS_INPUT_SCHEMA,
    crate::ops::types::LIST_INTENTS_INPUT_SCHEMA,
    crate::ops::types::LIST_RECOMMENDED_INTENTS_INPUT_SCHEMA,
    crate::ops::types::LIST_SESSION_ANALYTICS_DATA_INPUT_SCHEMA,
    crate::ops::types::LIST_SESSION_METRICS_INPUT_SCHEMA,
    crate::ops::types::LIST_SLOT_TYPES_INPUT_SCHEMA,
    crate::ops::types::LIST_SLOTS_INPUT_SCHEMA,
    crate::ops::types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::LIST_TEST_EXECUTION_RESULT_ITEMS_INPUT_SCHEMA,
    crate::ops::types::LIST_TEST_EXECUTIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_TEST_SET_RECORDS_INPUT_SCHEMA,
    crate::ops::types::LIST_TEST_SETS_INPUT_SCHEMA,
    crate::ops::types::LIST_UTTERANCE_ANALYTICS_DATA_INPUT_SCHEMA,
    crate::ops::types::LIST_UTTERANCE_METRICS_INPUT_SCHEMA,
    crate::ops::types::SEARCH_ASSOCIATED_TRANSCRIPTS_INPUT_SCHEMA,
    crate::ops::types::START_BOT_ANALYZER_INPUT_SCHEMA,
    crate::ops::types::START_BOT_RECOMMENDATION_INPUT_SCHEMA,
    crate::ops::types::START_BOT_RESOURCE_GENERATION_INPUT_SCHEMA,
    crate::ops::types::START_IMPORT_INPUT_SCHEMA,
    crate::ops::types::START_TEST_EXECUTION_INPUT_SCHEMA,
    crate::ops::types::START_TEST_SET_GENERATION_INPUT_SCHEMA,
    crate::ops::types::STOP_BOT_ANALYZER_INPUT_SCHEMA,
    crate::ops::types::STOP_BOT_RECOMMENDATION_INPUT_SCHEMA,
    crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_BOT_INPUT_SCHEMA,
    crate::ops::types::UPDATE_BOT_ALIAS_INPUT_SCHEMA,
    crate::ops::types::UPDATE_BOT_LOCALE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_BOT_RECOMMENDATION_INPUT_SCHEMA,
    crate::ops::types::UPDATE_EXPORT_INPUT_SCHEMA,
    crate::ops::types::UPDATE_INTENT_INPUT_SCHEMA,
    crate::ops::types::UPDATE_RESOURCE_POLICY_INPUT_SCHEMA,
    crate::ops::types::UPDATE_SLOT_INPUT_SCHEMA,
    crate::ops::types::UPDATE_SLOT_TYPE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_TEST_SET_INPUT_SCHEMA,
];

/// The `Message` member of this layer's own error shape.
///
/// Spelled `Message`: a protocol-level refusal carries its sentence under that capitalised key,
/// unlike the error shapes this service's model declares, whose member is the lowercase
/// `message`. A client reading a deserialization refusal finds nothing under any other name.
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
.with_xml_name("Message")
.with_json_name("Message");

/// The schema of this layer's own error shape.
///
/// In the `smithy.framework` namespace for the same reason as the scaffold's synthetic shapes
/// ([`crate::scaffolded`]): the shape is in no service's model, so it must not collide with a
/// modelled one. The wire error type is the code handed to the protocol's own error serializer,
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

/// The body of a deserialization refusal: the one sentence it states.
#[derive(Debug, Clone)]
struct Unreadable {
    /// The sentence — `::service_common::json_wire_values::coercion_message`.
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
/// because that seam hands the router a BORROWED operation. It holds no state: the refusal is
/// re-derived from the same request the router passes back into [`ErasedOperation::run`], so
/// one value serves every such request.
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
        Box::pin(std::future::ready(ANNOUNCED.announce_for(req, refused)))
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", so a request this
        // layer refuses is still authenticated exactly as the operation it addressed is: an
        // unreadable value is no reason to answer an unauthenticated caller.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a routing key resolves to the input shape the model gives that operation, and a
    /// name no operation of this service carries resolves to nothing.
    ///
    /// The rows span the operation families of this model — a batch write, a create, a read, a
    /// delete, a listing, a start and a tagging call.
    #[test]
    fn every_routing_key_resolves_to_its_modelled_input() {
        for operation in [
            "BatchCreateCustomVocabularyItem",
            "CreateBot",
            "DescribeSlotType",
            "DeleteIntent",
            "ListSlotTypes",
            "ListTestExecutions",
            "ListTestExecutionResultItems",
            "StartTestExecution",
            "TagResource",
            "UpdateBotLocale",
        ] {
            let resolved = input_schema(operation).map(|input| input.shape_id().shape_name());
            assert_eq!(
                resolved,
                Some(format!("{operation}{INPUT_SHAPE_SUFFIX}")).as_deref(),
                "case {operation:?}: expected the modelled input shape, got {resolved:?}"
            );
        }
        for unknown in ["ListTestExecutionsRequest", "NoSuchOperation", ""] {
            assert!(
                input_schema(unknown).is_none(),
                "case {unknown:?}: expected no input shape, got one"
            );
        }
    }

    /// Every input this layer reads a request against is reachable by the operation name its
    /// routing key carries, and the table holds one entry per operation the model declares: a
    /// shape named otherwise, or an operation left out, would silently take this layer out of
    /// the path for that operation.
    #[test]
    fn every_modelled_input_is_reachable_by_its_operation_name() {
        // `smithy_query(query="digest")` reports the operations this service's model binds.
        const MODELLED_OPERATIONS: usize = 107;
        assert_eq!(
            INPUT_SCHEMAS.len(),
            MODELLED_OPERATIONS,
            "expected one input shape per modelled operation, got {}",
            INPUT_SCHEMAS.len()
        );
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

    /// RULE: the member a refusal is about is the FIRST one of the body whose class the
    /// modelled member cannot be read from; a key the input declares no member for, a member
    /// read from the request rather than the body, and a `null` are each left to the layers
    /// that own them.
    ///
    /// The rows span the classes a caller can send against the kinds this model declares, on
    /// an input carrying an integer member beside a string one.
    #[test]
    fn the_refusal_names_the_first_unreadable_value_the_body_carries() {
        let input = crate::ops::types::LIST_TEST_EXECUTIONS_INPUT_SCHEMA;
        // (case, the body, the sentence the refusal states)
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "a string bound to an integer member",
                r#"{"maxResults":"ten"}"#,
                Some("STRING_VALUE can not be converted to an Integer"),
            ),
            (
                "a flag bound to an integer member",
                r#"{"maxResults":true}"#,
                Some("BOOLEAN_VALUE can not be converted to an Integer"),
            ),
            (
                "a list bound to an integer member",
                r#"{"maxResults":[10]}"#,
                Some("ARRAY_VALUE can not be converted to an Integer"),
            ),
            (
                "a fraction bound to an integer member",
                r#"{"maxResults":1.5}"#,
                Some("NUMBER_VALUE can not be converted to an Integer"),
            ),
            (
                "a number bound to a string member",
                r#"{"nextToken":7}"#,
                Some("NUMBER_VALUE can not be converted to a String"),
            ),
            (
                "a string bound to a structure member",
                r#"{"sortBy":"CreationDateTime"}"#,
                Some("STRING_VALUE can not be converted to a Structure"),
            ),
            (
                "values of the modelled classes",
                r#"{"maxResults":10,"nextToken":"opaque"}"#,
                None,
            ),
            (
                "a whole number written as a float",
                r#"{"maxResults":10.0}"#,
                None,
            ),
            (
                "a null, which absence is the constraint layer's to answer for",
                r#"{"maxResults":null}"#,
                None,
            ),
            (
                "a key the input declares no member for",
                r#"{"notAModelledMember":[]}"#,
                None,
            ),
            ("a body that is not a JSON object", "[10]", None),
            ("an absent body", "", None),
        ];

        for (case, body, expected) in rows {
            let stated = unreadable_member(input, body.as_bytes());
            assert_eq!(
                stated.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a member bound to the URI carries no value in the body, so nothing is decided
    /// about it here — the value a label member is read from is the path, whatever a body
    /// happens to carry under that name.
    #[test]
    fn a_member_bound_to_the_request_is_not_read_from_the_body() {
        let input = crate::ops::types::LIST_TEST_EXECUTION_RESULT_ITEMS_INPUT_SCHEMA;
        assert_eq!(
            unreadable_member(input, br#"{"testExecutionId":7}"#),
            None,
            "the `testExecutionId` member is bound to the URI, so the body states nothing \
             about it"
        );
        assert_eq!(
            unreadable_member(input, br#"{"resultFilterBy":"OverallTestResults"}"#).as_deref(),
            Some("STRING_VALUE can not be converted to a Structure"),
            "a body member of the same input is still read"
        );
    }
}
