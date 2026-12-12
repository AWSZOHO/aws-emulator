// SPDX-License-Identifier: CC0-1.0

//! How this service answers a request body carrying a value the modelled member it is bound
//! to cannot be READ from, end to end over HTTP.
//!
//! The rule under test belongs to the awsJson1_1 wire protocol rather than to any one
//! operation: a top-level body member whose JSON class the modelled type of that member
//! cannot be read from never becomes a value at all, so the request is refused at the
//! DESERIALIZATION layer — HTTP 400 under the protocol's own `SerializationException`, whose
//! CAPITALIZED `Message` member states the class of value sent and what it could not be read
//! as — before the constraint walk weighs anything and before any handler (or any stub's 501)
//! runs. A value that WAS read and then broke a rule the model declares keeps this service's
//! own constraint refusal, under its own code and sentence.
//!
//! The request harness (`emulator`, `call`, `Answer`) is the lifecycle suite's — see
//! `gateway_nfs_share_lifecycle`.

use serde_json::{json, Value};

use crate::gateway_nfs_share_lifecycle::{call, emulator, Answer, ACCOUNT_ID, REGION};

/// The wire error code (`__type`) the deserialization layer refuses under. It is the
/// PROTOCOL's own error — no operation of this service models it — and it is spelled out here
/// so a change to it fails this test.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// The wire error code a value that was READ and then broke a rule the model declares is
/// refused under, which is the OTHER layer and must stay distinguishable from the one above.
const BOUNDARY_REFUSAL: &str = "ValidationException";

/// The fixed half of the constraint layer's sentence, for the rows that check the two layers
/// are told apart.
const INVALID_INPUT_PREFIX: &str = "The following request fields contain invalid input: ";

/// A `GatewayARN` inside `GatewayARN`'s 50..500, so a row that carries it is refused for its
/// OTHER member alone.
fn well_formed_gateway_arn() -> String {
    format!("arn:aws:storagegateway:{REGION}:{ACCOUNT_ID}:gateway/sgw-00001111")
}

/// A `FileShareARN` inside `FileShareARN`'s 50..500 that no create ever minted.
fn well_formed_share_arn() -> String {
    format!("arn:aws:storagegateway:{REGION}:{ACCOUNT_ID}:share/share-00001111")
}

/// One request carrying a value nothing could be read from, and the sentence the refusal
/// states.
struct UnreadableCase {
    name: &'static str,
    operation: &'static str,
    request: Value,
    sentence: &'static str,
}

/// The rows differ along everything the rule generalises over: the CLASS of JSON value sent
/// (a quoted literal, a number, a flag, a list, an object), the modelled type of the member it
/// is bound to (boolean, string, integer), the operation it was sent to (five of them, one
/// still a stub answering 501 for a request it could serve), and which member of that
/// operation carried it. Every member and type cited is this service's Smithy model's
/// (`smithy_query(query="operation", operation="<Operation>")`).
fn unreadable_cases() -> Vec<UnreadableCase> {
    vec![
        UnreadableCase {
            name: "DeleteFileShare, a quoted literal bound to the boolean ForceDelete",
            operation: "DeleteFileShare",
            request: json!({
                "FileShareARN": well_formed_share_arn(),
                "ForceDelete": "true",
            }),
            sentence: "STRING_VALUE can not be converted to an Boolean",
        },
        UnreadableCase {
            name: "DeleteFileShare, a number bound to the boolean ForceDelete",
            operation: "DeleteFileShare",
            request: json!({
                "FileShareARN": well_formed_share_arn(),
                "ForceDelete": 1,
            }),
            sentence: "NUMBER_VALUE can not be converted to an Boolean",
        },
        UnreadableCase {
            name: "DeleteTape, an object bound to the boolean BypassGovernanceRetention",
            operation: "DeleteTape",
            request: json!({
                "GatewayARN": well_formed_gateway_arn(),
                "TapeARN": format!(
                    "arn:aws:storagegateway:{REGION}:{ACCOUNT_ID}:tape/TAPE00001111"
                ),
                "BypassGovernanceRetention": { "BypassGovernanceRetention": true },
            }),
            sentence: "OBJECT_VALUE can not be converted to an Boolean",
        },
        UnreadableCase {
            name: "DescribeMaintenanceStartTime, a number bound to the string GatewayARN",
            operation: "DescribeMaintenanceStartTime",
            request: json!({ "GatewayARN": 7 }),
            sentence: "NUMBER_VALUE can not be converted to a String",
        },
        UnreadableCase {
            name: "DescribeMaintenanceStartTime, a flag bound to the string GatewayARN",
            operation: "DescribeMaintenanceStartTime",
            request: json!({ "GatewayARN": true }),
            sentence: "BOOLEAN_VALUE can not be converted to a String",
        },
        UnreadableCase {
            name: "DescribeMaintenanceStartTime, a list bound to the string GatewayARN",
            operation: "DescribeMaintenanceStartTime",
            request: json!({ "GatewayARN": [well_formed_gateway_arn()] }),
            sentence: "ARRAY_VALUE can not be converted to a String",
        },
        UnreadableCase {
            name: "UpdateMaintenanceStartTime, a quoted literal bound to the integer HourOfDay",
            operation: "UpdateMaintenanceStartTime",
            request: json!({
                "GatewayARN": well_formed_gateway_arn(),
                "HourOfDay": "7",
                "MinuteOfHour": 0,
            }),
            sentence: "STRING_VALUE can not be converted to an Integer",
        },
        UnreadableCase {
            name: "CreateTapePool, a flag bound to the integer RetentionLockTimeInDays",
            operation: "CreateTapePool",
            request: json!({
                "PoolName": "pool-one",
                "StorageClass": "GLACIER",
                "RetentionLockTimeInDays": true,
            }),
            sentence: "BOOLEAN_VALUE can not be converted to an Integer",
        },
        UnreadableCase {
            // A request the deserialization layer refuses never reaches the operation, so a
            // still-scaffolded one answers this refusal rather than its 501.
            name: "AddTagsToResource, a number bound to the string ResourceARN",
            operation: "AddTagsToResource",
            request: json!({ "ResourceARN": 7, "Tags": [] }),
            sentence: "NUMBER_VALUE can not be converted to a String",
        },
    ]
}

/// RULE: a top-level body value the modelled member it is bound to cannot be read from is
/// refused 400 `SerializationException`, with the sentence naming the CLASS of value sent and
/// what it could not be read as, under the capitalized `Message` member.
#[tokio::test]
async fn an_unreadable_value_is_the_protocols_own_refusal() {
    let router = emulator();
    for case in unreadable_cases() {
        let answer = call(&router, case.operation, case.request.clone()).await;
        assert_eq!(
            answer.status, 400,
            "case {}: expected HTTP 400, got {} with {:?}",
            case.name, answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            SERIALIZATION_EXCEPTION,
            "case {}: expected the protocol's own error code, got {:?}",
            case.name,
            answer.body
        );
        assert_eq!(
            answer.body["Message"].as_str(),
            Some(case.sentence),
            "case {}: expected the sentence {:?} under Message, got {:?}",
            case.name,
            case.sentence,
            answer.body
        );
        assert!(
            answer.body.get("message").is_none(),
            "case {}: a serialization refusal states nothing under the lowercase message \
             member, got {:?}",
            case.name,
            answer.body
        );
    }
}

/// RULE: the two layers are ordered. A value that READS and then breaks a rule the model
/// declares keeps this service's constraint refusal; a request that carries BOTH an unreadable
/// value and a broken rule is the earlier layer's, because the value never became one.
#[tokio::test]
async fn the_deserialization_layer_is_read_before_any_rule_is_weighed() {
    let router = emulator();

    // Every value reads, and the ARN is shorter than `FileShareARN`'s 50: the constraint
    // layer's refusal, in this service's own words.
    let weighed = call(
        &router,
        "DeleteFileShare",
        json!({ "FileShareARN": "arn:aws:storagegateway:::share/s", "ForceDelete": true }),
    )
    .await;
    assert_eq!(
        weighed.status, 400,
        "case a value that reads and breaks a bound: expected HTTP 400, got {} with {:?}",
        weighed.status, weighed.body
    );
    assert_eq!(
        weighed.error_code(),
        BOUNDARY_REFUSAL,
        "case a value that reads and breaks a bound: expected the constraint layer's code, \
         got {:?}",
        weighed.body
    );
    assert_eq!(
        weighed.message(),
        format!("{INVALID_INPUT_PREFIX}fileShareARN."),
        "case a value that reads and breaks a bound: got {:?}",
        weighed.body
    );

    // The same broken bound WITH an unreadable value beside it: refused one layer earlier,
    // and the sentence is about the value nothing could be read from.
    let unread = call(
        &router,
        "DeleteFileShare",
        json!({ "FileShareARN": "arn:aws:storagegateway:::share/s", "ForceDelete": "true" }),
    )
    .await;
    assert_eq!(
        unread.error_code(),
        SERIALIZATION_EXCEPTION,
        "case an unreadable value beside a broken bound: expected the protocol's own code, \
         got {:?}",
        unread.body
    );
    assert_eq!(
        unread.body["Message"].as_str(),
        Some("STRING_VALUE can not be converted to an Boolean"),
        "case an unreadable value beside a broken bound: got {:?}",
        unread.body
    );

    // A request whose required member is ABSENT carries no unreadable value: absence is the
    // constraint layer's, so this layer must not claim it.
    let absent = call(&router, "DescribeMaintenanceStartTime", json!({})).await;
    assert_eq!(
        absent.error_code(),
        BOUNDARY_REFUSAL,
        "case an absent required member: expected the constraint layer's code, got {:?}",
        absent.body
    );
    assert_eq!(
        absent.message(),
        format!("{INVALID_INPUT_PREFIX}gatewayARN."),
        "case an absent required member: got {:?}",
        absent.body
    );
}

/// RULE: this layer refuses nothing a request's values can be read into. A request whose every
/// value reads is served by the operation it named, which answers for its own reasons — never
/// the protocol's marshalling failure.
#[tokio::test]
async fn a_request_whose_values_read_is_served_by_its_operation() {
    let router = emulator();
    // (case, the operation, a request whose every top-level value reads)
    let rows: [(&str, &str, Value); 4] = [
        (
            "a flag bound to the boolean ForceDelete",
            "DeleteFileShare",
            json!({ "FileShareARN": well_formed_share_arn(), "ForceDelete": false }),
        ),
        (
            "the boolean member left out altogether",
            "DeleteFileShare",
            json!({ "FileShareARN": well_formed_share_arn() }),
        ),
        (
            "an explicit null where a value could have been",
            "DeleteFileShare",
            json!({ "FileShareARN": well_formed_share_arn(), "ForceDelete": null }),
        ),
        (
            "text bound to the string GatewayARN",
            "DescribeMaintenanceStartTime",
            json!({ "GatewayARN": well_formed_gateway_arn() }),
        ),
    ];
    for (case, operation, request) in rows {
        let answer: Answer = call(&router, operation, request.clone()).await;
        assert_ne!(
            answer.error_code(),
            SERIALIZATION_EXCEPTION,
            "case {case:?}: every value reads, so {operation} answers for its own reasons, \
             got {:?}",
            answer.body
        );
        assert!(
            answer.body.get("Message").is_none(),
            "case {case:?}: only a serialization refusal states a capitalized Message, got {:?}",
            answer.body
        );
    }
}
