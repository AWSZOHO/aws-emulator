// SPDX-License-Identifier: CC0-1.0

//! What this crate renders from the model BY HAND, pinned against the model itself.
//!
//! Most of this crate's agreement with its Smithy model is checked by the compiler: an
//! input structure is declared with `#[smithy_macros::smithy(shape = ...)]`, which walks the
//! model's own member list, so a member added to, dropped from or renamed in a request shape
//! stops the build. Two things are NOT checked that way, and a model refresh is exactly when
//! they drift:
//!
//! * the nine structures this crate serializes through the hand-written
//!   `ivschat_schema_and_codec!` declarations in `crate::ops::types::date_time_wire` — every
//!   shape with a `@timestampFormat("date-time")` member, which the vendored codegen cannot
//!   declare. Their member lists are written out by hand, so a refreshed model that adds an
//!   output member leaves the schema speaking the old set, and nothing else notices: a
//!   member a schema does not carry reads on the wire exactly like a member the record does
//!   not hold;
//! * the value catalogs this crate renders for the model's enums
//!   (`CHAT_TOKEN_CAPABILITY_VALUES` and its siblings), which the handlers refuse against
//!   (`CreateChatToken` rejects a capability outside the catalog) and report from
//!   (a logging configuration's `state`). A catalog that lost a value the model gained
//!   refuses a value the real service accepts.
//!
//! So the rules under test, each over the whole SET it holds for rather than any one row:
//!
//! 1. a hand-written schema carries exactly the member set the model declares for its shape,
//!    once each, with each member at its own index and under the service's own namespace;
//! 2. a rendered enum catalog carries exactly the value set the model declares for its enum,
//!    once each;
//! 3. every answer a successful call gives carries exactly the members the model declares for
//!    that operation's output shape, when the request supplies every optional member the
//!    answer can report — so a modelled member no handler fills is caught beside one no
//!    schema declares.
//!
//! The expected sets come from the MODEL, read at test time, never from a second hand-written
//! list: that is what makes the next model refresh fail here instead of silently going
//! unserved.

use std::collections::BTreeSet;
use std::sync::Arc;

use aws_smithy_schema::Schema;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ops::types::{
    CHAT_TOKEN_CAPABILITY_VALUES, CREATE_CHAT_TOKEN_OUTPUT_SCHEMA,
    CREATE_LOGGING_CONFIGURATION_OUTPUT_SCHEMA, CREATE_LOGGING_CONFIGURATION_STATE_VALUES,
    CREATE_ROOM_OUTPUT_SCHEMA, FALLBACK_RESULT_VALUES, GET_LOGGING_CONFIGURATION_OUTPUT_SCHEMA,
    GET_ROOM_OUTPUT_SCHEMA, LOGGING_CONFIGURATION_STATE_VALUES,
    LOGGING_CONFIGURATION_SUMMARY_SCHEMA, RESOURCE_TYPE_VALUES, ROOM_SUMMARY_SCHEMA,
    UPDATE_LOGGING_CONFIGURATION_OUTPUT_SCHEMA, UPDATE_LOGGING_CONFIGURATION_STATE_VALUES,
    UPDATE_ROOM_OUTPUT_SCHEMA, VALIDATION_EXCEPTION_REASON_VALUES,
};

/// This service's Smithy model, as it ships beside this crate. Read at test time rather than
/// embedded: no non-test build needs it.
const MODEL_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-ivschat-amazoninteractivevideoservicechat.json"
);

/// This service's Smithy namespace: where every member of a shape it declares has its id.
const NAMESPACE: &str = "com.amazonaws.ivschat";

/// A Lambda function ARN the modelled `LambdaArn` pattern admits, for the message review
/// handler a room can carry.
const REVIEW_HANDLER_URI: &str = "arn:aws:lambda:us-east-1:000000000000:function:review";

/// The model this crate is generated from, parsed.
fn model() -> Value {
    let text = std::fs::read_to_string(MODEL_PATH)
        .expect("the model that generated this crate ships beside it");
    serde_json::from_str(&text).expect("the model that generated this crate is JSON")
}

/// The member names the model declares for the shape `local` of this service's namespace.
fn modelled_members(model: &Value, local: &str) -> BTreeSet<String> {
    let shape = &model["shapes"][format!("{NAMESPACE}#{local}")];
    assert!(
        !shape.is_null(),
        "case {local}: the model no longer declares this shape, so nothing can be declared \
         from it"
    );
    shape["members"]
        .as_object()
        .unwrap_or_else(|| panic!("case {local}: the model must declare this shape with members"))
        .keys()
        .cloned()
        .collect()
}

/// The values the model declares for the enum `local` of this service's namespace.
///
/// Smithy 2.0 declares an enum as a shape whose members each carry `@enumValue`; a model
/// written in the 1.0 style declares a string shape carrying an `@enum` list. Both are read,
/// so the catalogs stay pinned through a refresh that restates the enums in the other form.
fn modelled_enum_values(model: &Value, local: &str) -> BTreeSet<String> {
    let shape = &model["shapes"][format!("{NAMESPACE}#{local}")];
    assert!(
        !shape.is_null(),
        "case {local}: the model no longer declares this enum, so nothing can be rendered \
         from it"
    );
    if let Some(members) = shape["members"].as_object() {
        return members
            .iter()
            .map(|(name, member)| {
                member["traits"]["smithy.api#enumValue"]
                    .as_str()
                    .unwrap_or(name)
                    .to_string()
            })
            .collect();
    }
    shape["traits"]["smithy.api#enum"]
        .as_array()
        .unwrap_or_else(|| panic!("case {local}: the model must declare this enum's values"))
        .iter()
        .filter_map(|entry| entry["value"].as_str())
        .map(str::to_string)
        .collect()
}

/// The keys of a reported JSON object.
fn reported_members(reported: &Value) -> BTreeSet<String> {
    reported
        .as_object()
        .map(|members| members.keys().cloned().collect())
        .unwrap_or_default()
}

/// One required string member of an answer.
fn text(answer: &Value, member: &str) -> String {
    answer
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("member {member} missing from {answer}"))
        .to_string()
}

/// One emulator, one shared engine: exactly what the router hands every handler.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let mut router = MultiServiceRouter::new();
        // Pin authentication off so the test does not depend on the process setting.
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::new(
            engine::InMemoryEngine::new(),
        )));
        Self { router }
    }

    /// One of the operations the model binds to `POST /<Operation>`, answered as the status
    /// and the parsed body.
    async fn call(&self, operation: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("http://localhost/{operation}"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDTESTIVSCHAT/20260101/us-east-1/ivschat/aws4_request, \
                 SignedHeaders=host;x-amz-date, Signature=deadbeef",
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = response.into_body();
        let parsed = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// The same call, failing the test on any status but `200`.
    async fn ok(&self, operation: &str, body: &Value) -> Value {
        let (status, answer) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "case {operation}: must answer 200, got {status} {answer}"
        );
        answer
    }
}

/// RULE 1: a hand-written schema carries exactly the members the model declares for its
/// shape, once each, with each member at its own index in the schema's member list and under
/// this service's own namespace.
///
/// The rows are the hand-declared shapes themselves. They differ along how many members each
/// carries (three to ten), along what kind of declaration it is — an operation's whole output
/// against a shape nested in one — and along which member kinds the list has to name (a
/// union, a nested structure, a map, a list, integers, timestamps).
#[test]
fn every_hand_written_schema_carries_the_models_member_list() {
    let model = model();
    let rows: [(&str, &'static Schema); 9] = [
        ("CreateRoomResponse", CREATE_ROOM_OUTPUT_SCHEMA),
        ("GetRoomResponse", GET_ROOM_OUTPUT_SCHEMA),
        ("UpdateRoomResponse", UPDATE_ROOM_OUTPUT_SCHEMA),
        ("RoomSummary", ROOM_SUMMARY_SCHEMA),
        ("CreateChatTokenResponse", CREATE_CHAT_TOKEN_OUTPUT_SCHEMA),
        (
            "CreateLoggingConfigurationResponse",
            CREATE_LOGGING_CONFIGURATION_OUTPUT_SCHEMA,
        ),
        (
            "GetLoggingConfigurationResponse",
            GET_LOGGING_CONFIGURATION_OUTPUT_SCHEMA,
        ),
        (
            "UpdateLoggingConfigurationResponse",
            UPDATE_LOGGING_CONFIGURATION_OUTPUT_SCHEMA,
        ),
        (
            "LoggingConfigurationSummary",
            LOGGING_CONFIGURATION_SUMMARY_SCHEMA,
        ),
    ];

    for (case, schema) in rows {
        let declared = modelled_members(&model, case);
        let members = schema.members();
        let carried: BTreeSet<String> = members
            .iter()
            .map(|member| member.member_name().unwrap_or("<unnamed>").to_string())
            .collect();
        assert_eq!(
            carried, declared,
            "case {case}: expected the schema to carry the modelled member set {declared:?}, \
             got {carried:?}"
        );
        assert_eq!(
            members.len(),
            declared.len(),
            "case {case}: expected {} members, got {} — a member is declared twice",
            declared.len(),
            members.len()
        );

        for (position, member) in members.iter().enumerate() {
            let name = member.member_name().unwrap_or("<unnamed>");
            assert_eq!(
                member.member_index(),
                Some(position),
                "case {case}.{name}: expected member_index {position}, got {:?} — the codec \
                 dispatches a read on this index",
                member.member_index()
            );
            let expected_id = format!("{NAMESPACE}#{case}${name}");
            assert_eq!(
                member.shape_id().to_string(),
                expected_id,
                "case {case}.{name}: expected the shape id {expected_id}, got {}",
                member.shape_id()
            );
        }
    }
}

/// RULE 2: a catalog this crate renders for a modelled enum carries exactly that enum's value
/// set, once each.
///
/// The rows are the enums themselves: they differ along how many values each declares (one to
/// seven) and along what the catalog is used for — a request value a handler refuses against,
/// a state a handler reports, and a refusal's own `reason` and `resourceType`.
#[test]
fn every_rendered_enum_catalog_carries_the_models_value_set() {
    let model = model();
    let rows: [(&str, &[&str]); 7] = [
        ("ChatTokenCapability", CHAT_TOKEN_CAPABILITY_VALUES),
        (
            "CreateLoggingConfigurationState",
            CREATE_LOGGING_CONFIGURATION_STATE_VALUES,
        ),
        ("FallbackResult", FALLBACK_RESULT_VALUES),
        ("LoggingConfigurationState", LOGGING_CONFIGURATION_STATE_VALUES),
        ("ResourceType", RESOURCE_TYPE_VALUES),
        (
            "UpdateLoggingConfigurationState",
            UPDATE_LOGGING_CONFIGURATION_STATE_VALUES,
        ),
        (
            "ValidationExceptionReason",
            VALIDATION_EXCEPTION_REASON_VALUES,
        ),
    ];

    for (case, catalog) in rows {
        let declared = modelled_enum_values(&model, case);
        assert!(
            !declared.is_empty(),
            "case {case}: the model declares this enum, so its value set must be readable"
        );
        let carried: BTreeSet<String> = catalog.iter().map(|value| (*value).to_string()).collect();
        assert_eq!(
            carried, declared,
            "case {case}: expected the catalog to carry the modelled value set {declared:?}, \
             got {carried:?}"
        );
        assert_eq!(
            catalog.len(),
            carried.len(),
            "case {case}: expected {} values, got {} — a value is listed twice",
            carried.len(),
            catalog.len()
        );
    }
}

/// RULE 3: every answer a successful call gives carries exactly the members the model declares
/// for that operation's output shape, once every optional member the answer can report is
/// supplied — no member the model does not declare, and no modelled member left unfilled.
///
/// The rows are the answers themselves, over the same shape set rule 1 holds for: a create, a
/// read and an update of each of this service's two resources, the summary each list
/// projection reports for them, and a minted chat token. They differ along the operation, the
/// resource, the destination union member the configuration carries and whether the answer is
/// a whole resource or a projection of one.
#[tokio::test]
async fn every_answer_carries_exactly_the_members_the_model_declares() {
    let model = model();
    let emulator = Emulator::new();

    // Every optional member of each create is supplied, so the answers can report every
    // member the model declares for them.
    let configuration = emulator
        .ok(
            "CreateLoggingConfiguration",
            &json!({
                "name": "chat-logs",
                "destinationConfiguration": { "s3": { "bucketName": "chat-activity" } },
                "tags": { "team": "chat" }
            }),
        )
        .await;
    let configuration_arn = text(&configuration, "arn");

    let room = emulator
        .ok(
            "CreateRoom",
            &json!({
                "name": "lobby",
                "maximumMessageLength": 500,
                "maximumMessageRatePerSecond": 10,
                "messageReviewHandler": {
                    "uri": REVIEW_HANDLER_URI,
                    "fallbackResult": "DENY"
                },
                "tags": { "tier": "gold" },
                "loggingConfigurationIdentifiers": [&configuration_arn]
            }),
        )
        .await;
    let room_arn = text(&room, "arn");

    let read_room = emulator
        .ok("GetRoom", &json!({ "identifier": &room_arn }))
        .await;
    let updated_room = emulator
        .ok(
            "UpdateRoom",
            &json!({
                "identifier": &room_arn,
                "name": "lobby-2",
                "maximumMessageLength": 1,
                "maximumMessageRatePerSecond": 1,
                "messageReviewHandler": {
                    "uri": REVIEW_HANDLER_URI,
                    "fallbackResult": "ALLOW"
                },
                "loggingConfigurationIdentifiers": [&configuration_arn]
            }),
        )
        .await;
    let listed_rooms = emulator.ok("ListRooms", &json!({})).await;

    let read_configuration = emulator
        .ok(
            "GetLoggingConfiguration",
            &json!({ "identifier": &configuration_arn }),
        )
        .await;
    let updated_configuration = emulator
        .ok(
            "UpdateLoggingConfiguration",
            &json!({
                "identifier": &configuration_arn,
                "name": "chat-logs-2",
                "destinationConfiguration": {
                    "cloudWatchLogs": { "logGroupName": "/aws/ivschat/rooms" }
                }
            }),
        )
        .await;
    let listed_configurations = emulator.ok("ListLoggingConfigurations", &json!({})).await;

    let token = emulator
        .ok(
            "CreateChatToken",
            &json!({
                "roomIdentifier": &room_arn,
                "userId": "viewer-1",
                "capabilities": ["SEND_MESSAGE"],
                "sessionDurationInMinutes": 60,
                "attributes": { "display": "Viewer" }
            }),
        )
        .await;

    let rows: [(&str, &str, Value); 9] = [
        ("CreateRoom", "CreateRoomResponse", room),
        ("GetRoom", "GetRoomResponse", read_room),
        ("UpdateRoom", "UpdateRoomResponse", updated_room),
        (
            "ListRooms",
            "RoomSummary",
            listed_rooms["rooms"][0].clone(),
        ),
        ("CreateChatToken", "CreateChatTokenResponse", token),
        (
            "CreateLoggingConfiguration",
            "CreateLoggingConfigurationResponse",
            configuration,
        ),
        (
            "GetLoggingConfiguration",
            "GetLoggingConfigurationResponse",
            read_configuration,
        ),
        (
            "UpdateLoggingConfiguration",
            "UpdateLoggingConfigurationResponse",
            updated_configuration,
        ),
        (
            "ListLoggingConfigurations",
            "LoggingConfigurationSummary",
            listed_configurations["loggingConfigurations"][0].clone(),
        ),
    ];

    for (case, shape, answer) in rows {
        let declared = modelled_members(&model, shape);
        let reported = reported_members(&answer);
        assert_eq!(
            reported, declared,
            "case {case}: expected the answer to carry the member set the model declares for \
             {shape} ({declared:?}), got {reported:?} from {answer}"
        );
    }
}
