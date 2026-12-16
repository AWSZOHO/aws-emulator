// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the budget-schedule rule: a documented value rule of this
//! service that no modelled constraint expresses, and that therefore belongs to the handlers.
//!
//! The rule under test: a budget's schedule must start before it ends; a window that does not
//! is refused HTTP 400 `ValidationException` with `reason` `FIELD_VALIDATION_FAILED` and the
//! fixed sentence `Budget schedule must start before it ends`, and the budget is left exactly
//! as it was.
//!
//! The rows span the bound rather than one request: a window of a month and of a single
//! second, the two instants EQUAL (the bound itself, which is no window at all), and inverted
//! by a second and by a year — each on both `CreateBudget` and `UpdateBudget`.
//!
//! The other value rule of the limit slice — what an `amountRequirementName` may be — is
//! pinned by `amount_requirement_name_rule`.

use serde_json::{json, Value};

use crate::farm_queue_job::{error_code, string_at, Emulator};

/// The one sentence a budget window that does not start before it ends is refused with:
/// wholly fixed text, with neither instant in it.
const INVERTED_SCHEDULE_SENTENCE: &str = "Budget schedule must start before it ends";

/// The `reason` the modelled `ValidationException` carries for a value a documented rule of
/// this service refuses (`smithy_query(query="shape", shape="ValidationExceptionReason")`).
const FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";

/// Hold one answer to being the modelled field-validation refusal carrying `sentence`.
fn assert_field_refusal(case: &str, status: u16, body: &Value, sentence: &str) {
    assert_eq!(
        (
            status,
            error_code(body),
            string_at(body, "message"),
            string_at(body, "reason"),
        ),
        (
            400,
            "ValidationException".to_string(),
            sentence.to_string(),
            FIELD_VALIDATION_FAILED.to_string(),
        ),
        "case {case:?}: expected the modelled field-validation refusal stating {sentence:?}, \
         got {status} with {body}"
    );
}

#[tokio::test]
async fn a_budget_schedule_that_does_not_start_before_it_ends_is_refused() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("budget windows").await;
    let queue_id = emulator.queue(&farm_id, "budget windows").await;
    let budgets_path = format!("/2023-10-12/farms/{farm_id}/budgets");

    let schedule = |start: &str, end: &str| json!({"fixed": {"startTime": start, "endTime": end}});
    let create_body = |schedule: Value| {
        json!({
            "displayName": "a budget",
            "description": "a budget",
            "usageTrackingResource": {"queueId": &queue_id},
            "approximateDollarLimit": 10.0,
            "actions": [],
            "schedule": schedule,
        })
    };

    // (case, startTime, endTime, whether the rule admits the window). The rows walk the bound
    // itself: a window of a whole month, one of a single second, the two instants EQUAL (the
    // bound, which is no window at all), inverted by a second, and inverted by a year.
    let rows: [(&str, &str, &str, bool); 5] = [
        (
            "a month-long window",
            "2026-01-01T00:00:00Z",
            "2026-02-01T00:00:00Z",
            true,
        ),
        (
            "a window of a single second",
            "2026-01-01T00:00:00Z",
            "2026-01-01T00:00:01Z",
            true,
        ),
        (
            "the two instants equal",
            "2026-01-01T00:00:00Z",
            "2026-01-01T00:00:00Z",
            false,
        ),
        (
            "inverted by a second",
            "2026-01-01T00:00:01Z",
            "2026-01-01T00:00:00Z",
            false,
        ),
        (
            "inverted by a year",
            "2027-01-01T00:00:00Z",
            "2026-01-01T00:00:00Z",
            false,
        ),
    ];

    // A budget whose stored schedule every refused update must leave untouched.
    let held_start = "2030-01-01T00:00:00Z";
    let held_end = "2030-02-01T00:00:00Z";
    let (status, created) = emulator
        .post(&budgets_path, create_body(schedule(held_start, held_end)))
        .await;
    assert_eq!(
        status, 200,
        "the held budget: expected CreateBudget to answer 200, got {status} with {created}"
    );
    let budget_id = string_at(&created, "budgetId");
    let budget_path = format!("{budgets_path}/{budget_id}");

    for (case, start, end, admitted) in rows {
        // The create.
        let (status, answered) = emulator
            .post(&budgets_path, create_body(schedule(start, end)))
            .await;
        if admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected CreateBudget to answer 200, got {status} with {answered}"
            );
        } else {
            assert_field_refusal(case, status, &answered, INVERTED_SCHEDULE_SENTENCE);
        }

        // The same rule on the update, which must leave the stored budget alone when it
        // refuses.
        let (status, answered) = emulator
            .call(
                "PATCH",
                &budget_path,
                Some(json!({"schedule": schedule(start, end)})),
                None,
            )
            .await;
        if admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected UpdateBudget to answer 200, got {status} with {answered}"
            );
            // Put the held window back, so the next refused row is measured against it.
            let (status, restored) = emulator
                .call(
                    "PATCH",
                    &budget_path,
                    Some(json!({"schedule": schedule(held_start, held_end)})),
                    None,
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the window to be restorable, got {status} with \
                 {restored}"
            );
            continue;
        }
        assert_field_refusal(case, status, &answered, INVERTED_SCHEDULE_SENTENCE);

        let (status, read) = emulator.get(&budget_path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetBudget to answer 200, got {status} with {read}"
        );
        let fixed = read
            .get("schedule")
            .and_then(|schedule| schedule.get("fixed"))
            .unwrap_or_else(|| panic!("case {case:?}: expected schedule.fixed in {read}"));
        // The window the service ANSWERS for those two instants: every date-time this service
        // writes is at millisecond resolution with the fractional-second component left off an
        // instant that falls on the second (`crate::date_time_wire_form` owns that rule).
        assert_eq!(
            (string_at(fixed, "startTime"), string_at(fixed, "endTime")),
            (
                "2030-01-01T00:00:00Z".to_string(),
                "2030-02-01T00:00:00Z".to_string()
            ),
            "case {case:?}: expected the refused update to leave the window it held, got {read}"
        );
    }
}
