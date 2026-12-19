// SPDX-License-Identifier: CC0-1.0

//! How a tag map outside the modelled key and value lengths is REFUSED.
//!
//! `TagMap` targets `TagKey` (`@length(min: 1, max: 128)`) for its keys and `TagValue`
//! (`@length(min: 0, max: 256)`) for its values — `smithy_query(query="shape",
//! shape="TagMap,TagKey,TagValue")` — and a violation of either is a bad REQUEST, refused with
//! the sentence the request validator states every constraint violation in: how many were
//! detected, the member's own value (for a map, the whole map), the member, and the clause of
//! the constraint that was broken, which names the SIDE of the map it belongs to and lists that
//! side's bounds.
//!
//! The rows walk each published bound and one past it, on both sides of the map, through both
//! operations that take a `TagMap`.

use serde_json::json;

use super::emulator::{error_code, error_message, Emulator};

/// `TagKey`'s own bounds.
const MIN_KEY_CHARS: usize = 1;
const MAX_KEY_CHARS: usize = 128;
/// `TagValue`'s own bounds.
const MIN_VALUE_CHARS: usize = 0;
const MAX_VALUE_CHARS: usize = 256;

/// The dimension the tagged scalable target scales.
const DIMENSION: &str = "dynamodb:table:ReadCapacityUnits";

/// The clause a violation of the map's KEY side is stated with.
fn map_key_clause(rendered_map: &str) -> String {
    format!(
        "1 validation error detected: Value '{rendered_map}' at 'tags' failed to satisfy \
         constraint: Map keys must satisfy constraint: [Member must have length less than or \
         equal to {MAX_KEY_CHARS}, Member must have length greater than or equal to \
         {MIN_KEY_CHARS}]"
    )
}

/// And the clause a violation of its VALUE side is stated with.
fn map_value_clause(rendered_map: &str) -> String {
    format!(
        "1 validation error detected: Value '{rendered_map}' at 'tags' failed to satisfy \
         constraint: Map value must satisfy constraint: [Member must have length less than or \
         equal to {MAX_VALUE_CHARS}, Member must have length greater than or equal to \
         {MIN_VALUE_CHARS}]"
    )
}

/// One row: the single entry the batch carries, and whether the lengths admit it.
struct TagRow {
    case: &'static str,
    key_chars: usize,
    value_chars: usize,
    /// Which side of the map the row breaks, or `None` for a row inside both bounds.
    broken: Option<Side>,
}

/// The side of a map a length constraint belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Keys,
    Value,
}

/// The table: each published bound, and one past it, on each side.
const TAG_TABLE: &[TagRow] = &[
    TagRow {
        case: "a key and a value at their maxima",
        key_chars: MAX_KEY_CHARS,
        value_chars: MAX_VALUE_CHARS,
        broken: None,
    },
    TagRow {
        case: "a key at its minimum and a value at its",
        key_chars: MIN_KEY_CHARS,
        value_chars: MIN_VALUE_CHARS,
        broken: None,
    },
    TagRow {
        case: "a key one character past its maximum",
        key_chars: MAX_KEY_CHARS + 1,
        value_chars: 1,
        broken: Some(Side::Keys),
    },
    TagRow {
        case: "a key far past its maximum",
        key_chars: MAX_KEY_CHARS + 40,
        value_chars: 1,
        broken: Some(Side::Keys),
    },
    TagRow {
        case: "a key below its minimum",
        key_chars: 0,
        value_chars: 1,
        broken: Some(Side::Keys),
    },
    TagRow {
        case: "a value one character past its maximum",
        key_chars: 4,
        value_chars: MAX_VALUE_CHARS + 1,
        broken: Some(Side::Value),
    },
    TagRow {
        case: "a value far past its maximum",
        key_chars: 4,
        value_chars: MAX_VALUE_CHARS + 90,
        broken: Some(Side::Value),
    },
];

#[tokio::test]
async fn a_tag_length_violation_is_refused_in_the_validators_own_wording() {
    let emulator = Emulator::empty();
    let target = emulator.given_target(DIMENSION, 1, 10).await;
    let arn = emulator.target_arn(&target).await;

    for row in TAG_TABLE {
        let case = row.case;
        let key = "k".repeat(row.key_chars);
        let value = "v".repeat(row.value_chars);
        let (status, body) = emulator
            .call(
                "TagResource",
                json!({"ResourceARN": arn, "Tags": {key.clone(): value.clone()}}),
            )
            .await;
        let Some(side) = row.broken else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected a tag inside both bounds to be accepted, got {status} \
                 {body:?}"
            );
            continue;
        };
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {body:?}"
        );
        // The member's own value is the whole map, rendered as its entries.
        let rendered = format!("{{{key}={value}}}");
        let expected = match side {
            Side::Keys => map_key_clause(&rendered),
            Side::Value => map_value_clause(&rendered),
        };
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn a_tags_member_the_framework_judges_keeps_its_own_refusal() {
    let emulator = Emulator::empty();
    let target = emulator.given_target(DIMENSION, 1, 10).await;
    let arn = emulator.target_arn(&target).await;

    // `Tags` is required on TagResource, so a request that omits it is refused by the
    // framework's own walk — the seam that words a tag-LENGTH violation restates that clause
    // nowhere, so it stands exactly as the walk wrote it.
    let (status, body) = emulator
        .call("TagResource", json!({"ResourceARN": arn}))
        .await;
    assert_eq!(
        status, 400,
        "case \"no Tags at all\": expected HTTP 400, got {status} {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "case \"no Tags at all\": expected a ValidationException, got {body:?}"
    );
    assert_eq!(
        error_message(&body),
        "1 validation error detected: Value null at 'tags' failed to satisfy constraint: Member \
         must not be null",
        "case \"no Tags at all\": expected the framework's own clause, got {body:?}"
    );

    // And a `Tags` that is not a map at all is no tag map either: the request is refused
    // rather than served with an empty one.
    for (case, tags) in [
        ("a Tags that is a list", json!([])),
        ("a Tags that is a string", json!("team=search")),
    ] {
        let (status, body) = emulator
            .call("TagResource", json!({"ResourceARN": arn, "Tags": tags}))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {body:?}"
        );
    }
}

#[tokio::test]
async fn the_same_wording_refuses_the_tags_a_registration_carries() {
    let emulator = Emulator::empty();
    // `Tags` is create-time on `RegisterScalableTarget`, so the batch is judged on the call
    // that creates the target.
    let namespace = "dynamodb";
    let resource_id = "table/tagged-at-creation";
    emulator.given_resource(namespace, resource_id, 1).await;
    let key = "k".repeat(MAX_KEY_CHARS + 1);
    let (status, body) = emulator
        .call(
            "RegisterScalableTarget",
            json!({
                "ServiceNamespace": namespace,
                "ResourceId": resource_id,
                "ScalableDimension": DIMENSION,
                "MinCapacity": 1,
                "MaxCapacity": 10,
                "Tags": {key.clone(): "v"},
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case \"an over-long key at creation\": expected HTTP 400, got {status} {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "case \"an over-long key at creation\": expected a ValidationException, got {body:?}"
    );
    let expected = map_key_clause(&format!("{{{key}=v}}"));
    let message = error_message(&body);
    assert_eq!(
        message, expected,
        "case \"an over-long key at creation\": expected {expected:?}, got {message:?}"
    );

    // And the refused registration left no target behind.
    let (status, listed) = emulator
        .call(
            "DescribeScalableTargets",
            json!({"ServiceNamespace": namespace, "ResourceIds": [resource_id]}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"after the refusal\": expected DescribeScalableTargets to answer 200, got \
         {status} {listed:?}"
    );
    assert_eq!(
        listed["ScalableTargets"].as_array().map(Vec::len),
        Some(0),
        "case \"after the refusal\": expected the refused registration to store nothing, got \
         {listed:?}"
    );
}

#[tokio::test]
async fn a_batch_with_two_violations_states_both() {
    let emulator = Emulator::empty();
    let target = emulator.given_target(DIMENSION, 1, 10).await;
    let arn = emulator.target_arn(&target).await;

    let over_key = "k".repeat(MAX_KEY_CHARS + 1);
    let over_value = "v".repeat(MAX_VALUE_CHARS + 1);
    let (status, body) = emulator
        .call(
            "TagResource",
            json!({
                "ResourceARN": arn,
                "Tags": {over_key.clone(): "v", "a": over_value.clone()},
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case \"two violations\": expected HTTP 400, got {status} {body:?}"
    );
    let message = error_message(&body);
    // The count opens the sentence, and one clause states each SIDE of the map whose
    // constraint was broken, in the order the map declares its sides — so one batch is refused
    // with one message whatever order its entries arrived in.
    let rendered = format!("{{a={over_value}, {over_key}=v}}");
    let expected = format!(
        "2 validation errors detected: Value '{rendered}' at 'tags' failed to satisfy \
         constraint: Map keys must satisfy constraint: [Member must have length less than or \
         equal to {MAX_KEY_CHARS}, Member must have length greater than or equal to \
         {MIN_KEY_CHARS}]; Value '{rendered}' at 'tags' failed to satisfy constraint: Map \
         value must satisfy constraint: [Member must have length less than or equal to \
         {MAX_VALUE_CHARS}, Member must have length greater than or equal to {MIN_VALUE_CHARS}]"
    );
    assert_eq!(
        message, expected,
        "case \"two violations\": expected {expected:?}, got {message:?}"
    );
}
