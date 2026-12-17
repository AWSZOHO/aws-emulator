// SPDX-License-Identifier: CC0-1.0

//! This service's request-DESERIALIZATION layer: how a body value the modelled member it is
//! bound to cannot be READ from is refused.
//!
//! Two refusals happen before any handler runs, and they are not the same error class:
//!
//! * a value whose JSON class the modelled type of its member admits no reading of — a string
//!   where the model declares a list, a string where it declares an integer — never becomes a
//!   value at all. That is the PROTOCOL's deserialization failure, answered under
//!   [`SERIALIZATION_EXCEPTION`] at [`SERIALIZATION_EXCEPTION_STATUS`], and its sentence
//!   travels in the capitalised `Message` member this layer's own error shape declares rather
//!   than in the lowercase `message` every modelled error of this service carries;
//! * a value that WAS read and then broke a rule the model declares (an absent `@required`
//!   member, a `@length`, `@range`, `@pattern` or enum violation) is a CONSTRAINT refusal,
//!   which this service answers as its modelled `ValidationException`
//!   ([`super::EmulatedService::override_refusal`]).
//!
//! The framework renders BOTH as `ValidationException`, carrying the codec's own parser
//! diagnostic as the message (`vendor/smithy-server-runtime/src/pre_dispatch.rs`, whose every
//! `ProtocolError::Serde` arm takes that code), so a client branching on the error class — or
//! on the message — to decide whether to fix its serializer or fix a value takes the wrong
//! branch. The vendored tree is read-only from a service crate, so the separation is made
//! here, at the one seam a service has before dispatch
//! ([`super::EmulatedService::override_operation`]), exactly as
//! `services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2` and
//! `services/service-com-amazonaws-opensearch-amazonopensearchservice` do for their own
//! request layers.
//!
//! WHICH of the two sentences this service states is decided by the member's modelled KIND,
//! because its codec refuses the two in different halves ([`unreadable_sentence`]): the
//! framing of an aggregate — a list, a map or an object — is reported as the JSON form that
//! member is read from, and the coercion of a scalar as the class of value the caller sent
//! and the modelled type it could not become. Both sentences are the tree's
//! (`service_common::json_wire_values`), so this service cannot word either of them
//! differently from the other services that state them.
//!
//! Nothing about the model is written down here beyond the one table of modelled input shapes
//! ([`INPUT_SCHEMAS`]), and that table names no member and no type: which members a body may
//! carry, under which wire name each arrives and what each is modelled as is read off those
//! schemas, and WHETHER a value can be read into the member it is bound to is this tree's one
//! statement of that question (`service_common::json_wire_values::reads_as`).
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
use ::service_common::json_wire_values::{
    coercion_message, expected_form_message, json_form_read_from, json_value_class,
    member_by_wire_name, reads_as,
};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, OperationContext, Service,
};

/// The error code a request carrying a value that cannot be deserialized is refused with.
///
/// It is the PROTOCOL's error rather than one of this service's modelled shapes: the value
/// never became a value, so no operation ran to answer with an error of its own. A value that
/// WAS read and then broke a rule the model declares keeps the modelled `ValidationException`
/// ([`super::VALIDATION_EXCEPTION_CODE`]), and a client branches on the difference.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// The status such a refusal is answered at: the caller sent something that cannot be read,
/// so it is a client fault — the same 400 the framework answers a body it cannot process at
/// all with.
const SERIALIZATION_EXCEPTION_STATUS: u16 = 400;

/// How the model names the INPUT shape of an operation: the operation's own name with this
/// suffix, which is what [`input_schema`] resolves a routing key through
/// (`smithy_query(query="digest")` — every one of this model's 81 operations takes an input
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

/// The first member of `body` whose JSON class the modelled type of the member of `input` it
/// is bound to admits no reading of, as the sentence refusing it.
///
/// Reads the shape, not the request: a member's wire name and its modelled target type both
/// come off `input`. A key naming no member is ignored, exactly as the codec ignores it, and a
/// member read from the URI, the query string or a header carries no value in the body.
///
/// An operation whose input binds a member to the raw body (`@httpPayload`) is left alone: the
/// body is then that member's own value rather than a document of members, so nothing here
/// could name which member a value belongs to. This model binds none, so that arm is a
/// standing guard rather than a path any request of today takes.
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
        .find_map(|(member, held)| unreadable_sentence(member.shape_type(), held))
}

/// The sentence refusing a value of `held`'s class bound to a member the model types as
/// `target`, or `None` when that class reads into that type.
///
/// The two sentences this service's codec states, picked by the member's modelled KIND: an
/// AGGREGATE member is framed rather than coerced, so its refusal names the JSON form that
/// member is read from and says the member may be null instead; a SCALAR member is coerced, so
/// its refusal names the class of value the caller sent and the modelled type that value could
/// not become. Neither sentence is spelled here — both are the tree's
/// (`service_common::json_wire_values`) — and neither reports the value itself back, so no
/// refusal is sized by the request that earned it.
fn unreadable_sentence(target: ShapeType, held: &Value) -> Option<String> {
    if reads_as(target, held) {
        return None;
    }
    Some(match aggregate_form(target) {
        Some(form) => expected_form_message(form),
        None => coercion_message(json_value_class(held), target),
    })
}

/// The JSON form an AGGREGATE member is read from — a list, a map, or the object a structure
/// and a union both travel as — and `None` for every scalar member, whose refusal states the
/// coercion instead.
fn aggregate_form(target: ShapeType) -> Option<&'static str> {
    matches!(
        target,
        ShapeType::List | ShapeType::Map | ShapeType::Structure | ShapeType::Union
    )
    .then(|| json_form_read_from(target))
    .flatten()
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
/// The resolution reads the shape name off the schema itself, so nothing here restates what
/// the model says about which shape an operation takes.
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
    crate::ops::types::ACCEPT_INVITATION_INPUT_SCHEMA,
    crate::ops::types::BATCH_GET_CUSTOM_DATA_IDENTIFIERS_INPUT_SCHEMA,
    crate::ops::types::BATCH_UPDATE_AUTOMATED_DISCOVERY_ACCOUNTS_INPUT_SCHEMA,
    crate::ops::types::CREATE_ALLOW_LIST_INPUT_SCHEMA,
    crate::ops::types::CREATE_CLASSIFICATION_JOB_INPUT_SCHEMA,
    crate::ops::types::CREATE_CUSTOM_DATA_IDENTIFIER_INPUT_SCHEMA,
    crate::ops::types::CREATE_FINDINGS_FILTER_INPUT_SCHEMA,
    crate::ops::types::CREATE_INVITATIONS_INPUT_SCHEMA,
    crate::ops::types::CREATE_MEMBER_INPUT_SCHEMA,
    crate::ops::types::CREATE_SAMPLE_FINDINGS_INPUT_SCHEMA,
    crate::ops::types::DECLINE_INVITATIONS_INPUT_SCHEMA,
    crate::ops::types::DELETE_ALLOW_LIST_INPUT_SCHEMA,
    crate::ops::types::DELETE_CUSTOM_DATA_IDENTIFIER_INPUT_SCHEMA,
    crate::ops::types::DELETE_FINDINGS_FILTER_INPUT_SCHEMA,
    crate::ops::types::DELETE_INVITATIONS_INPUT_SCHEMA,
    crate::ops::types::DELETE_MEMBER_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_BUCKETS_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_CLASSIFICATION_JOB_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_ORGANIZATION_CONFIGURATION_INPUT_SCHEMA,
    crate::ops::types::DISABLE_MACIE_INPUT_SCHEMA,
    crate::ops::types::DISABLE_ORGANIZATION_ADMIN_ACCOUNT_INPUT_SCHEMA,
    crate::ops::types::DISASSOCIATE_FROM_ADMINISTRATOR_ACCOUNT_INPUT_SCHEMA,
    crate::ops::types::DISASSOCIATE_FROM_MASTER_ACCOUNT_INPUT_SCHEMA,
    crate::ops::types::DISASSOCIATE_MEMBER_INPUT_SCHEMA,
    crate::ops::types::ENABLE_MACIE_INPUT_SCHEMA,
    crate::ops::types::ENABLE_ORGANIZATION_ADMIN_ACCOUNT_INPUT_SCHEMA,
    crate::ops::types::GET_ADMINISTRATOR_ACCOUNT_INPUT_SCHEMA,
    crate::ops::types::GET_ALLOW_LIST_INPUT_SCHEMA,
    crate::ops::types::GET_AUTOMATED_DISCOVERY_CONFIGURATION_INPUT_SCHEMA,
    crate::ops::types::GET_BUCKET_STATISTICS_INPUT_SCHEMA,
    crate::ops::types::GET_CLASSIFICATION_EXPORT_CONFIGURATION_INPUT_SCHEMA,
    crate::ops::types::GET_CLASSIFICATION_SCOPE_INPUT_SCHEMA,
    crate::ops::types::GET_CUSTOM_DATA_IDENTIFIER_INPUT_SCHEMA,
    crate::ops::types::GET_FINDING_STATISTICS_INPUT_SCHEMA,
    crate::ops::types::GET_FINDINGS_INPUT_SCHEMA,
    crate::ops::types::GET_FINDINGS_FILTER_INPUT_SCHEMA,
    crate::ops::types::GET_FINDINGS_PUBLICATION_CONFIGURATION_INPUT_SCHEMA,
    crate::ops::types::GET_INVITATIONS_COUNT_INPUT_SCHEMA,
    crate::ops::types::GET_MACIE_SESSION_INPUT_SCHEMA,
    crate::ops::types::GET_MASTER_ACCOUNT_INPUT_SCHEMA,
    crate::ops::types::GET_MEMBER_INPUT_SCHEMA,
    crate::ops::types::GET_RESOURCE_PROFILE_INPUT_SCHEMA,
    crate::ops::types::GET_REVEAL_CONFIGURATION_INPUT_SCHEMA,
    crate::ops::types::GET_SENSITIVE_DATA_OCCURRENCES_INPUT_SCHEMA,
    crate::ops::types::GET_SENSITIVE_DATA_OCCURRENCES_AVAILABILITY_INPUT_SCHEMA,
    crate::ops::types::GET_SENSITIVITY_INSPECTION_TEMPLATE_INPUT_SCHEMA,
    crate::ops::types::GET_USAGE_STATISTICS_INPUT_SCHEMA,
    crate::ops::types::GET_USAGE_TOTALS_INPUT_SCHEMA,
    crate::ops::types::LIST_ALLOW_LISTS_INPUT_SCHEMA,
    crate::ops::types::LIST_AUTOMATED_DISCOVERY_ACCOUNTS_INPUT_SCHEMA,
    crate::ops::types::LIST_CLASSIFICATION_JOBS_INPUT_SCHEMA,
    crate::ops::types::LIST_CLASSIFICATION_SCOPES_INPUT_SCHEMA,
    crate::ops::types::LIST_CUSTOM_DATA_IDENTIFIERS_INPUT_SCHEMA,
    crate::ops::types::LIST_FINDINGS_INPUT_SCHEMA,
    crate::ops::types::LIST_FINDINGS_FILTERS_INPUT_SCHEMA,
    crate::ops::types::LIST_INVITATIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_MANAGED_DATA_IDENTIFIERS_INPUT_SCHEMA,
    crate::ops::types::LIST_MEMBERS_INPUT_SCHEMA,
    crate::ops::types::LIST_ORGANIZATION_ADMIN_ACCOUNTS_INPUT_SCHEMA,
    crate::ops::types::LIST_RESOURCE_PROFILE_ARTIFACTS_INPUT_SCHEMA,
    crate::ops::types::LIST_RESOURCE_PROFILE_DETECTIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_SENSITIVITY_INSPECTION_TEMPLATES_INPUT_SCHEMA,
    crate::ops::types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::PUT_CLASSIFICATION_EXPORT_CONFIGURATION_INPUT_SCHEMA,
    crate::ops::types::PUT_FINDINGS_PUBLICATION_CONFIGURATION_INPUT_SCHEMA,
    crate::ops::types::SEARCH_RESOURCES_INPUT_SCHEMA,
    crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::TEST_CUSTOM_DATA_IDENTIFIER_INPUT_SCHEMA,
    crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_ALLOW_LIST_INPUT_SCHEMA,
    crate::ops::types::UPDATE_AUTOMATED_DISCOVERY_CONFIGURATION_INPUT_SCHEMA,
    crate::ops::types::UPDATE_CLASSIFICATION_JOB_INPUT_SCHEMA,
    crate::ops::types::UPDATE_CLASSIFICATION_SCOPE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_FINDINGS_FILTER_INPUT_SCHEMA,
    crate::ops::types::UPDATE_MACIE_SESSION_INPUT_SCHEMA,
    crate::ops::types::UPDATE_MEMBER_SESSION_INPUT_SCHEMA,
    crate::ops::types::UPDATE_ORGANIZATION_CONFIGURATION_INPUT_SCHEMA,
    crate::ops::types::UPDATE_RESOURCE_PROFILE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_RESOURCE_PROFILE_DETECTIONS_INPUT_SCHEMA,
    crate::ops::types::UPDATE_REVEAL_CONFIGURATION_INPUT_SCHEMA,
    crate::ops::types::UPDATE_SENSITIVITY_INSPECTION_TEMPLATE_INPUT_SCHEMA,
];

/// The `Message` member of this layer's own error shape.
///
/// Spelled `Message`: a protocol-level refusal carries its sentence under that capitalised
/// key, unlike the error shapes this service's model declares, whose member is the lowercase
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
/// modelled one. The wire error type is the code handed to the protocol's own error
/// serializer, not this id.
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
    /// The sentence — [`unreadable_sentence`].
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
    /// The rows span the operation families of this model — a batch read, a create, a read, a
    /// delete, a listing, a search, a tagging call and an update.
    #[test]
    fn every_routing_key_resolves_to_its_modelled_input() {
        for operation in [
            "BatchGetCustomDataIdentifiers",
            "CreateAllowList",
            "DeleteMember",
            "GetMacieSession",
            "ListClassificationScopes",
            "SearchResources",
            "TagResource",
            "UpdateResourceProfileDetections",
        ] {
            let resolved = input_schema(operation).map(|input| input.shape_id().shape_name());
            assert_eq!(
                resolved,
                Some(format!("{operation}{INPUT_SHAPE_SUFFIX}")).as_deref(),
                "case {operation:?}: expected the modelled input shape, got {resolved:?}"
            );
        }
        for unknown in ["SearchResourcesRequest", "NoSuchOperation", ""] {
            let resolved = input_schema(unknown).map(|input| input.shape_id().shape_name());
            assert_eq!(
                resolved, None,
                "case {unknown:?}: no operation of this service carries that name, \
                 got {resolved:?}"
            );
        }
    }

    /// RULE: a value of a class the member's modelled type admits no reading of is refused —
    /// an AGGREGATE member by the JSON form it is read from, a SCALAR one by the class sent
    /// and the type it could not become — and a value that reads is left alone.
    ///
    /// The rows differ along what the rule generalises over: the member's modelled kind
    /// (list, structure, map, integer, string), the class of value sent (string, number,
    /// boolean, array, object) and whether the two fit.
    #[test]
    fn an_unreadable_value_is_refused_by_the_kind_of_member_it_was_bound_to() {
        // (case, the modelled type of the member, the value sent, the sentence refusing it)
        let cases: [(&str, ShapeType, Value, Option<&str>); 12] = [
            (
                "a string where a list is modelled",
                ShapeType::List,
                Value::String("some-string".to_string()),
                Some("Expected list or null"),
            ),
            (
                "a number where a list is modelled",
                ShapeType::List,
                ::serde_json::json!(7),
                Some("Expected list or null"),
            ),
            (
                "a list where a list is modelled",
                ShapeType::List,
                ::serde_json::json!(["a"]),
                None,
            ),
            (
                "a string where a structure is modelled",
                ShapeType::Structure,
                Value::String("ACCOUNT_ID".to_string()),
                Some("Expected structure or null"),
            ),
            (
                "a list where a map is modelled",
                ShapeType::Map,
                ::serde_json::json!([]),
                Some("Expected map or null"),
            ),
            (
                "an object where a map is modelled",
                ShapeType::Map,
                ::serde_json::json!({"owner": "records"}),
                None,
            ),
            (
                "a string where an integer is modelled",
                ShapeType::Integer,
                Value::String("STRING_VALUE".to_string()),
                Some("STRING_VALUE can not be converted to an Integer"),
            ),
            (
                "a flag where an integer is modelled",
                ShapeType::Integer,
                ::serde_json::json!(true),
                Some("BOOLEAN_VALUE can not be converted to an Integer"),
            ),
            (
                "a list where an integer is modelled",
                ShapeType::Integer,
                ::serde_json::json!([1]),
                Some("ARRAY_VALUE can not be converted to an Integer"),
            ),
            (
                "a whole number where an integer is modelled",
                ShapeType::Integer,
                ::serde_json::json!(25),
                None,
            ),
            (
                "a number where a string is modelled",
                ShapeType::String,
                ::serde_json::json!(7),
                Some("NUMBER_VALUE can not be converted to a String"),
            ),
            (
                "null, which is absence rather than a class",
                ShapeType::List,
                Value::Null,
                None,
            ),
        ];
        for (case, target, held, expected) in cases {
            let stated = unreadable_sentence(target, &held);
            assert_eq!(
                stated.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: the refusal is about the FIRST member of the body the modelled input cannot read,
    /// a key the input declares no member for is ignored exactly as the codec ignores it, and
    /// a body that names no member at all is left to the codec.
    #[test]
    fn the_refusal_is_about_a_member_the_modelled_input_declares() {
        // (case, the input shape, the body, the sentence refusing it)
        let cases: [(&str, &Schema, &str, Option<&str>); 7] = [
            (
                "a string bound to a list member",
                crate::ops::types::BATCH_GET_CUSTOM_DATA_IDENTIFIERS_INPUT_SCHEMA,
                r#"{"ids":"some-string"}"#,
                Some("Expected list or null"),
            ),
            (
                "a list bound to that same member",
                crate::ops::types::BATCH_GET_CUSTOM_DATA_IDENTIFIERS_INPUT_SCHEMA,
                r#"{"ids":["aaaaaaaa-1111-2222-3333-444444444444"]}"#,
                None,
            ),
            (
                "a string bound to an integer member",
                crate::ops::types::SEARCH_RESOURCES_INPUT_SCHEMA,
                r#"{"maxResults":"STRING_VALUE"}"#,
                Some("STRING_VALUE can not be converted to an Integer"),
            ),
            (
                "a key the input declares no member for",
                crate::ops::types::SEARCH_RESOURCES_INPUT_SCHEMA,
                r#"{"notAMember":"some-string"}"#,
                None,
            ),
            (
                "a body that is not a JSON object",
                crate::ops::types::SEARCH_RESOURCES_INPUT_SCHEMA,
                "[]",
                None,
            ),
            (
                "an absent body",
                crate::ops::types::SEARCH_RESOURCES_INPUT_SCHEMA,
                "",
                None,
            ),
            (
                // `resourceArn` is an `@httpLabel`, so the body carries no value for it.
                "a value named after a member bound to the request line",
                crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
                r#"{"resourceArn":7,"tags":{"owner":"records"}}"#,
                None,
            ),
        ];
        for (case, input, body, expected) in cases {
            let stated = unreadable_member(input, body.as_bytes());
            assert_eq!(
                stated.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
