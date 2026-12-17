// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `DeleteBudget`.
//!
//! RULE: a delete REMOVES the budget from the farm it was created under, so every later
//! answer about that id is the answer a store holding nothing gives — `GetBudget` answers the
//! modeled 404 `ResourceNotFoundException` (`smithy_query(query="operation",
//! operation="DeleteBudget,GetBudget")` declares it for both, with `message`, `resourceId` and
//! `resourceType` all `@required`), `ListBudgets` no longer enumerates it, its ARN addresses
//! no resource for the tagging calls, and a delete naming a budget the emulator does not hold
//! — one never created, or one an earlier delete removed — is refused with that same 404
//! rather than answered as a success. Whatever the budget held — actions, a status it was
//! moved to, tags — is removed with it, and nothing else is: another budget of the same farm,
//! and a budget of another farm, are untouched.
//!
//! The kind the refusal names: a budget is one of the kinds this service does NOT name after
//! its URI segment — the recorded refusal reports [`RESOURCE_TYPE_BUDGET`], the API's own name
//! for the resource, where the segment spells `budgets` and the budget's ARN spells `budget`.
//! The sentence around that token is the one every refusal of this service words
//! (`crate::resource_not_found_wording::not_found_message`).
//!
//! The harness (`Emulator`) and the tagging helpers are the ones the other suites drive the
//! service with, so every call goes through routing, deserialization, constraint validation,
//! the handler and serialization, exactly as the router does in production.

use serde_json::{json, Value};

use crate::farm_queue_job::{absent_id, error_code, id_of, string_at, Emulator};
use crate::resource_not_found_wording::not_found_message;
use crate::resource_tags::{deadline_arn, list_tags};

/// The `resourceType` a refusal of this service reports for a budget.
///
/// `pub(crate)` so the suites that span every kind this service refuses name the budget's
/// token from the one place rather than spelling it out again.
pub(crate) const RESOURCE_TYPE_BUDGET: &str = "Budget";

/// Collection path of the budget resource, from
/// `smithy_query(query="operation", operation="CreateBudget,ListBudgets")`.
fn budgets_path(farm_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/budgets")
}

/// Single-budget path, from `smithy_query(query="operation", operation="GetBudget,DeleteBudget")`.
fn budget_path(farm_id: &str, budget_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/budgets/{budget_id}")
}

/// One budget action as a request carries it: a legal `BudgetActionType`
/// (`smithy_query(query="shape", shape="BudgetActionType")`) at `threshold`, with a
/// description only where the case names one.
fn action(kind: &str, threshold: f64, description: Option<&str>) -> Value {
    let mut action = json!({"type": kind, "thresholdPercentage": threshold});
    if let Some(description) = description {
        action["description"] = json!(description);
    }
    action
}

/// A `CreateBudget` body carrying `actions` and `tags`, with every other member the model
/// requires.
fn create_body(display_name: &str, queue_id: &str, actions: Value, tags: Value) -> Value {
    json!({
        "displayName": display_name,
        "description": "a budget that is deleted",
        "usageTrackingResource": {"queueId": queue_id},
        "approximateDollarLimit": 40.0,
        "actions": actions,
        "schedule": {"fixed": {
            "startTime": "2026-12-17T00:00:00Z",
            "endTime": "2027-01-16T00:00:00Z",
        }},
        "tags": tags,
    })
}

/// Create a budget under `farm_id` tracking `queue_id`, failing the test unless the create was
/// accepted, and answer its minted id.
async fn create_budget(
    emulator: &Emulator,
    case: &str,
    farm_id: &str,
    queue_id: &str,
    actions: Value,
    tags: Value,
) -> String {
    let (status, body) = emulator
        .post(
            &budgets_path(farm_id),
            create_body(case, queue_id, actions, tags),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateBudget to answer 200, got {status} with {body}"
    );
    id_of(&body, "budgetId")
}

/// `DELETE /2023-10-12/farms/{farmId}/budgets/{budgetId}`, the request
/// `smithy_query(query="operation", operation="DeleteBudget")` lays out.
async fn delete_budget(emulator: &Emulator, farm_id: &str, budget_id: &str) -> (u16, Value) {
    emulator
        .call("DELETE", &budget_path(farm_id, budget_id), None, None)
        .await
}

/// The ids `ListBudgets` reports for `farm_id`.
async fn listed_budget_ids(emulator: &Emulator, farm_id: &str) -> Vec<String> {
    let (status, body) = emulator.get(&budgets_path(farm_id)).await;
    assert_eq!(
        status, 200,
        "ListBudgets: expected 200, got {status} with {body}"
    );
    body.get("budgets")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected a budgets array in {body}"))
        .iter()
        .map(|summary| string_at(summary, "budgetId"))
        .collect()
}

/// Assert `body` is the modeled 404 naming the resource `resource_type`/`resource_id`.
fn assert_not_found(case: &str, what: &str, status: u16, body: &Value, resource_id: &str) {
    assert_eq!(
        status, 404,
        "case {case:?}: expected {what} to answer 404, got {status} with {body}"
    );
    assert_eq!(
        (
            error_code(body),
            string_at(body, "resourceType"),
            string_at(body, "resourceId"),
            string_at(body, "message"),
        ),
        (
            "ResourceNotFoundException".to_string(),
            RESOURCE_TYPE_BUDGET.to_string(),
            resource_id.to_string(),
            not_found_message(RESOURCE_TYPE_BUDGET, resource_id),
        ),
        "case {case:?}: expected {what} to name the budget that is not held, got {body}"
    );
}

/// The two action types these tests send, as `BudgetActionType` spells them.
const COMPLETE: &str = "STOP_SCHEDULING_AND_COMPLETE_TASKS";
const CANCEL: &str = "STOP_SCHEDULING_AND_CANCEL_TASKS";

/// RULE: the delete removes the budget, so the read, the listing and a repeat of the delete
/// all answer from a store that no longer holds it.
///
/// The rows differ along what the budget HELD, which is what the rule generalises over: how
/// many actions (none, one, the pair whose descriptions differ, and the modeled maximum of
/// ten — `ResponseBudgetActionList, len 0..10`), whether it carries tags, and whether it was
/// moved to the other `BudgetStatus` before the delete.
#[tokio::test]
async fn deleting_a_budget_removes_it_from_every_read() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Deleting budget farm").await;
    let queue_id = emulator.queue(&farm_id, "Deleting budget queue").await;

    let ten_actions: Vec<Value> = (0..10)
        .map(|index| action(COMPLETE, f64::from(index) * 10.0 + 5.0, None))
        .collect();

    // case, the actions the create names, the tags it names, the status it is moved to first.
    let cases: Vec<(&str, Value, Value, Option<&str>)> = vec![
        ("no actions at all", json!([]), json!({}), None),
        (
            "one action carrying a description",
            json!([action(COMPLETE, 80.0, Some("finish running work"))]),
            json!({}),
            None,
        ),
        (
            "two actions, one of them stored without a description",
            json!([
                action(COMPLETE, 80.0, Some("finish running work")),
                action(CANCEL, 100.0, None),
            ]),
            json!({}),
            None,
        ),
        (
            "the modeled maximum of actions",
            json!(ten_actions),
            json!({}),
            None,
        ),
        (
            "a budget carrying tags",
            json!([action(CANCEL, 100.0, None)]),
            json!({"team": "lighting", "cost-centre": "42"}),
            None,
        ),
        (
            "a budget moved to INACTIVE before the delete",
            json!([action(COMPLETE, 50.0, Some("pause"))]),
            json!({}),
            Some("INACTIVE"),
        ),
    ];

    for (case, actions, tags, moved_to) in &cases {
        let budget_id = create_budget(
            &emulator,
            case,
            &farm_id,
            &queue_id,
            actions.clone(),
            tags.clone(),
        )
        .await;
        let path = budget_path(&farm_id, &budget_id);

        if let Some(status) = moved_to {
            let (code, body) = emulator
                .call("PATCH", &path, Some(json!({"status": status})), None)
                .await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected UpdateBudget to answer 200, got {code} with {body}"
            );
        }

        let (status, read) = emulator.get(&path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the created budget to read back, got {status} with {read}"
        );
        assert!(
            listed_budget_ids(&emulator, &farm_id)
                .await
                .contains(&budget_id),
            "case {case:?}: expected ListBudgets to carry {budget_id} before the delete"
        );

        let (status, body) = delete_budget(&emulator, &farm_id, &budget_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteBudget to answer 200, got {status} with {body}"
        );
        assert!(
            body.is_null() || body.as_object().is_some_and(|members| members.is_empty()),
            "case {case:?}: expected an empty DeleteBudget response, got {body}"
        );

        let (status, read) = emulator.get(&path).await;
        assert_not_found(case, "GetBudget after the delete", status, &read, &budget_id);
        // A second read answers exactly the same thing: the delete did not leave the budget
        // half-removed.
        let (status, again) = emulator.get(&path).await;
        assert_eq!(
            (status, again),
            (404, read),
            "case {case:?}: a second read of the deleted budget answered differently"
        );

        assert!(
            !listed_budget_ids(&emulator, &farm_id)
                .await
                .contains(&budget_id),
            "case {case:?}: expected ListBudgets to have dropped {budget_id}"
        );

        // The operation models `ResourceNotFoundException`, so the repeat of the delete is
        // refused with the same 404 the read answers.
        let (status, body) = delete_budget(&emulator, &farm_id, &budget_id).await;
        assert_not_found(case, "a repeated DeleteBudget", status, &body, &budget_id);
    }

    assert!(
        listed_budget_ids(&emulator, &farm_id).await.is_empty(),
        "expected the farm to hold no budget once every one of them was deleted"
    );
}

/// RULE, the other half: the delete removes THAT budget and nothing else — a farm's other
/// budgets and another farm's budgets are reachable exactly as before, and a budget is not
/// deletable through a farm it does not belong to.
#[tokio::test]
async fn deleting_one_budget_leaves_every_other_budget_alone() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Shared budget farm").await;
    let queue_id = emulator.queue(&farm_id, "Shared budget queue").await;
    let other_farm = emulator.farm("Other budget farm").await;
    let other_queue = emulator.queue(&other_farm, "Other budget queue").await;

    let mut ids: Vec<String> = Vec::new();
    for index in 0..3 {
        ids.push(
            create_budget(
                &emulator,
                &format!("budget {index}"),
                &farm_id,
                &queue_id,
                json!([action(COMPLETE, 70.0 + f64::from(index), None)]),
                json!({}),
            )
            .await,
        );
    }
    let elsewhere = create_budget(
        &emulator,
        "a budget of another farm",
        &other_farm,
        &other_queue,
        json!([action(CANCEL, 100.0, None)]),
        json!({}),
    )
    .await;

    // A budget is reached only through its own farm, so the other farm's path addresses none
    // of these: the delete is refused and removes nothing.
    let (status, body) = delete_budget(&emulator, &other_farm, &ids[1]).await;
    assert_not_found(
        "a budget addressed through another farm",
        "DeleteBudget",
        status,
        &body,
        &ids[1],
    );

    let (status, body) = delete_budget(&emulator, &farm_id, &ids[1]).await;
    assert_eq!(
        status, 200,
        "expected DeleteBudget to answer 200, got {status} with {body}"
    );

    let listed = listed_budget_ids(&emulator, &farm_id).await;
    for (index, id) in ids.iter().enumerate() {
        let expected_present = index != 1;
        assert_eq!(
            listed.contains(id),
            expected_present,
            "case {index}: expected the budget {id} to be {} the listing, got {listed:?}",
            if expected_present { "in" } else { "gone from" }
        );
        let (status, read) = emulator.get(&budget_path(&farm_id, id)).await;
        assert_eq!(
            status,
            if expected_present { 200 } else { 404 },
            "case {index}: GetBudget answered {status} with {read}"
        );
    }

    let (status, read) = emulator.get(&budget_path(&other_farm, &elsewhere)).await;
    assert_eq!(
        status, 200,
        "expected another farm's budget to be untouched, got {status} with {read}"
    );
}

/// RULE, at each level the path names: a delete that names a budget or a farm this emulator
/// does not hold removes nothing and is refused by the level that is missing.
#[tokio::test]
async fn deleting_a_budget_this_emulator_does_not_hold_is_refused() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Refusing budget farm").await;
    let queue_id = emulator.queue(&farm_id, "Refusing budget queue").await;
    let kept = create_budget(
        &emulator,
        "kept",
        &farm_id,
        &queue_id,
        json!([action(COMPLETE, 90.0, Some("kept"))]),
        json!({}),
    )
    .await;

    // Well-formed ids for the modeled `^farm-[0-9a-f]{32}$` / `^budget-[0-9a-f]{32}$` label
    // patterns, so the boundary validator passes the request and the handler decides.
    let absent_farm = absent_id("farm", &format!("{:032x}", 0x21));
    let absent_budget = absent_id("budget", &format!("{:032x}", 0x22));

    // case, the farm the delete names, the budget it names, the kind and id it must report.
    let cases: Vec<(&str, &str, &str, &str, &str)> = vec![
        (
            "an unheld budget under a held farm",
            &farm_id,
            &absent_budget,
            RESOURCE_TYPE_BUDGET,
            &absent_budget,
        ),
        (
            "a held budget under an unheld farm",
            &absent_farm,
            &kept,
            "farm",
            &absent_farm,
        ),
        (
            "both levels unheld",
            &absent_farm,
            &absent_budget,
            "farm",
            &absent_farm,
        ),
    ];

    for (case, farm, budget, resource_type, resource_id) in &cases {
        let (status, body) = delete_budget(&emulator, farm, budget).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected DeleteBudget to answer 404, got {status} with {body}"
        );
        assert_eq!(
            (
                error_code(&body),
                string_at(&body, "resourceType"),
                string_at(&body, "resourceId"),
                string_at(&body, "message"),
            ),
            (
                "ResourceNotFoundException".to_string(),
                (*resource_type).to_string(),
                (*resource_id).to_string(),
                not_found_message(resource_type, resource_id),
            ),
            "case {case:?}: expected the 404 to name the level that is missing, got {body}"
        );

        let (status, read) = emulator.get(&budget_path(&farm_id, &kept)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the held budget to be untouched, got {status} with {read}"
        );
    }
}

/// RULE, through the tagging plane: the budget's record carries its tags, so the delete takes
/// them with it and the ARN that addressed the budget addresses no resource afterwards.
#[tokio::test]
async fn a_deleted_budgets_arn_addresses_nothing() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Tagged budget farm").await;
    let queue_id = emulator.queue(&farm_id, "Tagged budget queue").await;
    let budget_id = create_budget(
        &emulator,
        "tagged",
        &farm_id,
        &queue_id,
        json!([action(CANCEL, 100.0, None)]),
        json!({"team": "lighting"}),
    )
    .await;
    // The ARN spells the budget with the segment its path spells, which the delete does not
    // change — only whether anything answers for it.
    let arn = deadline_arn(&format!("farm/{farm_id}/budget/{budget_id}"));

    let (status, body) = list_tags(&emulator, &arn).await;
    assert_eq!(
        status, 200,
        "expected the tags of the created budget to be readable, got {status} with {body}"
    );

    let (status, body) = delete_budget(&emulator, &farm_id, &budget_id).await;
    assert_eq!(
        status, 200,
        "expected DeleteBudget to answer 200, got {status} with {body}"
    );

    let (status, body) = list_tags(&emulator, &arn).await;
    assert_not_found(
        "the deleted budget's ARN",
        "ListTagsForResource",
        status,
        &body,
        &budget_id,
    );
}
