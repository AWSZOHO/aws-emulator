// SPDX-License-Identifier: CC0-1.0

//! The DIRECTION a guardrail content filter may be configured in, driven end to end over
//! the same `MultiServiceRouter` the emulator boots.
//!
//! # The rule
//!
//! A harmful category Amazon Bedrock Guardrails evaluates on PROMPTS only has no response
//! side to apply a strength on, so a content filter for such a category is configurable
//! only with the response-side strength that applies nothing — `NONE` — and a guardrail
//! write naming any other `outputStrength` for it is refused with the modelled
//! `ValidationException` at `@httpError(400)` before the guardrail is written. Every other
//! category of the enum is configurable at every strength in both directions.
//!
//! The model relates no member of `GuardrailContentFilterConfig` to another — `type`,
//! `inputStrength` and `outputStrength` are each required and each constrained only to its
//! own enum
//! (`smithy_query(query="shape",shape="GuardrailContentFilterConfig,GuardrailContentFilterType,GuardrailFilterStrength")`)
//! — so this is a service-side pre-condition, and it is a pre-condition of the guardrail
//! WRITE PATH rather than of one operation: `CreateGuardrail` and `UpdateGuardrail` both
//! carry `contentPolicyConfig` and both are held to it, with the refused call leaving
//! nothing behind.
//!
//! # What the tables below generalise over
//!
//! The rows span the two enums in full — every `GuardrailContentFilterType` against every
//! `GuardrailFilterStrength`, in each direction — so the recorded request (a prompt-attack
//! filter at `inputStrength` HIGH and `outputStrength` HIGH) is one row of twenty-four;
//! then the operation the filter is submitted through (a create, an update), where the
//! offending entry sits in `filtersConfig`, and what the refusal left behind (no new
//! guardrail, an unmoved draft).

use serde_json::{json, Value};

use crate::support::{emulator, Emulator, Reply};

/// Every value of `GuardrailContentFilterType`
/// (`smithy_query(query="shape",shape="GuardrailContentFilterType")`), written out here so
/// the table is pinned by this suite independently of the catalogue the crate publishes.
const CATEGORIES: [&str; 6] = [
    "SEXUAL",
    "VIOLENCE",
    "HATE",
    "INSULTS",
    "MISCONDUCT",
    "PROMPT_ATTACK",
];

/// Every value of `GuardrailFilterStrength`
/// (`smithy_query(query="shape",shape="GuardrailFilterStrength")`), written out here for
/// the reason [`CATEGORIES`] is.
const STRENGTHS: [&str; 4] = ["NONE", "LOW", "MEDIUM", "HIGH"];

/// The categories Guardrails evaluates on the PROMPT alone, beside the sentence Amazon
/// Bedrock refuses a response-side strength for one with — written out rather than read off
/// the crate so this suite pins the recorded text.
const PROMPT_ONLY: [(&str, &str); 1] = [(
    "PROMPT_ATTACK",
    "PROMPT ATTACK content filter strength for response must be NONE.",
)];

/// The refusal sentence for `category`, or `None` when the category is configurable in both
/// directions.
fn prompt_only_sentence(category: &str) -> Option<&'static str> {
    PROMPT_ONLY
        .iter()
        .find(|(name, _)| *name == category)
        .map(|(_, sentence)| *sentence)
}

/// A guardrail body named `name` whose content policy carries `filters`.
fn body(name: &str, filters: Value) -> Value {
    json!({
        "name": name,
        "description": "a guardrail under test",
        "blockedInputMessaging": "blocked in",
        "blockedOutputsMessaging": "blocked out",
        "contentPolicyConfig": { "filtersConfig": filters },
    })
}

/// One content filter entry.
fn filter(category: &str, input: &str, output: &str) -> Value {
    json!({
        "type": category,
        "inputStrength": input,
        "outputStrength": output,
    })
}

/// The 400 `ValidationException` carrying `expected` as its message.
fn assert_refused(case: &str, reply: &Reply, expected: &str) {
    assert_eq!(
        (reply.status, reply.error.as_deref()),
        (400, Some("ValidationException")),
        "case {case:?}: expected 400 ValidationException, got {} {:?}",
        reply.status,
        reply.body
    );
    let message = reply
        .body
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert_eq!(
        message, expected,
        "case {case:?}: expected the message {expected:?}, got {message:?}"
    );
}

/// The 202 a guardrail write answers when the request goes together.
fn assert_accepted(case: &str, reply: &Reply) {
    assert_eq!(
        reply.status, 202,
        "case {case:?}: expected 202, got {} {:?}",
        reply.status, reply.body
    );
}

/// Whether `name` is a guardrail this account holds.
async fn is_listed(emu: &Emulator, name: &str) -> bool {
    let listed = emu.list("maxResults=100").await;
    listed
        .get("guardrails")
        .as_array()
        .is_some_and(|rows| {
            rows.iter()
                .any(|row| row.get("name").and_then(Value::as_str) == Some(name))
        })
}

/// RULE, on `CreateGuardrail`, over both enums in full: a prompt-only category is refused
/// for every `outputStrength` but `NONE`, and accepted for `NONE`; every other category is
/// accepted at every strength; and no `inputStrength` is bounded at all.
#[tokio::test]
async fn a_prompt_only_filter_bounds_only_its_response_strength() {
    let emu = emulator();

    for (index, category) in CATEGORIES.into_iter().enumerate() {
        for (step, strength) in STRENGTHS.into_iter().enumerate() {
            // The response side: the direction the rule bounds.
            let case = format!("CreateGuardrail {category} outputStrength={strength}");
            let name = format!("out-{index}-{step}");
            let reply = emu
                .create(body(&name, json!([filter(category, "HIGH", strength)])))
                .await;
            match prompt_only_sentence(category).filter(|_| strength != "NONE") {
                Some(sentence) => {
                    assert_refused(&case, &reply, sentence);
                    assert!(
                        !is_listed(&emu, &name).await,
                        "case {case:?}: a refused create mints nothing, but {name:?} is listed"
                    );
                }
                None => {
                    assert_accepted(&case, &reply);
                    // What was accepted is what a read reports back: the filter is stored
                    // as submitted, in both directions.
                    let got = emu.get(&reply.text("guardrailId"), None).await;
                    let filters = got.get("contentPolicy").get("filters").cloned();
                    assert_eq!(
                        filters,
                        Some(json!([filter(category, "HIGH", strength)])),
                        "case {case:?}: GetGuardrail must report the stored filter, got \
                         {filters:?}"
                    );
                }
            }

            // The prompt side: no category of this enum is evaluated on model responses
            // alone, so every `inputStrength` is configurable.
            let case = format!("CreateGuardrail {category} inputStrength={strength}");
            let name = format!("in-{index}-{step}");
            let reply = emu
                .create(body(&name, json!([filter(category, strength, "NONE")])))
                .await;
            assert_accepted(&case, &reply);
        }
    }
}

/// RULE, on `UpdateGuardrail`: the same filter configuration is refused the same way on the
/// update path, and the refused update moves nothing — the guardrail keeps the draft and
/// the `updatedAt` it stood with.
#[tokio::test]
async fn an_update_is_held_to_the_same_filter_rule() {
    let emu = emulator();

    for (index, (category, sentence)) in PROMPT_ONLY.into_iter().enumerate() {
        let name = format!("updated-{index}");
        let created = emu
            .create(body(&name, json!([filter(category, "HIGH", "NONE")])))
            .await;
        assert_accepted(&format!("the create of {name:?}"), &created);
        let id = created.text("guardrailId");
        let before = emu.get(&id, None).await;

        for strength in STRENGTHS.into_iter().filter(|value| *value != "NONE") {
            let case = format!("UpdateGuardrail {category} outputStrength={strength}");
            let reply = emu
                .update(&id, body(&name, json!([filter(category, "HIGH", strength)])))
                .await;
            assert_refused(&case, &reply, sentence);

            let after = emu.get(&id, None).await;
            assert_eq!(
                after.get("contentPolicy"),
                before.get("contentPolicy"),
                "case {case:?}: a refused update leaves the stored policy as it stood, got \
                 {:?} against {:?}",
                after.get("contentPolicy"),
                before.get("contentPolicy")
            );
            assert_eq!(
                after.get("updatedAt"),
                before.get("updatedAt"),
                "case {case:?}: a refused update does not advance updatedAt, got {:?} \
                 against {:?}",
                after.get("updatedAt"),
                before.get("updatedAt")
            );
        }

        // The positive control on the same path: the configuration that goes together is
        // accepted and read back.
        let case = format!("UpdateGuardrail {category} outputStrength=NONE");
        let accepted = emu
            .update(&id, body(&name, json!([filter(category, "MEDIUM", "NONE")])))
            .await;
        assert_accepted(&case, &accepted);
        let after = emu.get(&id, None).await;
        let filters = after.get("contentPolicy").get("filters").cloned();
        assert_eq!(
            filters,
            Some(json!([filter(category, "MEDIUM", "NONE")])),
            "case {case:?}: GetGuardrail must report the updated filter, got {filters:?}"
        );
    }
}

/// RULE, wherever the offending entry sits: a `filtersConfig` is refused for the entry that
/// breaks the rule whatever its position among entries that do not, and the guardrail the
/// request would have created is not created.
#[tokio::test]
async fn the_offending_filter_is_refused_at_any_position() {
    let emu = emulator();
    let benign = filter("HATE", "LOW", "LOW");

    for (index, (category, sentence)) in PROMPT_ONLY.into_iter().enumerate() {
        let offending = filter(category, "HIGH", "HIGH");
        let cases = [
            ("the only entry", json!([offending.clone()])),
            ("first of two", json!([offending.clone(), benign.clone()])),
            ("last of two", json!([benign.clone(), offending.clone()])),
            (
                "between two",
                json!([benign.clone(), offending.clone(), benign.clone()]),
            ),
        ];
        for (step, (position, filters)) in cases.into_iter().enumerate() {
            let case = format!("{category} as {position}");
            let name = format!("position-{index}-{step}");
            let reply = emu.create(body(&name, filters)).await;
            assert_refused(&case, &reply, sentence);
            assert!(
                !is_listed(&emu, &name).await,
                "case {case:?}: a refused create mints nothing, but {name:?} is listed"
            );
        }

        // The control: the SAME list with the offending entry's response strength at NONE
        // is accepted, so the refusal is about that member and not about the list.
        let case = format!("{category} beside a benign entry at NONE");
        let name = format!("position-{index}-ok");
        let reply = emu
            .create(body(
                &name,
                json!([benign.clone(), filter(category, "HIGH", "NONE")]),
            ))
            .await;
        assert_accepted(&case, &reply);
    }
}
