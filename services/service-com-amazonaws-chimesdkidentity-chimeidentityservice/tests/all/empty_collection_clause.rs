// SPDX-License-Identifier: CC0-1.0

//! The VALUE half of a boundary constraint clause about a collection the request sent EMPTY,
//! end to end over HTTP.
//!
//! The wire harness is the lifecycle suite's ([`crate::app_instance_lifecycle::Emulator`]):
//! this service mounted on the production router over one shared engine, so what is pinned is
//! the emulator's HTTP behaviour rather than an internal helper.
//!
//! The RULE pinned here, one level above the recorded case (one list on one operation):
//!
//! > A clause of a boundary constraint refusal about a member whose own `@length` a
//! > COLLECTION broke states that collection as the request carried it — `Value
//! > '<the collection>' at '<member path>' failed to satisfy constraint: <requirement>` — so a
//! > collection sent EMPTY is stated as the empty list it is (`[]`). The envelope, the member
//! > path and the requirement stay the framework's, and a clause of any other class on the
//! > same refusal is untouched.
//!
//! The rows span what the rule generalises over: WHICH collection member broke its bound (the
//! tag list a tagging call carries and the key list its removal direction carries — the two
//! collection-valued members of the routes this service owns for the whole Chime family),
//! WHOSE resource the call addressed (this service's own resource space and a sibling
//! member's), and whether the refusal carries that clause alone or beside another class.

use serde_json::{json, Value};

use crate::app_instance_lifecycle::Emulator;

/// The shared tagging routes of the family, which this service is the declared owner of for a
/// request that names no family endpoint host. Source: `smithy_query(query="digest")` —
/// `TagResource` `POST /tags?operation=tag-resource`, `UntagResource`
/// `POST /tags?operation=untag-resource`.
const TAG_RESOURCE: &str = "/tags?operation=tag-resource";
const UNTAG_RESOURCE: &str = "/tags?operation=untag-resource";

/// The requirement half of the `@length` minimum both collections declare
/// (`smithy_query(query="operation",operation="TagResource,UntagResource")` — `Tags` and
/// `TagKeys`, `@length` 1..50).
const AT_LEAST_ONE: &str = "Member must have length greater than or equal to 1";

/// The `message` of an error answer, whichever casing the layer that produced it spells.
fn message_of(body: &Value) -> String {
    body.pointer("/message")
        .or_else(|| body.pointer("/Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// RULE: a tag list or key list sent EMPTY is stated as `[]` in the clause that refuses it,
/// under AWS's envelope, for either of the collection-valued members of the shared tagging
/// routes and whichever member's resource the call addressed.
#[tokio::test]
async fn an_empty_collection_is_stated_as_the_empty_list_it_is() {
    let emulator = Emulator::new();
    let held = emulator.app_instance("empty-collection", "token-empty").await;

    // Rows: the two collection members, each addressed at a resource of this service and at a
    // sibling member's resource, since the routes serve the whole family.
    let sibling = "arn:aws:chime:us-east-1:000000000000:media-pipeline/\
                   8f14e45f-ceea-467a-9ba1-3d1e2b3c4d5e";
    let rows: Vec<(String, &str, &str, Value)> = vec![
        (
            format!("an empty tag list at {held}"),
            TAG_RESOURCE,
            "tags",
            json!({ "ResourceARN": held, "Tags": [] }),
        ),
        (
            "an empty tag list at a sibling member's resource".to_string(),
            TAG_RESOURCE,
            "tags",
            json!({ "ResourceARN": sibling, "Tags": [] }),
        ),
        (
            format!("an empty key list at {held}"),
            UNTAG_RESOURCE,
            "tagKeys",
            json!({ "ResourceARN": held, "TagKeys": [] }),
        ),
        (
            "an empty key list at a sibling member's resource".to_string(),
            UNTAG_RESOURCE,
            "tagKeys",
            json!({ "ResourceARN": sibling, "TagKeys": [] }),
        ),
    ];

    for (case, route, member, body) in rows {
        let (status, payload) = emulator.call("POST", route, Some(body)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {payload}"
        );
        let message = message_of(&payload);
        assert_eq!(
            message,
            format!(
                "1 validation error detected: Value '[]' at '{member}' failed to satisfy \
                 constraint: {AT_LEAST_ONE}"
            ),
            "case {case:?}: expected the empty collection stated, got {message:?}"
        );
    }
}

/// RULE (the other half): the clause states the collection and never the validating walk's
/// own size summary of it, and a clause of another class on the same refusal keeps the value
/// half that class states.
#[tokio::test]
async fn the_clause_states_the_collection_and_leaves_another_class_alone() {
    let emulator = Emulator::new();
    let case = "an empty tag list beside an ARN outside its expression";
    let (status, payload) = emulator
        .call(
            "POST",
            TAG_RESOURCE,
            Some(json!({ "ResourceARN": "not an arn", "Tags": [] })),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400, got {status} with {payload}"
    );
    let message = message_of(&payload);
    assert!(
        message.starts_with("2 validation errors detected: "),
        "case {case:?}: expected AWS's plural envelope, got {message:?}"
    );
    assert!(
        message.contains(&format!(
            "Value '[]' at 'tags' failed to satisfy constraint: {AT_LEAST_ONE}"
        )),
        "case {case:?}: expected the empty collection stated, got {message:?}"
    );
    assert!(
        message.contains("Value 'not an arn' at 'resourceARN' failed to satisfy constraint: "),
        "case {case:?}: expected the other clause to keep its own value half, got {message:?}"
    );
    for summary in ["0 items", "0 entries", "Value at 'tags'"] {
        assert!(
            !message.contains(summary),
            "case {case:?}: expected no trace of the walk's own {summary:?}, got {message:?}"
        );
    }
}
