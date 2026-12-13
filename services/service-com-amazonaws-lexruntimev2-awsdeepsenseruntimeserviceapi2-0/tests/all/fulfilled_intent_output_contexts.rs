// SPDX-License-Identifier: CC0-1.0

//! WHEN an intent's output contexts become active, driven end to end over HTTP
//! against a bot the control plane built.
//!
//! The rule, one level above the reported case:
//!
//! > An `OutputContext` "describes a session context that is activated when an
//! > intent is fulfilled"
//! > (`smithy_query(query="shape",shape="OutputContext")` on the control plane's
//! > model), so what activates the contexts an intent declares is that intent's
//! > dialog reaching its FULFILMENT — the two states `Intent$state` documents for
//! > it, "the bot has completed fulfillment of the intent" (`Fulfilled`) and "the
//! > bot has elicited all the slot values for the intent and is ready to fulfill
//! > the intent" (`ReadyForFulfillment`), the end a dialog comes to when the
//! > fulfilment itself is not the bot's to perform. A dialog still eliciting a
//! > slot has reached no fulfilment and activates nothing, and the contexts an
//! > intent activates are reported on the turn and on every later read of the
//! > session until their budgets run out.
//!
//! The rows span what the rule generalises over: the state the intent's dialog
//! ended in (`Fulfilled`, because the bot had a closing response to convey it;
//! `ReadyForFulfillment`, because it had none; `InProgress`, because a required
//! slot was still being elicited) and whether the turn that reached the state was
//! the one that opened the dialog or the one that answered its question.

use serde_json::{json, Value};

use crate::harness::Emulator;
use crate::recognize_text_nlu::{at, build, control, id, say, Bot, LOCALE, ROLE_ARN, THRESHOLD};

/// The intent the bot COMPLETES itself: it has a closing response to convey that
/// it has, and no fulfilment code hook, so the turn that matches it leaves the
/// intent `Fulfilled`.
const CLOSED_INTENT: &str = "CloseAccount";
/// See [`CLOSED_INTENT`].
const CLOSED_UTTERANCE: &str = "close my account";
/// The closing response authored on it.
const CLOSED_RESPONSE: &str = "Your account is closed.";
/// The context it declares as its output context.
const CLOSED_CONTEXT: &str = "accountClosed";

/// The intent whose fulfilment is the CALLER's: it authors no closing response and
/// no fulfilment hook, so the dialog ends ready for the client to fulfil it.
const READY_INTENT: &str = "HandOffCall";
/// See [`READY_INTENT`].
const READY_UTTERANCE: &str = "hand this call over";
/// The context it declares as its output context.
const READY_CONTEXT: &str = "callHandedOff";

/// The intent with a question still to ask: one `Required` slot, so the turn that
/// matches it is still eliciting and the dialog has reached nothing.
const ASKING_INTENT: &str = "PackParcel";
/// See [`ASKING_INTENT`].
const ASKING_UTTERANCE: &str = "pack a parcel";
/// The slot it elicits, of a built-in type that normalizes its values, and the
/// prompt authored on it.
const ASKING_SLOT: &str = "Items";
/// See [`ASKING_SLOT`].
const ASKING_SLOT_TYPE: &str = "AMAZON.Number";
/// See [`ASKING_SLOT`].
const ASKING_PROMPT: &str = "How many items?";
/// The context it declares as its output context.
const ASKING_CONTEXT: &str = "parcelPacked";

/// The budgets authored on every output context here: inside the modelled ranges
/// (`OutputContext$timeToLiveInSeconds` 5..86400 and `$turnsToLive` 1..20).
const CONTEXT_SECONDS: i64 = 300;
/// See [`CONTEXT_SECONDS`].
const CONTEXT_TURNS: i64 = 5;

/// The states `Intent$state` documents for a dialog that reached the intent's
/// fulfilment, and the one it reports while a slot is still being elicited.
const FULFILLED: &str = "Fulfilled";
/// See [`FULFILLED`].
const READY_FOR_FULFILLMENT: &str = "ReadyForFulfillment";
/// See [`FULFILLED`].
const IN_PROGRESS: &str = "InProgress";

/// One output context as the control plane takes it.
fn output_context(name: &str) -> Value {
    json!([{
        "name": name,
        "timeToLiveInSeconds": CONTEXT_SECONDS,
        "turnsToLive": CONTEXT_TURNS,
    }])
}

/// Author the bot: one built `en_US` locale holding the three intents above, each
/// declaring one output context of its own.
async fn contexts_bot(emulator: &Emulator) -> Bot {
    let created = control(
        emulator,
        "PUT",
        "/bots",
        json!({
            "botName": "OutputContextBot",
            "roleArn": ROLE_ARN,
            "dataPrivacy": {"childDirected": false},
            "idleSessionTTLInSeconds": 300,
            "botType": "Bot",
        }),
        202,
        "CreateBot",
    )
    .await;
    let bot_id = id(&created, "botId");

    control(
        emulator,
        "PUT",
        &format!("/bots/{bot_id}/botversions/DRAFT/botlocales"),
        json!({"localeId": LOCALE, "nluIntentConfidenceThreshold": THRESHOLD}),
        202,
        "CreateBotLocale",
    )
    .await;

    let intents = format!("/bots/{bot_id}/botversions/DRAFT/botlocales/{LOCALE}/intents");
    control(
        emulator,
        "PUT",
        &intents,
        json!({
            "intentName": CLOSED_INTENT,
            "sampleUtterances": [{"utterance": CLOSED_UTTERANCE}],
            "outputContexts": output_context(CLOSED_CONTEXT),
            "intentClosingSetting": {
                "closingResponse": {
                    "messageGroups": [
                        {"message": {"plainTextMessage": {"value": CLOSED_RESPONSE}}}
                    ],
                },
            },
        }),
        200,
        "CreateIntent CloseAccount",
    )
    .await;
    control(
        emulator,
        "PUT",
        &intents,
        json!({
            "intentName": READY_INTENT,
            "sampleUtterances": [{"utterance": READY_UTTERANCE}],
            "outputContexts": output_context(READY_CONTEXT),
        }),
        200,
        "CreateIntent HandOffCall",
    )
    .await;
    let asking = json!({
        "intentName": ASKING_INTENT,
        "sampleUtterances": [{"utterance": ASKING_UTTERANCE}],
        "outputContexts": output_context(ASKING_CONTEXT),
    });
    let created = control(emulator, "PUT", &intents, asking.clone(), 200, "CreateIntent PackParcel")
        .await;
    let intent_id = id(&created, "intentId");
    let slot = control(
        emulator,
        "PUT",
        &format!("{intents}/{intent_id}/slots"),
        json!({
            "slotName": ASKING_SLOT,
            "slotTypeId": ASKING_SLOT_TYPE,
            "valueElicitationSetting": {
                "slotConstraint": "Required",
                "promptSpecification": {
                    "messageGroups": [
                        {"message": {"plainTextMessage": {"value": ASKING_PROMPT}}}
                    ],
                    "maxRetries": 2,
                },
            },
        }),
        200,
        "CreateSlot Items",
    )
    .await;
    let mut ordered = asking;
    ordered["slotPriorities"] = json!([{"priority": 1, "slotId": id(&slot, "slotId")}]);
    control(
        emulator,
        "PUT",
        &format!("{intents}/{intent_id}"),
        ordered,
        200,
        "UpdateIntent PackParcel",
    )
    .await;

    // The alias the runtime is addressed by is the one Amazon Lex keeps for
    // testing the bot, read off the control plane rather than assumed.
    let aliases = control(
        emulator,
        "POST",
        &format!("/bots/{bot_id}/botaliases"),
        json!({}),
        200,
        "ListBotAliases",
    )
    .await;
    let bot_alias_id = aliases
        .get("botAliasSummaries")
        .and_then(Value::as_array)
        .and_then(|summaries| summaries.first())
        .map(|summary| id(summary, "botAliasId"))
        .unwrap_or_else(|| panic!("the bot must have the test alias, got {aliases:?}"));

    build(emulator, &bot_id).await;

    Bot {
        bot_id,
        bot_alias_id,
        locale_id: LOCALE.to_string(),
    }
}

/// The contexts a turn reports as active, each as its name with the turns it has
/// left — the budget is part of what a caller observes, so a row pins it.
fn active_contexts(turn: &Value) -> Vec<(String, i64)> {
    turn.pointer("/sessionState/activeContexts")
        .and_then(Value::as_array)
        .map(|contexts| {
            contexts
                .iter()
                .filter_map(|context| {
                    let name = at(context, "/name")?;
                    let turns = context
                        .pointer("/timeToLive/turnsToLive")
                        .and_then(Value::as_i64)?;
                    Some((name, turns))
                })
                .collect()
        })
        .unwrap_or_else(|| panic!("every turn must report its active contexts, got {turn:?}"))
}

/// The state the turn reports for the intent it is on.
fn intent_state(turn: &Value) -> Option<String> {
    at(turn, "/sessionState/intent/state")
}

/// RULE: the contexts an intent declares are activated by that intent's dialog
/// reaching its fulfilment — whether the bot completed it itself or left it ready
/// for the caller to fulfil — and by nothing else.
#[tokio::test]
async fn an_intents_output_contexts_are_activated_when_its_dialog_reaches_fulfilment() {
    // (case, session, the utterance, the state the turn must report, the contexts
    // it must report as active)
    let rows: [(&str, &str, &str, &str, Vec<&str>); 3] = [
        (
            "the intent the bot completes itself",
            "closed",
            CLOSED_UTTERANCE,
            FULFILLED,
            vec![CLOSED_CONTEXT],
        ),
        (
            "the intent left ready for the caller to fulfil",
            "ready",
            READY_UTTERANCE,
            READY_FOR_FULFILLMENT,
            vec![READY_CONTEXT],
        ),
        (
            "the intent still eliciting a slot",
            "asking",
            ASKING_UTTERANCE,
            IN_PROGRESS,
            vec![],
        ),
    ];

    let emulator = Emulator::new();
    let bot = contexts_bot(&emulator).await;

    for (case, session, utterance, state, owed) in rows {
        let turn = say(&emulator, &bot, session, utterance).await;
        let owed: Vec<(String, i64)> = owed
            .iter()
            .map(|name| ((*name).to_string(), CONTEXT_TURNS))
            .collect();
        assert_eq!(
            (intent_state(&turn).as_deref(), active_contexts(&turn)),
            (Some(state), owed.clone()),
            "case {case:?}: expected the state {state} with the contexts {owed:?} active, \
             got {turn}"
        );

        // ROUND TRIP: the contexts are the session's, so a read reports the same
        // ones, on the budget the turn left them with.
        let read = emulator.send("GET", &bot.session(session), None).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: the session must read back, got {} {:?}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        assert_eq!(
            active_contexts(&read.json()),
            owed,
            "case {case:?}: GetSession must report the contexts the turn activated, got {}",
            read.json()
        );
    }
}

/// RULE, on the turn that REACHES the fulfilment rather than the one that opened
/// the dialog: the question's own turn activates nothing, and the answer that
/// leaves nothing to elicit activates the intent's contexts — with one of the
/// context's turns spent by the turn that follows it.
#[tokio::test]
async fn the_answer_that_completes_the_dialog_activates_them() {
    let emulator = Emulator::new();
    let bot = contexts_bot(&emulator).await;
    let session = "answered";
    let case = "the dialog whose slot is answered";

    let asked = say(&emulator, &bot, session, ASKING_UTTERANCE).await;
    assert_eq!(
        (intent_state(&asked).as_deref(), active_contexts(&asked)),
        (Some(IN_PROGRESS), Vec::new()),
        "case {case:?}: a dialog still asking has fulfilled nothing, got {asked}"
    );

    let answered = say(&emulator, &bot, session, "3").await;
    assert_eq!(
        (
            intent_state(&answered).as_deref(),
            active_contexts(&answered),
        ),
        (
            Some(READY_FOR_FULFILLMENT),
            vec![(ASKING_CONTEXT.to_string(), CONTEXT_TURNS)],
        ),
        "case {case:?}: the answer that left nothing to elicit must activate the intent's \
         context, got {answered}"
    );

    // Each request and response of the conversation is a turn, so the next one
    // spends one of the context's.
    let later = say(&emulator, &bot, session, CLOSED_UTTERANCE).await;
    assert_eq!(
        active_contexts(&later),
        vec![
            (ASKING_CONTEXT.to_string(), CONTEXT_TURNS - 1),
            (CLOSED_CONTEXT.to_string(), CONTEXT_TURNS),
        ],
        "case {case:?}: the context the earlier intent activated must still be live with \
         one turn spent, beside the one this turn's intent activated, got {later}"
    );
}
