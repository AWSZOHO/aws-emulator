// SPDX-License-Identifier: CC0-1.0

//! The ORDER this front door lists an enumerated type's admissible values in when it refuses a
//! value outside that type, asserted end to end.
//!
//! RULE: a constraint refusal of a value outside an enumerated type names the values that type
//! admits in the order this front door's own TABLE of those values is walked — ascending
//! bucket, the bucket being the low bits of the value's string hash, two values sharing a
//! bucket read from the head each was pushed onto — and NOT in the order the model declares
//! them. The order is computed from the declared values themselves, so it belongs to the
//! enumerated TYPE: every member of every operation targeting one type is listed alike,
//! whatever the depth, the binding or the operation.
//!
//! The rows span that claim rather than one recorded message: three operations, members at the
//! top level of a body, inside a nested structure and inside a list element, enumerated types
//! of two, three and five values, and two types whose values SHARE a bucket — the case that
//! pins which end of a bucket's chain is read first. The envelope, the member path and the
//! requirement around the set are the framework's and are asserted whole, so a re-ordered set
//! cannot arrive in a re-worded sentence.

use serde_json::{json, Value};

use crate::bot_lifecycle::{call, emulator, error_code, text};

/// The whole message a refusal of ONE value outside an enumerated type states: the counted
/// envelope, the clause naming the member, the requirement, and the admissible values.
fn one_enum_clause(path: &str, values: &[&str]) -> String {
    format!(
        "1 validation error detected: Value at '{path}' failed to satisfy constraint: Member \
         must satisfy enum value set: [{}]",
        values.join(", ")
    )
}

/// A `ListSlotTypes` URI, whose bot id and version satisfy their modelled shapes so the only
/// requirement a row breaks is the one it is about.
fn slot_types_uri() -> String {
    "/bots/ABCDEFGHIJ/botversions/DRAFT/botlocales/en_US/slottypes".to_string()
}

#[tokio::test]
async fn an_enum_value_set_is_listed_in_the_order_this_front_door_lists_it() {
    let router = emulator();

    // (case, URI, request body, the member path, the values as this front door lists them)
    let cases: Vec<(&str, String, Value, &str, Vec<&str>)> = vec![
        (
            // `SlotTypeFilterName`, declared [SlotTypeName, ExternalSourceType]
            // (`smithy_query(query="shape",shape="SlotTypeFilterName")`).
            "a filter name inside a list element",
            slot_types_uri(),
            json!({
                "filters": [{ "name": "NotAFilter", "values": ["Order"], "operator": "EQ" }],
            }),
            "filters.1.member.name",
            vec!["ExternalSourceType", "SlotTypeName"],
        ),
        (
            // `SlotTypeFilterOperator`, declared [CO, EQ]: both values sit in ONE bucket, and
            // the chain is read from the head each was pushed onto, so the later-declared
            // value is listed first.
            "a filter operator whose two values share a bucket",
            slot_types_uri(),
            json!({
                "filters": [{ "name": "SlotTypeName", "values": ["Order"], "operator": "NE" }],
            }),
            "filters.1.member.operator",
            vec!["EQ", "CO"],
        ),
        (
            // `SlotTypeSortAttribute`, declared [SlotTypeName, LastUpdatedDateTime].
            "a sort attribute inside a nested structure",
            slot_types_uri(),
            json!({ "sortBy": { "attribute": "NotAnAttribute", "order": "Ascending" } }),
            "sortBy.attribute",
            vec!["LastUpdatedDateTime", "SlotTypeName"],
        ),
        (
            // `TestExecutionSortAttribute`, declared [TestSetName, CreationDateTime].
            "a sort attribute of another operation",
            "/testexecutions".to_string(),
            json!({ "sortBy": { "attribute": "NotAnAttribute", "order": "Ascending" } }),
            "sortBy.attribute",
            vec!["CreationDateTime", "TestSetName"],
        ),
        (
            // `SortOrder`, declared [Ascending, Descending]: the second type of this model
            // whose values share a bucket.
            "a sort order whose two values share a bucket",
            "/testexecutions".to_string(),
            json!({ "sortBy": { "attribute": "CreationDateTime", "order": "Sideways" } }),
            "sortBy.order",
            vec!["Descending", "Ascending"],
        ),
        (
            // `TestResultTypeFilter`, declared [OverallTestResults,
            // ConversationLevelTestResults, IntentClassificationTestResults,
            // SlotResolutionTestResults, UtteranceLevelResults].
            "a result type filter of five values",
            "/testexecutions/ABCDEFGHIJ/results".to_string(),
            json!({ "resultFilterBy": { "resultTypeFilter": "NotAType" } }),
            "resultFilterBy.resultTypeFilter",
            vec![
                "IntentClassificationTestResults",
                "UtteranceLevelResults",
                "ConversationLevelTestResults",
                "OverallTestResults",
                "SlotResolutionTestResults",
            ],
        ),
    ];

    for (case, uri, body, path, values) in cases {
        let (status, refused) = call(&router, "POST", &uri, Some(body)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400 refusal, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {refused:?}"
        );
        let message = text(&refused, "message");
        let expected = one_enum_clause(path, &values);
        assert_eq!(
            message, expected,
            "case {case:?}: expected the message {expected:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn the_listed_set_is_the_declared_set_re_ordered() {
    let router = emulator();

    // (case, URI, request body, the values the model declares for the member's type — in the
    // model's own declaration order, which is NOT the order the refusal lists them in)
    let cases: Vec<(&str, String, Value, Vec<&str>)> = vec![
        (
            "a filter name",
            slot_types_uri(),
            json!({
                "filters": [{ "name": "NotAFilter", "values": ["Order"], "operator": "EQ" }],
            }),
            vec!["SlotTypeName", "ExternalSourceType"],
        ),
        (
            "a sort attribute",
            "/testexecutions".to_string(),
            json!({ "sortBy": { "attribute": "NotAnAttribute", "order": "Ascending" } }),
            vec!["TestSetName", "CreationDateTime"],
        ),
        (
            "a result type filter",
            "/testexecutions/ABCDEFGHIJ/results".to_string(),
            json!({ "resultFilterBy": { "resultTypeFilter": "NotAType" } }),
            vec![
                "OverallTestResults",
                "ConversationLevelTestResults",
                "IntentClassificationTestResults",
                "SlotResolutionTestResults",
                "UtteranceLevelResults",
            ],
        ),
    ];

    for (case, uri, body, declared) in cases {
        let (status, refused) = call(&router, "POST", &uri, Some(body)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400 refusal, got {status} {refused:?}"
        );
        let message = text(&refused, "message");
        let listed = listed_values(&message).unwrap_or_else(|| {
            panic!("case {case:?}: the message states no enum value set: {message:?}")
        });
        let mut sorted_listed = listed.clone();
        sorted_listed.sort_unstable();
        let mut sorted_declared: Vec<String> =
            declared.iter().map(|value| (*value).to_string()).collect();
        sorted_declared.sort_unstable();
        assert_eq!(
            sorted_listed, sorted_declared,
            "case {case:?}: the listed set must be the declared one re-ordered, got {listed:?}"
        );
        // The declaration order is what a caller must NOT read back: the whole point of the
        // rule is that the listing is the front door's own.
        assert_ne!(
            listed,
            declared
                .iter()
                .map(|value| (*value).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected an order of this front door's own, got the model's"
        );
    }
}

/// The values the `Member must satisfy enum value set: [ … ]` clause of `message` lists, in the
/// order it lists them, or `None` when the message states no such clause.
fn listed_values(message: &str) -> Option<Vec<String>> {
    let (_, listed) = message.split_once("enum value set: [")?;
    let (listed, _) = listed.split_once(']')?;
    Some(listed.split(", ").map(str::to_string).collect())
}
