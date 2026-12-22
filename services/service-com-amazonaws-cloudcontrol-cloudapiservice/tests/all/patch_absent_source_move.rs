// SPDX-License-Identifier: CC0-1.0

//! What a `move` whose SOURCE the resource model does not carry does.
//!
//! The rule every case here holds the service to: **RFC 6902 states a `move` as the removal of
//! the value at `from` followed by an `add` of that value at `path`. Where the model carries
//! nothing at `from` there is nothing to remove and no value to write, so the operation leaves
//! the member it names WITHOUT a value and the document's later operations apply exactly as they
//! were written: the document is not refused for the move. What the model then holds is judged
//! by the resource's OWN validation, which is where a refusal about a value belongs — so a
//! model left without a value the type requires is refused for THAT, and one the type admits is
//! applied.**
//!
//! A caller told its patch is structurally impossible rewrites the patch; a caller told the
//! resulting value is wrong rewrites the value. Only the second is true of a move from a path
//! the model does not hold, and the message a client matches on must say so — never a
//! patch-library sentence naming an internal operation label and a pointer the caller did not
//! send.
//!
//! The rows differ along what the rule generalises over: where the absent source is (a
//! top-level property, a member of an object the model does carry, an index past the end of a
//! list), what the target is (a member the type requires, one it does not, a property the model
//! does not carry at all), and what follows the move in the document. The control is the same
//! document with a source the model DOES carry, which moves the value.
//!
//! `patch_path_refusals` holds the neighbouring rule: a `copy` READS a value to duplicate, so a
//! source the model does not carry is a pointer that resolved to nothing and the document is
//! refused for it.

use serde_json::{json, Value};

use super::emulator::{code, message, progress, text, Emulator, STATUS_SUCCESS};

/// The type whose model carries a tag list of `{ Key, Value }` objects, in the CloudWatch Logs
/// service's own store.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// How the resource's own validation refuses a tag entry carrying no string for `member` — the
/// refusal the document below is judged by, not the patch reader's.
fn tag_member_refusal(member: &str) -> String {
    format!("'{member}' in tag must be a non-null string.")
}

/// The tags a group carries before each case patches it.
fn tags() -> Value {
    json!([
        { "Key": "team", "Value": "orders" },
        { "Key": "owner", "Value": "platform" },
    ])
}

#[tokio::test]
async fn a_move_from_an_absent_path_leaves_the_target_without_a_value() {
    let emulator = Emulator::with_cloudwatch_logs();
    let identifier = emulator
        .provision(
            LOG_GROUP,
            &json!({
                "LogGroupName": "absent-source-move",
                "Tags": tags(),
                // Set here because a group reports this property only once something has set
                // it, and one row's document goes on to replace it.
                "RetentionInDays": 7,
            }),
        )
        .await;
    let before = emulator.properties(LOG_GROUP, &identifier).await;

    // (case, the patch, the member the resource's own validation names)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "moving from a member of a tag the entry does not carry",
            json!([
                { "op": "move", "from": "/Tags/1/Owner", "path": "/Tags/1/Key" },
                { "op": "add", "path": "/Tags/1/Value", "value": "moved" },
                { "op": "replace", "path": "/RetentionInDays", "value": 3 },
            ]),
            "Key",
        ),
        (
            "moving from a top-level property the model does not carry",
            json!([{ "op": "move", "from": "/NoSuchProperty", "path": "/Tags/0/Value" }]),
            "Value",
        ),
        (
            "moving from an index past the end of the list",
            json!([{ "op": "move", "from": "/Tags/9", "path": "/Tags/0/Key" }]),
            "Key",
        ),
    ];

    for (case, patch, member) in rows {
        let (status, body) = emulator.update(LOG_GROUP, &identifier, &patch, None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert!(
            code(&body).contains("ValidationException"),
            "case {case:?}: expected ValidationException, got {:?}",
            code(&body)
        );
        let expected = tag_member_refusal(member);
        assert_eq!(
            message(&body),
            expected,
            "case {case:?}: expected the resource's own validation {expected:?}, got {:?}",
            message(&body)
        );
        let stated = message(&body);
        assert!(
            !stated.contains("MOVE Operation") && !stated.contains("noSuchPath"),
            "case {case:?}: expected no patch-reader sentence, got {stated:?}"
        );
        // Nothing of the document applied: the resource is exactly as it was, the later
        // operations included.
        let after = emulator.properties(LOG_GROUP, &identifier).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused document must change nothing, got {after:?}"
        );
    }
}

#[tokio::test]
async fn such_a_move_applies_where_the_model_it_leaves_is_one_the_type_admits() {
    let emulator = Emulator::with_cloudwatch_logs();
    let identifier = emulator
        .provision(
            LOG_GROUP,
            &json!({
                "LogGroupName": "absent-source-move-applied",
                "Tags": tags(),
                "RetentionInDays": 7,
            }),
        )
        .await;

    // The target is a property the type does not require, so the model the move leaves behind
    // is one the type admits and the document applies — the later operations included.
    let (status, body) = emulator
        .update(
            LOG_GROUP,
            &identifier,
            &json!([
                { "op": "move", "from": "/NoSuchProperty", "path": "/RetentionInDays" },
                { "op": "add", "path": "/Tags/-", "value": { "Key": "cost", "Value": "ops" } },
            ]),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "expected the document to be accepted, got {status} with body {body:?}"
    );
    let settled = emulator
        .terminal(&text(&progress(&body), "RequestToken"))
        .await;
    assert_eq!(
        text(&settled, "OperationStatus"),
        STATUS_SUCCESS,
        "expected the document to apply, got {settled:?}"
    );
    let after = emulator.properties(LOG_GROUP, &identifier).await;
    assert_eq!(
        after["Tags"],
        json!([
            { "Key": "cost", "Value": "ops" },
            { "Key": "owner", "Value": "platform" },
            { "Key": "team", "Value": "orders" },
        ]),
        "expected the operation after the move to have applied, got {after:?}"
    );

    // The control: a move whose source the model DOES carry moves the value, so what the rows
    // above show is the absent source rather than a move this service will not apply.
    let (status, body) = emulator
        .update(
            LOG_GROUP,
            &identifier,
            &json!([{ "op": "move", "from": "/Tags/0/Value", "path": "/Tags/0/Key" }]),
            None,
        )
        .await;
    assert_eq!(
        status, 400,
        "case \"a move whose source the model carries\": expected the tag left without a Value \
         to be refused, got {status} with body {body:?}"
    );
    assert_eq!(
        message(&body),
        tag_member_refusal("Value"),
        "case \"a move whose source the model carries\": expected the resource's own validation, \
         got {:?}",
        message(&body)
    );
}
