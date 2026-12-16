// SPDX-License-Identifier: CC0-1.0

//! How a read of a budget reports the budget's ACTIONS.
//!
//! RULE: `GetBudget` reports a budget's actions as the escalation ladder they are — ordered by
//! `thresholdPercentage` from the highest threshold down, whatever order the calls that wrote
//! them named — and every reported action carries a `description`: the one it was stored with,
//! or the empty string for an action stored without one. `ResponseBudgetAction`
//! (`smithy_query(query="shape", shape="ResponseBudgetAction")`) declares `type` and
//! `thresholdPercentage` required and `description` optional, so the member is the one a read
//! could leave out and does not.
//!
//! The rule holds however an action reached the budget — a create's `actions` list or an
//! update's `actionsToAdd` — so the first test drives the create path over a table of action
//! lists and the second drives an update that removes and adds actions and reads the budget
//! back.
//!
//! The harness (`Emulator`) is the one the other suites drive the service with, so every call
//! goes through routing, deserialization, constraint validation, the handler and
//! serialization, exactly as the router does in production.

use serde_json::{json, Value};

use crate::farm_queue_job::{id_of, Emulator};

/// Collection path of the budget resource, from
/// `smithy_query(query="operation", operation="CreateBudget")`.
fn budgets_path(farm_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/budgets")
}

/// Single-budget path, from `smithy_query(query="operation", operation="GetBudget")`.
fn budget_path(farm_id: &str, budget_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/budgets/{budget_id}")
}

/// One budget action as a request carries it: a legal `BudgetActionType` at `threshold`, with
/// `description` written only when the case names one — which is the half of the rule that is
/// about a member a request may leave out.
fn sent_action(kind: &str, threshold: f64, description: Option<&str>) -> Value {
    let mut action = json!({"type": kind, "thresholdPercentage": threshold});
    if let Some(description) = description {
        action["description"] = json!(description);
    }
    action
}

/// A `CreateBudget` body carrying `actions`, with every other member the model requires. The
/// schedule's two instants are whole seconds, which is what a budget window usually is.
fn create_body(display_name: &str, queue_id: &str, actions: Value) -> Value {
    json!({
        "displayName": display_name,
        "description": "a budget whose actions are read back",
        "usageTrackingResource": {"queueId": queue_id},
        "approximateDollarLimit": 10.0,
        "actions": actions,
        "schedule": {"fixed": {
            "startTime": "2026-12-17T00:00:00Z",
            "endTime": "2027-01-16T00:00:00Z",
        }},
    })
}

/// Every action a budget read reports, as `(type, thresholdPercentage, description)` — with
/// the description as the member CARRIES it, so an action reported without one is told apart
/// from one reported with the empty string.
fn reported_actions(case: &str, body: &Value) -> Vec<(String, f64, Option<String>)> {
    body.get("actions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected an actions array in {body}"))
        .iter()
        .map(|action| {
            let kind = action
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: expected a type in {action}"))
                .to_string();
            let threshold = action
                .get("thresholdPercentage")
                .and_then(Value::as_f64)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a thresholdPercentage in {action}")
                });
            let description = action
                .get("description")
                .map(|value| {
                    value
                        .as_str()
                        .unwrap_or_else(|| {
                            panic!("case {case:?}: expected a string description in {action}")
                        })
                        .to_string()
                });
            (kind, threshold, description)
        })
        .collect()
}

/// A farm with one queue to track usage against.
async fn farm_with_queue(emulator: &Emulator, label: &str) -> (String, String) {
    let farm_id = emulator.farm(&format!("{label}-farm")).await;
    let queue_id = emulator.queue(&farm_id, &format!("{label}-queue")).await;
    (farm_id, queue_id)
}

/// Create a budget carrying `actions` and read it back, answering what the read reports.
async fn created_and_read(
    emulator: &Emulator,
    case: &str,
    farm_id: &str,
    queue_id: &str,
    actions: Value,
) -> Vec<(String, f64, Option<String>)> {
    let (status, body) = emulator
        .post(&budgets_path(farm_id), create_body(case, queue_id, actions))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateBudget to answer 200, got {status} with {body}"
    );
    let budget_id = id_of(&body, "budgetId");
    let (status, read) = emulator.get(&budget_path(farm_id, &budget_id)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetBudget to answer 200, got {status} with {read}"
    );
    reported_actions(case, &read)
}

/// The two action types this suite sends, as `BudgetActionType` spells them
/// (`smithy_query(query="shape", shape="BudgetActionType")`).
const COMPLETE: &str = "STOP_SCHEDULING_AND_COMPLETE_TASKS";
const CANCEL: &str = "STOP_SCHEDULING_AND_CANCEL_TASKS";

/// RULE: a read reports the budget's actions from the highest threshold down, each carrying a
/// description — the stored one, or the empty string where the create named none.
///
/// The rows differ along what the rule generalises over: how many actions the budget holds,
/// the order the create listed them in (ascending, descending, unordered), which of them
/// carried a description, and a pair of actions at the SAME threshold, whose reported order is
/// the order the create named.
#[tokio::test]
async fn a_budget_reports_its_actions_from_the_highest_threshold_down() {
    // case, the actions a create sends, the actions a read reports
    #[allow(clippy::type_complexity)]
    let rows: [(&str, Vec<Value>, Vec<(&str, f64, &str)>); 6] = [
        (
            "no actions at all",
            vec![],
            vec![],
        ),
        (
            "one action without a description",
            vec![sent_action(CANCEL, 100.0, None)],
            vec![(CANCEL, 100.0, "")],
        ),
        (
            "an ascending pair, the higher one without a description",
            vec![
                sent_action(COMPLETE, 80.0, Some("finish running work")),
                sent_action(CANCEL, 100.0, None),
            ],
            vec![
                (CANCEL, 100.0, ""),
                (COMPLETE, 80.0, "finish running work"),
            ],
        ),
        (
            "a descending pair already in the reported order",
            vec![
                sent_action(CANCEL, 100.0, Some("hard stop")),
                sent_action(COMPLETE, 25.0, None),
            ],
            vec![(CANCEL, 100.0, "hard stop"), (COMPLETE, 25.0, "")],
        ),
        (
            "four unordered thresholds spanning both bounds",
            vec![
                sent_action(COMPLETE, 50.0, Some("half")),
                sent_action(CANCEL, 0.0, None),
                sent_action(COMPLETE, 100.0, Some("all of it")),
                sent_action(CANCEL, 99.5, None),
            ],
            vec![
                (COMPLETE, 100.0, "all of it"),
                (CANCEL, 99.5, ""),
                (COMPLETE, 50.0, "half"),
                (CANCEL, 0.0, ""),
            ],
        ),
        (
            "two actions at the same threshold",
            vec![
                sent_action(COMPLETE, 75.0, Some("first")),
                sent_action(CANCEL, 75.0, None),
                sent_action(CANCEL, 90.0, None),
            ],
            vec![
                (CANCEL, 90.0, ""),
                (COMPLETE, 75.0, "first"),
                (CANCEL, 75.0, ""),
            ],
        ),
    ];

    let emulator = Emulator::new();
    let (farm_id, queue_id) = farm_with_queue(&emulator, "reported-actions").await;

    for (case, sent, expected) in rows {
        let reported =
            created_and_read(&emulator, case, &farm_id, &queue_id, Value::from(sent)).await;
        let expected: Vec<(String, f64, Option<String>)> = expected
            .into_iter()
            .map(|(kind, threshold, description)| {
                (kind.to_string(), threshold, Some(description.to_string()))
            })
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the actions reported from the highest threshold down, each \
             carrying a description, got {reported:?}"
        );
    }
}

/// RULE, on the update path: an action that reached the budget through `actionsToAdd` is
/// reported exactly like one the create named — in the ladder's order and carrying a
/// description — and an action `actionsToRemove` named is gone from the read.
#[tokio::test]
async fn an_action_added_by_an_update_is_reported_like_one_a_create_named() {
    let emulator = Emulator::new();
    let (farm_id, queue_id) = farm_with_queue(&emulator, "updated-actions").await;

    let case = "an update that removes one action and adds two";
    let (status, body) = emulator
        .post(
            &budgets_path(&farm_id),
            create_body(
                case,
                &queue_id,
                json!([
                    sent_action(COMPLETE, 80.0, Some("finish running work")),
                    sent_action(CANCEL, 100.0, None),
                ]),
            ),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateBudget to answer 200, got {status} with {body}"
    );
    let budget_id = id_of(&body, "budgetId");
    let path = budget_path(&farm_id, &budget_id);

    let (status, updated) = emulator
        .call(
            "PATCH",
            &path,
            Some(json!({
                "actionsToAdd": [
                    sent_action(CANCEL, 95.0, None),
                    sent_action(COMPLETE, 60.0, Some("wind down")),
                ],
                "actionsToRemove": [{"type": COMPLETE, "thresholdPercentage": 80.0}],
            })),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected UpdateBudget to answer 200, got {status} with {updated}"
    );

    let (status, read) = emulator.get(&path).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetBudget to answer 200, got {status} with {read}"
    );
    let reported = reported_actions(case, &read);
    let expected: Vec<(String, f64, Option<String>)> = vec![
        (CANCEL.to_string(), 100.0, Some(String::new())),
        (CANCEL.to_string(), 95.0, Some(String::new())),
        (COMPLETE.to_string(), 60.0, Some("wind down".to_string())),
    ];
    assert_eq!(
        reported, expected,
        "case {case:?}: expected the added actions in the ladder's order, each carrying a \
         description, and the removed one gone, got {reported:?}"
    );
}
