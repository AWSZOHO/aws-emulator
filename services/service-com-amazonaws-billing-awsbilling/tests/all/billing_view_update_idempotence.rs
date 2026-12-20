// SPDX-License-Identifier: CC0-1.0

//! `UpdateBillingView` is `@idempotent`: a request that leaves every stored
//! member holding exactly what it already held performs no further action.
//!
//! One rule: `updatedAt` records when the view was last updated, so it moves
//! only when a member the request carries actually MOVES the stored value. A
//! request carrying no optional member at all, or carrying the very values the
//! record already holds — a retry of an update that already landed, or a
//! read-modify-write that resubmits what it just read — leaves the record, and
//! so every instant a later reader sees on it, exactly where it stood. That is
//! the rule `AssociateSourceViews` and `DisassociateSourceViews`, the sibling
//! `@idempotent` writers of the same record, already follow for the same pair of
//! instants.
//!
//! The rows span what the rule generalises over: which of the three optional
//! members the request carries (`name`, `description`, `dataFilterExpression`),
//! how many of them it carries at once, whether the stored value was absent or
//! present, and whether the value sent equals the stored one (including a filter
//! whose value list is merely reordered, which IS a change — see
//! `state::same_data_filter_expression`). Each row also pins the response's own
//! `updatedAt` against the one a later `GetBillingView` reports.
//!
//! The harness (`call`, `emulator`, …) is the one `billing_views.rs` owns.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::billing_views::{call, emulator, ACCOUNT_ID, PRIMARY_ARN};

/// One step of a row: the members an `UpdateBillingView` carries beside the ARN,
/// and whether those members move a stored value — the only thing that stamps
/// `updatedAt` — and whether they move the view's DEFINITION, which is the only
/// thing that stamps `viewDefinitionLastUpdatedAt`.
struct Step {
    case: &'static str,
    members: Value,
    moves_record: bool,
    moves_definition: bool,
}

fn step(case: &'static str, members: Value, moves_record: bool, moves_definition: bool) -> Step {
    Step {
        case,
        members,
        moves_record,
        moves_definition,
    }
}

/// A `LINKED_ACCOUNT` dimension filter — the one `Dimension` value this surface
/// accepts (`ops::types::DIMENSION_VALUES`).
fn dimension_filter(accounts: &[&str]) -> Value {
    json!({ "dimensions": { "key": "LINKED_ACCOUNT", "values": accounts } })
}

/// One row: what the view is created with, then the updates it receives.
struct Row {
    case: &'static str,
    description: Option<&'static str>,
    created_filter: Option<Value>,
    steps: Vec<Step>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "created with a description and no filter",
            description: Some("first view"),
            created_filter: None,
            steps: vec![
                // Nothing to apply at all.
                step("no optional member", json!({}), false, false),
                // Every member re-sent as the create stored it.
                step("the stored name re-sent", json!({ "name": "idem-view" }), false, false),
                step(
                    "the stored description re-sent",
                    json!({ "description": "first view" }),
                    false,
                    false,
                ),
                step(
                    "both stored strings re-sent",
                    json!({ "name": "idem-view", "description": "first view" }),
                    false,
                    false,
                ),
                // A real rename moves the record but not its definition.
                step("a new name", json!({ "name": "renamed" }), true, false),
                step("that name re-sent", json!({ "name": "renamed" }), false, false),
                // A description emptied is a different stored value.
                step("the description emptied", json!({ "description": "" }), true, false),
                step("the empty description re-sent", json!({ "description": "" }), false, false),
                // The first filter a view without one receives is a definition
                // change; re-sending it is not.
                step(
                    "a first filter",
                    json!({ "dataFilterExpression": dimension_filter(&[ACCOUNT_ID]) }),
                    true,
                    true,
                ),
                step(
                    "that filter re-sent",
                    json!({ "dataFilterExpression": dimension_filter(&[ACCOUNT_ID]) }),
                    false,
                    false,
                ),
                // One changing member beside two re-sent unchanged still moves
                // the record.
                step(
                    "a new name beside the stored description and filter",
                    json!({
                        "name": "renamed again",
                        "description": "",
                        "dataFilterExpression": dimension_filter(&[ACCOUNT_ID]),
                    }),
                    true,
                    false,
                ),
                step(
                    "a widened filter beside the stored name and description",
                    json!({
                        "name": "renamed again",
                        "description": "",
                        "dataFilterExpression": dimension_filter(&[ACCOUNT_ID, "111122223333"]),
                    }),
                    true,
                    true,
                ),
                step(
                    "all three re-sent as stored",
                    json!({
                        "name": "renamed again",
                        "description": "",
                        "dataFilterExpression": dimension_filter(&[ACCOUNT_ID, "111122223333"]),
                    }),
                    false,
                    false,
                ),
            ],
        },
        Row {
            case: "created with a filter and no description",
            description: None,
            created_filter: Some(dimension_filter(&[ACCOUNT_ID, "111122223333"])),
            steps: vec![
                // The very first update re-sends what the create stored, so a
                // view no update has ever moved still reports NO `updatedAt`.
                step(
                    "the created filter re-sent before any real update",
                    json!({ "dataFilterExpression": dimension_filter(&[ACCOUNT_ID, "111122223333"]) }),
                    false,
                    false,
                ),
                step("no optional member", json!({}), false, false),
                step("the stored name re-sent", json!({ "name": "idem-view" }), false, false),
                // A stored expression is handed back as stored, so reordering
                // its values changes what every later read reports.
                step(
                    "the same filter values reordered",
                    json!({ "dataFilterExpression": dimension_filter(&["111122223333", ACCOUNT_ID]) }),
                    true,
                    true,
                ),
                step(
                    "the reordered filter re-sent",
                    json!({ "dataFilterExpression": dimension_filter(&["111122223333", ACCOUNT_ID]) }),
                    false,
                    false,
                ),
                // A description where none was stored is a change, even though
                // the member itself is merely optional.
                step(
                    "a first description",
                    json!({ "description": "now described" }),
                    true,
                    false,
                ),
                step(
                    "that description re-sent",
                    json!({ "description": "now described" }),
                    false,
                    false,
                ),
                // A different KIND of filter is a definition change.
                step(
                    "a tag filter replacing the dimension filter",
                    json!({ "dataFilterExpression": { "tags": { "key": "team", "values": ["finance"] } } }),
                    true,
                    true,
                ),
                step(
                    "that tag filter re-sent",
                    json!({ "dataFilterExpression": { "tags": { "key": "team", "values": ["finance"] } } }),
                    false,
                    false,
                ),
            ],
        },
    ]
}

/// The projection `GetBillingView` reports for `arn`.
async fn view_of(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let (status, got) = call(router, "GetBillingView", &json!({ "arn": arn })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetBillingView to answer 200 for {arn}, got {status} {got:?}"
    );
    got["billingView"].clone()
}

#[tokio::test]
async fn an_update_that_changes_nothing_leaves_the_record_untouched() {
    let router = emulator();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let mut create = json!({
            "name": "idem-view",
            "sourceViews": [PRIMARY_ARN],
            "clientToken": format!("idem-{index}"),
        });
        if let Some(description) = row.description {
            create["description"] = json!(description);
        }
        if let Some(expression) = &row.created_filter {
            create["dataFilterExpression"] = expression.clone();
        }
        let (status, created) = call(&router, "CreateBillingView", &create).await;
        assert_eq!(status, 200, "case {case:?}: create failed: {created:?}");
        let arn = created["arn"].as_str().unwrap_or_default().to_string();

        // A create records neither instant, so every row starts from two absent
        // ones: an update that changes nothing must leave them absent.
        let view = view_of(&router, case, &arn).await;
        assert!(
            view["updatedAt"].is_null() && view["viewDefinitionLastUpdatedAt"].is_null(),
            "case {case:?}: a created view carries neither instant, got {:?} and {:?}",
            view["updatedAt"],
            view["viewDefinitionLastUpdatedAt"]
        );
        let mut expected_updated_at = Value::Null;
        let mut expected_definition_at = Value::Null;

        for step in row.steps {
            let step_case = format!("{case} / {}", step.case);
            let mut request = step.members.clone();
            request["arn"] = json!(arn);
            let (status, answered) = call(&router, "UpdateBillingView", &request).await;
            assert_eq!(
                status, 200,
                "case {step_case:?}: expected UpdateBillingView to answer 200, got {status} {answered:?}"
            );

            let stored = view_of(&router, &step_case, &arn).await;
            let updated_at = stored["updatedAt"].clone();
            let definition_at = stored["viewDefinitionLastUpdatedAt"].clone();

            if step.moves_record {
                assert!(
                    updated_at.is_number(),
                    "case {step_case:?}: a request that changed the view stamps updatedAt, got {updated_at:?}"
                );
                assert_ne!(
                    updated_at, expected_updated_at,
                    "case {step_case:?}: a request that changed the view moves updatedAt off {expected_updated_at:?}, got {updated_at:?}"
                );
                expected_updated_at = updated_at.clone();
            } else {
                assert_eq!(
                    updated_at, expected_updated_at,
                    "case {step_case:?}: a request that changed no stored member leaves updatedAt at {expected_updated_at:?}, got {updated_at:?}"
                );
            }

            if step.moves_definition {
                assert!(
                    definition_at.is_number(),
                    "case {step_case:?}: a changed definition stamps viewDefinitionLastUpdatedAt, got {definition_at:?}"
                );
                assert_ne!(
                    definition_at, expected_definition_at,
                    "case {step_case:?}: a changed definition moves viewDefinitionLastUpdatedAt off {expected_definition_at:?}, got {definition_at:?}"
                );
                expected_definition_at = definition_at.clone();
            } else {
                assert_eq!(
                    definition_at, expected_definition_at,
                    "case {step_case:?}: an unchanged definition leaves viewDefinitionLastUpdatedAt at {expected_definition_at:?}, got {definition_at:?}"
                );
            }

            // The instant the operation answered with is the one the record now
            // carries, so a no-op answers the instant of the call that last
            // really changed something.
            assert_eq!(
                answered["updatedAt"], expected_updated_at,
                "case {step_case:?}: the answered updatedAt is the stored one {expected_updated_at:?}, got {:?}",
                answered["updatedAt"]
            );
            assert_eq!(
                answered["arn"].as_str(),
                Some(arn.as_str()),
                "case {step_case:?}: expected the edited view's ARN, got {:?}",
                answered["arn"]
            );
            // An update never moves the instant the view came into existence.
            assert_eq!(
                stored["createdAt"], created["createdAt"],
                "case {step_case:?}: an update must not move createdAt, got {:?}",
                stored["createdAt"]
            );
        }
    }
}
