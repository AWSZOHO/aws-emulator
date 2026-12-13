// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHICH limit an `UpdateLimit` call reaches, and for what a
//! refused one leaves stored.
//!
//! The rules under test:
//!
//! * a limit is addressed only through its own farm, so a patch naming a farm or a limit this
//!   emulator does not hold is HTTP 404 `ResourceNotFoundException` naming the level that is
//!   missing — the farm before the limit, because the limit is reached through it;
//! * `maxCount` must not be 0 and stays inside the modeled range, so each value a limit may
//!   not carry is HTTP 400 `ValidationException`;
//! * a refused patch applies NOTHING: every member the limit held keeps its value and the
//!   limit still reports no update, whether the refusal was for the address or for a value.
//!
//! `update_persists_and_stamps` owns what an ACCEPTED patch stores; the accepted call here is
//! only what proves the addressed limit was patchable all along.
//!
//! The harness (`Emulator`) is the one every other suite in this target drives the service
//! with, so these tests go through routing, deserialization, constraint validation, the
//! handler and serialization, exactly as the router does in production.

use serde_json::{json, Value};

use crate::farm_queue_job::{
    absent_id, assert_update_recorded, caller, error_code, string_at, Emulator,
};
use crate::limit::{create_limit, limit_path};

/// Modeled `@range` bounds of `MaxCount`, the target of a limit's `maxCount`
/// (`range -1..2147483647`), from `smithy_query(query="shape", shape="MaxCount")`, and the
/// one value inside that range a limit may not carry ("The maxCount must not be 0",
/// `smithy_query(query="doc", shape="UpdateLimitRequest", member="maxCount")`).
const MIN_MAX_COUNT: i64 = -1;
const MAX_MAX_COUNT: i64 = 2_147_483_647;
const FORBIDDEN_MAX_COUNT: i64 = 0;

/// The `CreateLimit` body every row's limit starts from, and the member values a refused
/// patch must leave in place.
fn created() -> Value {
    json!({
        "displayName": "Floating licenses",
        "description": "floating licenses",
        "amountRequirementName": "amount.maya",
        "maxCount": 5,
    })
}

/// Assert that `limit` still holds what [`created`] stored and reports no update.
fn assert_untouched(case: &str, limit: &Value) {
    for member in ["displayName", "description", "amountRequirementName", "maxCount"] {
        assert_eq!(
            limit.get(member).cloned(),
            created().get(member).cloned(),
            "case {case:?}: expected the refused patch to leave {member} as created, got \
             {limit}"
        );
    }
    assert!(
        limit.get("updatedAt").is_none() && limit.get("updatedBy").is_none(),
        "case {case:?}: expected a refused patch to record no update, got {limit}"
    );
}

#[tokio::test]
async fn update_limit_is_addressed_through_the_limits_own_farm() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Owning farm").await;
    let other_farm_id = emulator.farm("Other farm").await;
    let limit_id = create_limit(&emulator, &farm_id, created()).await;
    let absent_farm = absent_id("farm", "00000000000000000000000000000001");
    let absent_limit = absent_id("limit", "00000000000000000000000000000002");

    // The rows differ along which level of the address is not held: the limit belongs to
    // another farm, the limit is unheld under a held farm, the farm is unheld, and neither
    // is held — where the farm is the level reported, because the limit hangs off it.
    let cases: Vec<(&str, String, String, &str, String)> = vec![
        (
            "a limit of another farm",
            other_farm_id,
            limit_id.clone(),
            "limit",
            limit_id.clone(),
        ),
        (
            "an unheld limit under a held farm",
            farm_id.clone(),
            absent_limit.clone(),
            "limit",
            absent_limit.clone(),
        ),
        (
            "a held limit under an unheld farm",
            absent_farm.clone(),
            limit_id.clone(),
            "farm",
            absent_farm.clone(),
        ),
        (
            "neither level held",
            absent_farm.clone(),
            absent_limit,
            "farm",
            absent_farm,
        ),
    ];
    for (case, farm, limit, resource_type, resource_id) in &cases {
        let (status, body) = emulator
            .call(
                "PATCH",
                &limit_path(farm, limit),
                Some(json!({"displayName": "Renamed through the wrong address"})),
                None,
            )
            .await;
        assert_eq!(
            (
                status,
                error_code(&body),
                string_at(&body, "resourceType"),
                string_at(&body, "resourceId"),
            ),
            (
                404,
                "ResourceNotFoundException".to_string(),
                (*resource_type).to_string(),
                resource_id.clone(),
            ),
            "case {case:?}: expected a 404 naming the missing level, got {status} with {body}"
        );

        // Nothing of a request refused for its address is applied to the limit it named a
        // member of.
        let (status, held) = emulator.get(&limit_path(&farm_id, &limit_id)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetLimit to answer 200, got {status} with {held}"
        );
        assert_untouched(case, &held);
    }

    // The limit WAS patchable at its own address all along, so the refusals above are about
    // the address and not about the patch.
    let path = limit_path(&farm_id, &limit_id);
    let (status, body) = emulator
        .call("PATCH", &path, Some(json!({"displayName": "Renamed"})), None)
        .await;
    assert_eq!(
        status, 200,
        "the limit's own address: expected UpdateLimit to answer 200, got {status} with {body}"
    );
    let (status, patched) = emulator.get(&path).await;
    assert_eq!(
        status, 200,
        "the limit's own address: expected GetLimit to answer 200, got {status} with {patched}"
    );
    assert_eq!(
        string_at(&patched, "displayName"),
        "Renamed",
        "the limit's own address: expected the patched displayName, got {patched}"
    );
    assert_update_recorded(
        "the limit's own address",
        "the limit",
        &patched,
        &caller(),
    );
}

#[tokio::test]
async fn a_max_count_a_limit_may_not_carry_is_refused_by_an_update_and_applies_nothing() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Bounded limit farm").await;
    let limit_id = create_limit(&emulator, &farm_id, created()).await;
    let path = limit_path(&farm_id, &limit_id);

    // The rows differ along WHY the value is one a limit may not carry: the documented
    // forbidden count inside the modeled range, and one step past each published bound of
    // that range. The values AT the bounds are accepted by `update_persists_and_stamps`.
    let cases: Vec<(&str, i64)> = vec![
        ("the forbidden maxCount", FORBIDDEN_MAX_COUNT),
        ("one below the modeled minimum", MIN_MAX_COUNT - 1),
        ("one above the modeled maximum", MAX_MAX_COUNT + 1),
    ];
    for (case, max_count) in &cases {
        // The patch carries an acceptable member beside the refused one, so a refusal that
        // applied part of the request would show up as a renamed limit.
        let (status, body) = emulator
            .call(
                "PATCH",
                &path,
                Some(json!({"displayName": "Refused rename", "maxCount": max_count})),
                None,
            )
            .await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "ValidationException".to_string()),
            "case {case:?}: expected a 400 ValidationException, got {status} with {body}"
        );

        let (status, limit) = emulator.get(&path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetLimit to answer 200, got {status} with {limit}"
        );
        assert_untouched(case, &limit);
    }

    // The sentence the service states for the forbidden count names the value it was given
    // and the values it does accept.
    let (_, refused) = emulator
        .call(
            "PATCH",
            &path,
            Some(json!({"maxCount": FORBIDDEN_MAX_COUNT})),
            None,
        )
        .await;
    assert_eq!(
        refused.get("message").and_then(Value::as_str),
        Some(
            format!(
                "The maxCount {FORBIDDEN_MAX_COUNT} is not -1 or an integer between 1 and \
                 {MAX_MAX_COUNT}"
            )
            .as_str()
        ),
        "the forbidden maxCount: expected the service's own sentence for the class, got \
         {refused}"
    );
}
