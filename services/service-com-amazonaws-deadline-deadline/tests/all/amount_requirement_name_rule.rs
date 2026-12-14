// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the amount-requirement naming rule a limit's
//! `amountRequirementName` has to satisfy.
//!
//! The rule under test: a limit's `amountRequirementName` is the name a step of a job
//! template spells in the `amounts` of its host requirements, so the service accepts only a
//! name of that form — between 1 and 71 characters, the fixed `amount.` prefix followed by
//! one identifier (a letter or an underscore, then letters, digits and underscores, and no
//! second dot) — and refuses anything else with the modelled HTTP 400 `ValidationException`,
//! storing nothing. The modelled `AmountRequirementName` carries only `@length max 1024`
//! (`smithy_query(query="shape", shape="AmountRequirementName")`), so the boundary validator
//! passes every name tested here and the service is what decides them.
//!
//! The rows span the class rather than one name: each way the expression can be broken (no
//! prefix, no identifier, a second dot, a leading digit, a character outside the class, the
//! wrong case of the prefix, a non-ASCII letter), each published length bound and one past
//! it, and the forms the rule admits — read back through `GetLimit` and `ListLimits`, which
//! is where a name that cannot exist would otherwise be enumerable.

use serde_json::json;

use crate::farm_queue_job::{error_code, string_at, Emulator};

/// The length bounds the service states for an `amountRequirementName`, and the expression
/// it states, as the refusal below words them.
const MIN_LENGTH: usize = 1;
const MAX_LENGTH: usize = 71;
const PATTERN: &str = r"^amount\.[a-zA-Z_][a-zA-Z0-9_]*$";

/// The prefix the expression opens with.
const PREFIX: &str = "amount.";

/// The whole sentence the refusal states: the bounds and the expression — the rule itself,
/// with nothing read from the request in it.
fn rule_sentence() -> String {
    format!(
        "The amountRequirementName length should be between {MIN_LENGTH} and {MAX_LENGTH} and \
         should follow the pattern of \"{PATTERN}\"."
    )
}

/// A name of `length` characters that the expression admits: the prefix and an identifier of
/// whatever is left.
fn name_of_length(length: usize) -> String {
    format!("{PREFIX}{}", "r".repeat(length - PREFIX.len()))
}

/// `POST`/`GET` collection path of the limit resource, from
/// `smithy_query(query="operation", operation="CreateLimit")`.
fn limits_path(farm_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/limits")
}

/// Single-limit path, from `smithy_query(query="operation", operation="GetLimit")`.
fn limit_path(farm_id: &str, limit_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/limits/{limit_id}")
}

/// Every `amountRequirementName` `ListLimits` reports for `farm_id`.
async fn listed_names(emulator: &Emulator, farm_id: &str) -> Vec<String> {
    let (status, body) = emulator.get(&limits_path(farm_id)).await;
    assert_eq!(
        status, 200,
        "ListLimits: expected 200, got {status} with {body}"
    );
    body["limits"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a limits list in {body}"))
        .iter()
        .map(|item| string_at(item, "amountRequirementName"))
        .collect()
}

#[tokio::test]
async fn a_name_outside_the_amount_requirement_rule_is_refused() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("requirement names").await;

    let one_past_the_maximum = format!("{PREFIX}{}", "r".repeat(MAX_LENGTH + 1 - PREFIX.len()));
    let cases: Vec<(&str, String)> = vec![
        ("the empty name", String::new()),
        ("no prefix at all", "maya".to_string()),
        ("the prefix without its dot", "amount".to_string()),
        ("the prefix and nothing after it", PREFIX.to_string()),
        ("a second dot", "amount.render.seat".to_string()),
        ("a trailing dot", "amount.render.".to_string()),
        ("an identifier opening with a digit", "amount.1seat".to_string()),
        ("a hyphen in the identifier", "amount.render-seat".to_string()),
        ("a space in the identifier", "amount.render seat".to_string()),
        ("the prefix in another case", "Amount.render".to_string()),
        ("a non-ASCII letter in the identifier", "amount.rendér".to_string()),
        ("a name nested under another prefix", "limit.amount.render".to_string()),
        ("one character past the length maximum", one_past_the_maximum),
    ];

    for (case, name) in &cases {
        let (status, body) = emulator
            .post(
                &limits_path(&farm_id),
                json!({
                    "displayName": "refused",
                    "amountRequirementName": name,
                    "maxCount": 5,
                }),
            )
            .await;
        assert_eq!(
            (
                status,
                error_code(&body),
                string_at(&body, "reason"),
                string_at(&body, "message"),
            ),
            (
                400,
                "ValidationException".to_string(),
                "FIELD_VALIDATION_FAILED".to_string(),
                rule_sentence(),
            ),
            "case {case:?} ({name:?}): expected the amount-requirement refusal, got {status} \
             with {body}"
        );
        let fields: Vec<String> = body["fieldList"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a fieldList in {body}"))
            .iter()
            .map(|field| string_at(field, "name"))
            .collect();
        assert_eq!(
            fields,
            vec!["amountRequirementName".to_string()],
            "case {case:?}: expected the refused member to be named, got {body}"
        );
        assert!(
            body.get("limitId").is_none(),
            "case {case:?}: a refused create must mint no limit, got {body}"
        );
    }

    // Nothing the rule refuses was stored, so no limit of the farm is enumerable under a
    // name that cannot exist.
    assert_eq!(
        listed_names(&emulator, &farm_id).await,
        Vec::<String>::new(),
        "expected every refused create to have stored nothing"
    );
}

#[tokio::test]
async fn a_name_the_rule_admits_is_stored_and_reported() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("admitted names").await;

    let cases: Vec<(&str, String)> = vec![
        ("the shortest identifier", format!("{PREFIX}r")),
        ("an identifier opening with an underscore", format!("{PREFIX}_seat")),
        (
            "letters, digits and underscores in both cases",
            format!("{PREFIX}Render_Seat_2"),
        ),
        ("a name at the length maximum", name_of_length(MAX_LENGTH)),
        (
            "a name one character below the length maximum",
            name_of_length(MAX_LENGTH - 1),
        ),
    ];

    let mut created: Vec<(String, String)> = Vec::new();
    for (case, name) in &cases {
        let (status, body) = emulator
            .post(
                &limits_path(&farm_id),
                json!({
                    "displayName": format!("limit for {case}"),
                    "amountRequirementName": name,
                    "maxCount": 5,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?} ({name:?}): expected CreateLimit to answer 200, got {status} with \
             {body}"
        );
        let limit_id = string_at(&body, "limitId");

        // The name the create was given is the name the limit carries, read back through its
        // own front door.
        let (status, limit) = emulator.get(&limit_path(&farm_id, &limit_id)).await;
        assert_eq!(
            (status, string_at(&limit, "amountRequirementName")),
            (200, name.clone()),
            "case {case:?}: expected GetLimit to report the stored name, got {status} with \
             {limit}"
        );
        created.push((name.clone(), limit_id));
    }

    let mut listed = listed_names(&emulator, &farm_id).await;
    listed.sort();
    let mut expected: Vec<String> = created.iter().map(|(name, _)| name.clone()).collect();
    expected.sort();
    assert_eq!(
        listed, expected,
        "expected every admitted name to be enumerable, got {listed:?}"
    );
}
