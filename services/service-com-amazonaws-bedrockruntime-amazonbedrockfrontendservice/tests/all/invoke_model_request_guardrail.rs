// SPDX-License-Identifier: CC0-1.0

//! The guardrail an INVOKE-API request NAMED, applied to the invocation it named it on.
//!
//! The rule these cases assert:
//!
//! > An `InvokeModel` request that names a guardrail (`guardrailIdentifier` and
//! > `guardrailVersion`) is invoked UNDER that guardrail's published revision: the prompt the
//! > body carries is evaluated on the input side and the text the turn serves on the output
//! > side, a side a policy BLOCKED answers that side's blocked messaging instead of the model's
//! > text, and the body reports what the guardrail did under `amazon-bedrock-guardrailAction`
//! > — `INTERVENED` where it acted and `NONE` where it was applied and found nothing, with no
//! > member at all on an invocation no guardrail applied to. Where the request asks for the
//! > trace (`X-Amzn-Bedrock-Trace: ENABLED`) the body also carries the guardrail's own
//! > assessments, under `amazon-bedrock-trace`.
//!
//! The rows span what the rule generalises over: which side the policy blocks on, whether the
//! prompt carries what it blocks, whether the request names a guardrail at all, whether it asks
//! for the trace, and which model family's own response envelope the body is written in — the
//! envelope differs per family, and the guardrail's messaging is carried in each of them.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::state;
use service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::state::enforced_guardrail::{
    ACTION_INTERVENED, ACTION_NONE, GUARDRAIL_ACTION_FIELD,
};
use service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::state::guardrail_registry::{
    GuardrailPolicies, PolicyAction, PublishedGuardrail, Sides, WordEntry, DRAFT_VERSION,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::bedrock_runtime_inference::{emulator_with_engine, send, Call};

/// The guardrail every case of this suite names, as the control plane minted its id.
const GUARDRAIL_ID: &str = "gr0000000001";

/// What the published revision answers content it blocked with, per side.
const BLOCKED_INPUT: &str = "Sorry, the model cannot answer this question.";
const BLOCKED_OUTPUT: &str = "Sorry, the model cannot answer this question about the output.";

/// The word the revision's word policy blocks, which nothing a prompt or a completion of this
/// emulator otherwise carries.
const BANNED_WORD: &str = "zephyrine";

/// Two models whose `InvokeModel` response envelopes DIFFER, so the rule is read against both:
/// Amazon Nova answers under `output.message.content`, Anthropic Claude under `content`.
const NOVA_MODEL: &str = "amazon.nova-lite-v1:0";
const CLAUDE_MODEL: &str = "anthropic.claude-3-haiku-20240307-v1:0";

/// The native request body of each of those families.
fn nova_body(prompt: &str) -> Value {
    json!({"messages": [{"role": "user", "content": [{"text": prompt}]}]})
}

fn claude_body(prompt: &str) -> Value {
    json!({
        "anthropic_version": "bedrock-2023-05-31",
        "max_tokens": 64,
        "messages": [{"role": "user", "content": prompt}],
    })
}

/// The emulator with the guardrail the Bedrock control plane would have published — through the
/// very function that plane publishes one with — whose word policy blocks [`BANNED_WORD`] on
/// `sides`.
fn emulator_guarding(sides: Sides) -> (Arc<engine::InMemoryEngine>, MultiServiceRouter) {
    let (engine, router) = emulator_with_engine();
    let policies = GuardrailPolicies {
        blocked_input_messaging: BLOCKED_INPUT.to_string(),
        blocked_outputs_messaging: BLOCKED_OUTPUT.to_string(),
        words: vec![WordEntry {
            text: BANNED_WORD.to_string(),
            sides,
        }],
        ..GuardrailPolicies::default()
    };
    assert!(
        state::guardrail_registry::publish(
            &*engine,
            PublishedGuardrail {
                id: GUARDRAIL_ID.to_string(),
                arn: engine::emulator_arn(
                    "bedrock",
                    "us-east-1",
                    &format!("guardrail/{GUARDRAIL_ID}")
                ),
                revisions: BTreeMap::from([
                    (DRAFT_VERSION.to_string(), policies.clone()),
                    ("1".to_string(), policies),
                ]),
            },
        ),
        "the guardrail registry of this service must take the published guardrail"
    );
    (engine, router)
}

/// One `InvokeModel` call, naming `guardrail` where the case names one and asking for the trace
/// where it asks.
async fn invoke(
    router: &MultiServiceRouter,
    model_id: &str,
    body: &Value,
    guardrail: Option<(&str, &str)>,
    traced: bool,
) -> Call {
    let mut headers = vec![("content-type", "application/json")];
    if let Some((identifier, version)) = guardrail {
        headers.push(("x-amzn-bedrock-guardrailidentifier", identifier));
        headers.push(("x-amzn-bedrock-guardrailversion", version));
    }
    if traced {
        headers.push(("x-amzn-bedrock-trace", "ENABLED"));
    }
    send(
        router,
        "POST",
        &format!("/model/{model_id}/invoke"),
        &headers,
        body.to_string().into_bytes(),
    )
    .await
}

/// The text one family's response envelope carries the answer at.
fn answered_text(family_of: &str, body: &Value) -> String {
    let text = match family_of {
        CLAUDE_MODEL => &body["content"][0]["text"],
        _ => &body["output"]["message"]["content"][0]["text"],
    };
    text.as_str().unwrap_or_default().to_string()
}

#[tokio::test]
async fn a_request_that_names_a_guardrail_is_invoked_under_it() {
    /// One row: what a failing assertion calls it, the side the policy blocks on, the model, the
    /// prompt, the action the body must report and the text it must answer with (`None` for the
    /// model's own generated text).
    struct Row<'a> {
        case: &'a str,
        sides: Sides,
        model_id: &'a str,
        prompt: &'a str,
        action: Option<&'a str>,
        answered: Option<&'a str>,
        guarded: bool,
    }
    let rows: Vec<Row> = vec![
        Row {
            case: "a prompt the input side blocks",
            sides: Sides::both(PolicyAction::Block),
            model_id: NOVA_MODEL,
            prompt: BANNED_WORD,
            action: Some(ACTION_INTERVENED),
            answered: Some(BLOCKED_INPUT),
            guarded: true,
        },
        Row {
            case: "the same prompt on another family, whose envelope differs",
            sides: Sides::both(PolicyAction::Block),
            model_id: CLAUDE_MODEL,
            prompt: BANNED_WORD,
            action: Some(ACTION_INTERVENED),
            answered: Some(BLOCKED_INPUT),
            guarded: true,
        },
        Row {
            case: "a prompt the policy places nothing in",
            sides: Sides::both(PolicyAction::Block),
            model_id: NOVA_MODEL,
            prompt: "summarise this order",
            action: Some(ACTION_NONE),
            answered: None,
            guarded: true,
        },
        Row {
            case: "a blocked prompt under a policy evaluated on the OUTPUT side alone",
            sides: Sides {
                input: None,
                output: Some(PolicyAction::Block),
            },
            model_id: NOVA_MODEL,
            prompt: BANNED_WORD,
            action: Some(ACTION_NONE),
            answered: None,
            guarded: true,
        },
        Row {
            case: "a blocked prompt on a request that names no guardrail at all",
            sides: Sides::both(PolicyAction::Block),
            model_id: NOVA_MODEL,
            prompt: BANNED_WORD,
            action: None,
            answered: None,
            guarded: false,
        },
    ];

    for Row {
        case,
        sides,
        model_id,
        prompt,
        action,
        answered,
        guarded,
    } in rows
    {
        let (_engine, router) = emulator_guarding(sides);
        let body = match model_id {
            CLAUDE_MODEL => claude_body(prompt),
            _ => nova_body(prompt),
        };
        let named = guarded.then_some((GUARDRAIL_ID, DRAFT_VERSION));
        let call = invoke(&router, model_id, &body, named, false).await;
        assert_eq!(
            call.status, 200,
            "case {case:?}: the invocation is served, got {} and {}",
            call.status,
            call.json()
        );
        let served = call.json();
        let reported = served.get(GUARDRAIL_ACTION_FIELD).and_then(Value::as_str);
        assert_eq!(
            reported, action,
            "case {case:?}: expected the action {action:?}, got {served}"
        );
        let text = answered_text(model_id, &served);
        match answered {
            Some(messaging) => assert_eq!(
                text, messaging,
                "case {case:?}: expected the guardrail's messaging, got {text:?}"
            ),
            None => assert!(
                !text.is_empty() && text != BLOCKED_INPUT && text != BLOCKED_OUTPUT,
                "case {case:?}: expected the model's own answer, got {text:?}"
            ),
        }
    }
}

#[tokio::test]
async fn the_trace_survives_a_guardrail_the_account_enforces_as_well() {
    // Both guardrails apply to one invocation: the account-enforced one, which blocks the
    // same word, and the one the request names with a trace asked for. Whatever either of
    // them did to the turn, the body still carries the assessments the request asked for and
    // reports the intervention.
    let (engine, router) = emulator_guarding(Sides::both(PolicyAction::Block));
    state::enforced_guardrail::install(
        &*engine,
        Some(state::enforced_guardrail::EnforcedGuardrail {
            guardrail_id: "gr0000000002".to_string(),
            guardrail_version: "1".to_string(),
            blocked_input_messaging: BLOCKED_INPUT.to_string(),
            blocked_outputs_messaging: BLOCKED_OUTPUT.to_string(),
            words: vec![state::enforced_guardrail::BlockedWord::new(
                BANNED_WORD.to_string(),
                None,
                None,
                None,
                None,
            )],
            managed_word_lists: Vec::new(),
            content_filters: Vec::new(),
            included_models: vec![state::enforced_guardrail::ALL_MODELS.to_string()],
            excluded_models: Vec::new(),
            system_guarded_selectively: false,
            messages_guarded_selectively: false,
        }),
    );
    let case = "both guardrails apply, the trace asked for";
    let call = invoke(
        &router,
        NOVA_MODEL,
        &nova_body(BANNED_WORD),
        Some((GUARDRAIL_ID, DRAFT_VERSION)),
        true,
    )
    .await;
    assert_eq!(
        call.status,
        200,
        "case {case:?}: the invocation is served, got {}",
        call.json()
    );
    let served = call.json();
    assert_eq!(
        served.get(GUARDRAIL_ACTION_FIELD).and_then(Value::as_str),
        Some(ACTION_INTERVENED),
        "case {case:?}: an invocation either guardrail intervened on reports it, got {served}"
    );
    let assessed = &served[state::invoke_guardrail::TRACE_FIELD]["guardrail"]["input"]
        [GUARDRAIL_ID];
    assert!(
        assessed.is_object(),
        "case {case:?}: the trace the request asked for reaches the body, got {served}"
    );
}

#[tokio::test]
async fn the_trace_carries_the_guardrails_own_assessments_where_the_request_asks_for_one() {
    // (case, whether the request asks for the trace, the prompt)
    for (case, traced, prompt) in [
        ("a blocked prompt with the trace asked for", true, BANNED_WORD),
        (
            "a clean prompt with the trace asked for",
            true,
            "summarise this order",
        ),
        ("a blocked prompt with no trace asked for", false, BANNED_WORD),
    ] {
        let (_engine, router) = emulator_guarding(Sides::both(PolicyAction::Block));
        let call = invoke(
            &router,
            NOVA_MODEL,
            &nova_body(prompt),
            Some((GUARDRAIL_ID, DRAFT_VERSION)),
            traced,
        )
        .await;
        assert_eq!(
            call.status,
            200,
            "case {case:?}: the invocation is served, got {}",
            call.json()
        );
        let served = call.json();
        let trace = served.get(state::invoke_guardrail::TRACE_FIELD);
        assert_eq!(
            trace.is_some(),
            traced,
            "case {case:?}: expected the trace to be carried={traced}, got {served}"
        );
        let Some(trace) = trace else {
            continue;
        };
        let assessed = &trace["guardrail"]["input"][GUARDRAIL_ID];
        assert!(
            assessed.is_object(),
            "case {case:?}: expected the input assessment of {GUARDRAIL_ID}, got {trace}"
        );
        // The word the policy placed is reported in the assessment of the side it was placed on,
        // and a prompt it placed nothing in reports no match.
        let placed = assessed["wordPolicy"]["customWords"][0]["match"]
            .as_str()
            .unwrap_or_default();
        assert_eq!(
            placed == BANNED_WORD,
            prompt == BANNED_WORD,
            "case {case:?}: expected the placed word to be reported={}, got {trace}",
            prompt == BANNED_WORD
        );
    }
}
