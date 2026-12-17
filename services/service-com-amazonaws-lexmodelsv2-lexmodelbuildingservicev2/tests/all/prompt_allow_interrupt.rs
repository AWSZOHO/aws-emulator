// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the barge-in setting of a stored `PromptSpecification`.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves
//! on its socket, so the restJson1 routing, the modelled constraints and the error
//! envelopes are exercised exactly as a client sees them. The harness, the bot/locale
//! setup and the intent and slot helpers are the other suites', reused rather than copied.
//!
//! The rule under test, asserted over a TABLE of inputs rather than one case: whichever
//! operation stores a prompt specification stores the `allowInterrupt` the request
//! supplied, falls back to the service's own setting (the user may interrupt) only when
//! the request supplied none, and gives every per-attempt entry that names no
//! `allowInterrupt` of its own the prompt's — so the value a client reads back is the one
//! the last write settled, on the write's own response and on every later read.
//!
//! The rows differ in the value supplied (true, false, nothing at all), in how many
//! attempts the prompt has, in whether the request customizes the per-attempt entries,
//! in which attempt keys carry a setting of their own, and in which operation did the
//! writing — `CreateSlot`, `UpdateSlot` and `CreateIntent` each store a prompt of their
//! own, and an update replaces the attempt entries a create stored rather than keeping
//! them or substituting a default.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{call, emulator, member, text};
use crate::intents_and_builds::{create_intent, intent_body, intent_uri, intents_uri};
use crate::slot_type::host_locale;
use crate::slots::{slot_uri, slots_uri};

/// Every attempt of a prompt, in the order the attempts happen: the members of the
/// modelled `PromptAttempt` enum, which are the keys of `PromptAttemptsSpecificationMap`
/// (`smithy_query(query="shape",shape="PromptAttempt")`).
const PROMPT_ATTEMPTS: [&str; 6] = ["Initial", "Retry1", "Retry2", "Retry3", "Retry4", "Retry5"];

/// Whether the service lets the user interrupt a prompt the request said nothing about.
const SERVICE_DEFAULT: bool = true;

/// A prompt specification carrying the two members the model requires, plus `extra`.
fn prompt(max_retries: i64, extra: Value) -> Value {
    let mut body = json!({
        "messageGroups": [{ "message": { "plainTextMessage": { "value": "Which room?" } } }],
        "maxRetries": max_retries,
    });
    let object = body.as_object_mut().expect("the prompt is a JSON object");
    for (key, value) in extra.as_object().expect("extras are a JSON object") {
        object.insert(key.clone(), value.clone());
    }
    body
}

/// The `promptSpecification` member carrying `allow_interrupt`, or nothing when the row
/// supplies no barge-in setting at all.
fn supplied(allow_interrupt: Option<bool>) -> Value {
    match allow_interrupt {
        Some(value) => json!({ "allowInterrupt": value }),
        None => json!({}),
    }
}

/// A slot body eliciting its value with `prompt_specification`.
fn slot_with_prompt(name: &str, prompt_specification: Value) -> Value {
    json!({
        "slotName": name,
        "valueElicitationSetting": {
            "slotConstraint": "Required",
            "promptSpecification": prompt_specification,
        },
    })
}

/// The `promptSpecification` of a reported slot's `valueElicitationSetting`.
fn reported_prompt(slot: &Value) -> Value {
    member(&member(slot, "valueElicitationSetting"), "promptSpecification")
}

/// Assert the prompt `reported` carries `expected` as its own barge-in setting and as the
/// setting of every attempt entry it holds, and that it holds one entry per attempt the
/// prompt has.
fn assert_barge_in(case: &str, reader: &str, reported: &Value, max_retries: usize, expected: bool) {
    assert_eq!(
        member(reported, "allowInterrupt"),
        json!(expected),
        "case {case:?}: {reader} must report allowInterrupt {expected}, got {reported:?}"
    );
    let attempts = member(reported, "promptAttemptsSpecification");
    for attempt in PROMPT_ATTEMPTS.iter().take(max_retries + 1) {
        assert_eq!(
            member(&member(&attempts, attempt), "allowInterrupt"),
            json!(expected),
            "case {case:?}: {reader} must report attempt {attempt} with allowInterrupt \
             {expected}, got {attempts:?}"
        );
    }
    assert_eq!(
        attempts
            .as_object()
            .map(|entries| entries.len())
            .unwrap_or_default(),
        max_retries + 1,
        "case {case:?}: {reader} must report one entry per attempt, got {attempts:?}"
    );
}

/// One row of [`a_customized_attempt_keeps_its_own_barge_in_setting`]: what the prompt
/// and its two attempt entries state about barge-in, and what each attempt must then be
/// reported with.
struct AttemptRow {
    case: &'static str,
    prompt_setting: Option<bool>,
    initial: Option<bool>,
    retry: Option<bool>,
    expect_initial: bool,
    expect_retry: bool,
}

/// A host bot with one `en_US` locale holding one custom intent, and that intent's id.
async fn host_intent(router: &MultiServiceRouter, bot_name: &str) -> (String, String) {
    let bot_id = host_locale(router, bot_name, "en_US").await;
    let intent_id = create_intent(
        router,
        &bot_id,
        "en_US",
        &intent_body(
            "BookRoom",
            json!({ "sampleUtterances": [{ "utterance": "I want to book a room" }] }),
        ),
    )
    .await;
    (bot_id, intent_id)
}

#[tokio::test]
async fn a_stored_prompt_keeps_the_barge_in_setting_the_request_settled() {
    let router = emulator();
    let (bot_id, intent_id) = host_intent(&router, "BargeInBot").await;

    // Each row: what the request supplies for `allowInterrupt`, how many retries the
    // prompt allows, and the setting the stored prompt — and each of its attempts — must
    // then carry.
    let rows: Vec<(&str, Option<bool>, usize, bool)> = vec![
        ("barge-in asked for explicitly", Some(true), 2, true),
        ("barge-in turned off", Some(false), 1, false),
        ("nothing supplied, so the service's own setting", None, 0, SERVICE_DEFAULT),
        (
            "barge-in turned off on a prompt with every retry the model admits",
            Some(false),
            5,
            false,
        ),
    ];

    for (index, (case, asked, max_retries, expected)) in rows.into_iter().enumerate() {
        let slot_name = format!("Room{index}");
        let request = slot_with_prompt(&slot_name, prompt(max_retries as i64, supplied(asked)));
        let (status, created) = call(
            &router,
            "PUT",
            &slots_uri(&bot_id, "DRAFT", "en_US", &intent_id),
            Some(request.clone()),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateSlot to answer 200, got {status} {created:?}"
        );
        assert_barge_in(
            case,
            "CreateSlot",
            &reported_prompt(&created),
            max_retries,
            expected,
        );

        // READ BACK — the setting is part of the stored record, so the read reports it too.
        let slot_id = text(&created, "slotId");
        let uri = slot_uri(&bot_id, "DRAFT", "en_US", &intent_id, &slot_id);
        let (status, described) = call(&router, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeSlot to answer 200, got {status} {described:?}"
        );
        assert_eq!(
            reported_prompt(&described),
            reported_prompt(&created),
            "case {case:?}: DescribeSlot must report the prompt CreateSlot stored, got \
             {described:?}"
        );

        // An update stores a prompt the same way: the inverse setting replaces what the
        // create settled, and both readers report the replacement.
        let replacement = !expected;
        let (status, updated) = call(
            &router,
            "PUT",
            &uri,
            Some(slot_with_prompt(
                &slot_name,
                prompt(max_retries as i64, supplied(Some(replacement))),
            )),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateSlot to answer 200, got {status} {updated:?}"
        );
        assert_barge_in(
            case,
            "UpdateSlot",
            &reported_prompt(&updated),
            max_retries,
            replacement,
        );
        let (status, described) = call(&router, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeSlot to answer 200, got {status} {described:?}"
        );
        assert_barge_in(
            case,
            "DescribeSlot after the update",
            &reported_prompt(&described),
            max_retries,
            replacement,
        );
    }
}

#[tokio::test]
async fn a_customized_attempt_keeps_its_own_barge_in_setting() {
    let router = emulator();
    let (bot_id, intent_id) = host_intent(&router, "BargeInAttemptBot").await;

    // The per-attempt entry is where the setting is stated for one attempt, so an entry
    // that states it keeps it whatever the prompt says, and an entry that states only the
    // input types it requires takes the prompt's. The entry is built by [`attempt_entry`],
    // the one definition of an attempt entry this suite has.

    // Each row: the prompt's own setting, the two attempt entries the request supplies,
    // and the setting each of those attempts must then be reported with.
    let rows: Vec<AttemptRow> = vec![
        AttemptRow {
            case: "both attempts state the opposite of the prompt",
            prompt_setting: Some(true),
            initial: Some(false),
            retry: Some(false),
            expect_initial: false,
            expect_retry: false,
        },
        AttemptRow {
            case: "one attempt states it, the other inherits the prompt's",
            prompt_setting: Some(false),
            initial: Some(true),
            retry: None,
            expect_initial: true,
            expect_retry: false,
        },
        AttemptRow {
            case: "neither attempt states it and the prompt says nothing",
            prompt_setting: None,
            initial: None,
            retry: None,
            expect_initial: SERVICE_DEFAULT,
            expect_retry: SERVICE_DEFAULT,
        },
    ];

    for (
        index,
        AttemptRow {
            case,
            prompt_setting,
            initial,
            retry,
            expect_initial,
            expect_retry,
        },
    ) in rows.into_iter().enumerate()
    {
        let mut extra = supplied(prompt_setting);
        extra
            .as_object_mut()
            .expect("the extras are a JSON object")
            .insert(
                "promptAttemptsSpecification".to_string(),
                json!({
                    "Initial": attempt_entry(initial, false),
                    "Retry1": attempt_entry(retry, false),
                }),
            );
        let (status, created) = call(
            &router,
            "PUT",
            &slots_uri(&bot_id, "DRAFT", "en_US", &intent_id),
            Some(slot_with_prompt(
                &format!("Attempted{index}"),
                prompt(1, extra),
            )),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateSlot to answer 200, got {status} {created:?}"
        );
        let reported = reported_prompt(&created);
        let attempts = member(&reported, "promptAttemptsSpecification");
        for (name, expected) in [("Initial", expect_initial), ("Retry1", expect_retry)] {
            assert_eq!(
                member(&member(&attempts, name), "allowInterrupt"),
                json!(expected),
                "case {case:?}: attempt {name} must be reported with allowInterrupt \
                 {expected}, got {attempts:?}"
            );
            // The entry the request supplied is otherwise reported as it supplied it.
            assert_eq!(
                member(&member(&attempts, name), "allowedInputTypes"),
                json!({ "allowAudioInput": true, "allowDTMFInput": false }),
                "case {case:?}: attempt {name} must keep the input types the request \
                 supplied, got {attempts:?}"
            );
        }

        let slot_id = text(&created, "slotId");
        let (status, described) = call(
            &router,
            "GET",
            &slot_uri(&bot_id, "DRAFT", "en_US", &intent_id, &slot_id),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeSlot to answer 200, got {status} {described:?}"
        );
        assert_eq!(
            reported_prompt(&described),
            reported,
            "case {case:?}: DescribeSlot must report the prompt CreateSlot stored, got \
             {described:?}"
        );
    }
}

/// One row of [`an_update_keeps_the_barge_in_setting_each_submitted_attempt_states`]: how
/// many retries the replacement prompt allows, what the prompt itself states about
/// barge-in, and, per attempt the request submits, the setting that entry states and the
/// setting the stored attempt must then carry.
struct UpdateAttemptRow {
    case: &'static str,
    max_retries: i64,
    prompt_setting: Option<bool>,
    attempts: Vec<(&'static str, Option<bool>, bool)>,
}

/// One attempt entry: the barge-in setting the row states (or nothing at all), beside the
/// required `allowedInputTypes` — whose DTMF flag distinguishes the entry an update
/// submits from the one the create stored.
fn attempt_entry(allow_interrupt: Option<bool>, allow_dtmf: bool) -> Value {
    let mut entry = json!({
        "allowedInputTypes": { "allowAudioInput": true, "allowDTMFInput": allow_dtmf },
    });
    if let Some(value) = allow_interrupt {
        entry["allowInterrupt"] = json!(value);
    }
    entry
}

/// The `promptAttemptsSpecification` map of one row, with each entry's barge-in setting
/// chosen by `setting` and its DTMF flag by `allow_dtmf`.
fn attempts_map(
    attempts: &[(&'static str, Option<bool>, bool)],
    allow_dtmf: bool,
    setting: impl Fn(Option<bool>, bool) -> Option<bool>,
) -> Value {
    Value::Object(
        attempts
            .iter()
            .map(|(name, stated, expected)| {
                (
                    (*name).to_string(),
                    attempt_entry(setting(*stated, *expected), allow_dtmf),
                )
            })
            .collect::<serde_json::Map<String, Value>>(),
    )
}

#[tokio::test]
async fn an_update_keeps_the_barge_in_setting_each_submitted_attempt_states() {
    let router = emulator();
    let (bot_id, intent_id) = host_intent(&router, "BargeInUpdateBot").await;

    // An update replaces the slot definition, so each attempt entry it submits is stored
    // and echoed as submitted; only an entry that states no barge-in setting of its own
    // takes the prompt's, and the prompt takes the service's when it states none either.
    // The rows differ in the value submitted, in how many attempts the prompt has, in
    // which attempt keys state a setting, and in what the prompt itself states.
    let rows: Vec<UpdateAttemptRow> = vec![
        UpdateAttemptRow {
            case: "every attempt turned off while the prompt allows barge-in",
            max_retries: 1,
            prompt_setting: Some(true),
            attempts: vec![("Initial", Some(false), false), ("Retry1", Some(false), false)],
        },
        UpdateAttemptRow {
            case: "every attempt turned on while the prompt forbids barge-in",
            max_retries: 2,
            prompt_setting: Some(false),
            attempts: vec![
                ("Initial", Some(true), true),
                ("Retry1", Some(true), true),
                ("Retry2", Some(true), true),
            ],
        },
        UpdateAttemptRow {
            case: "a mix, with one entry inheriting the prompt's setting",
            max_retries: 2,
            prompt_setting: Some(false),
            attempts: vec![
                ("Initial", Some(true), true),
                ("Retry1", None, false),
                ("Retry2", Some(false), false),
            ],
        },
        UpdateAttemptRow {
            case: "nothing stated anywhere, so the service's own setting",
            max_retries: 0,
            prompt_setting: None,
            attempts: vec![("Initial", None, SERVICE_DEFAULT)],
        },
        UpdateAttemptRow {
            case: "the last attempt of a prompt with every retry the model admits",
            max_retries: 5,
            prompt_setting: None,
            attempts: vec![
                ("Initial", Some(false), false),
                ("Retry1", None, SERVICE_DEFAULT),
                ("Retry2", Some(false), false),
                ("Retry3", Some(true), true),
                ("Retry4", None, SERVICE_DEFAULT),
                ("Retry5", Some(false), false),
            ],
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let UpdateAttemptRow {
            case,
            max_retries,
            prompt_setting,
            attempts,
        } = row;
        let slot_name = format!("Updated{index}");

        // The slot is created with every attempt stating the OPPOSITE of what the update
        // will submit, so a response that echoed the record the create left behind — or
        // one that substituted a default — reports the wrong value here.
        let created_prompt = prompt(
            max_retries,
            json!({
                "promptAttemptsSpecification":
                    attempts_map(&attempts, true, |_, expected| Some(!expected)),
            }),
        );
        let (status, created) = call(
            &router,
            "PUT",
            &slots_uri(&bot_id, "DRAFT", "en_US", &intent_id),
            Some(slot_with_prompt(&slot_name, created_prompt)),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateSlot to answer 200, got {status} {created:?}"
        );
        let slot_id = text(&created, "slotId");
        let uri = slot_uri(&bot_id, "DRAFT", "en_US", &intent_id, &slot_id);

        let mut extra = supplied(prompt_setting);
        extra
            .as_object_mut()
            .expect("the extras are a JSON object")
            .insert(
                "promptAttemptsSpecification".to_string(),
                attempts_map(&attempts, false, |stated, _| stated),
            );
        let (status, updated) = call(
            &router,
            "PUT",
            &uri,
            Some(slot_with_prompt(&slot_name, prompt(max_retries, extra))),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateSlot to answer 200, got {status} {updated:?}"
        );

        let reported = reported_prompt(&updated);
        let reported_attempts = member(&reported, "promptAttemptsSpecification");
        for (name, _, expected) in &attempts {
            assert_eq!(
                member(&member(&reported_attempts, name), "allowInterrupt"),
                json!(expected),
                "case {case:?}: UpdateSlot must report attempt {name} with allowInterrupt \
                 {expected}, got {reported_attempts:?}"
            );
            // The rest of the submitted entry is carried over as submitted too, so the
            // stored entry is the update's and not the one the create left behind.
            assert_eq!(
                member(&member(&reported_attempts, name), "allowedInputTypes"),
                json!({ "allowAudioInput": true, "allowDTMFInput": false }),
                "case {case:?}: UpdateSlot must report attempt {name} with the input types \
                 the request submitted, got {reported_attempts:?}"
            );
        }
        assert_eq!(
            reported_attempts
                .as_object()
                .map(|entries| entries.len())
                .unwrap_or_default(),
            attempts.len(),
            "case {case:?}: UpdateSlot must report the attempts the request submitted, got \
             {reported_attempts:?}"
        );

        // READ BACK — the settings are part of the stored record, so the read agrees.
        let (status, described) = call(&router, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeSlot to answer 200, got {status} {described:?}"
        );
        assert_eq!(
            reported_prompt(&described),
            reported,
            "case {case:?}: DescribeSlot must report the prompt UpdateSlot stored, got \
             {described:?}"
        );
    }
}

#[tokio::test]
async fn every_operation_that_stores_a_prompt_settles_its_barge_in_setting() {
    let router = emulator();
    let (bot_id, intent_id) = host_intent(&router, "BargeInEverywhereBot").await;

    // A composite slot's constituent sub slots each elicit their value with a prompt
    // specification of their own
    // (`smithy_query(query="shape",shape="SubSlotValueElicitationSetting")`), stored by
    // the same call that stores the slot.
    let case = "a constituent sub slot of a composite slot";
    let mut body = slot_with_prompt("Stay", prompt(1, supplied(Some(false))));
    body.as_object_mut()
        .expect("the body is a JSON object")
        .insert(
            "subSlotSetting".to_string(),
            json!({
                "expression": "Nights AND Beds",
                "slotSpecifications": {
                    "Nights": {
                        "slotTypeId": "AMAZON.Number",
                        "valueElicitationSetting": {
                            "promptSpecification": prompt(0, supplied(Some(false))),
                        },
                    },
                    "Beds": {
                        "slotTypeId": "AMAZON.Number",
                        "valueElicitationSetting": {
                            "promptSpecification": prompt(2, supplied(None)),
                        },
                    },
                },
            }),
        );
    let (status, created) = call(
        &router,
        "PUT",
        &slots_uri(&bot_id, "DRAFT", "en_US", &intent_id),
        Some(body),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateSlot to answer 200, got {status} {created:?}"
    );
    let slot_id = text(&created, "slotId");
    let (status, described) = call(
        &router,
        "GET",
        &slot_uri(&bot_id, "DRAFT", "en_US", &intent_id, &slot_id),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeSlot to answer 200, got {status} {described:?}"
    );
    for (reader, document) in [("CreateSlot", &created), ("DescribeSlot", &described)] {
        let specifications = member(&member(document, "subSlotSetting"), "slotSpecifications");
        for (sub_slot, retries, expected) in
            [("Nights", 0usize, false), ("Beds", 2, SERVICE_DEFAULT)]
        {
            let sub_prompt = member(
                &member(&member(&specifications, sub_slot), "valueElicitationSetting"),
                "promptSpecification",
            );
            assert_barge_in(
                &format!("{case}: {sub_slot}"),
                reader,
                &sub_prompt,
                retries,
                expected,
            );
        }
    }

    // An intent's confirmation prompt is a prompt specification the same service stores
    // (`smithy_query(query="shape",shape="IntentConfirmationSetting")`).
    let case = "an intent's confirmation prompt";
    let (status, confirmed) = call(
        &router,
        "PUT",
        &intents_uri(&bot_id, "DRAFT", "en_US"),
        Some(intent_body(
            "ConfirmBooking",
            json!({
                "intentConfirmationSetting": {
                    "promptSpecification": prompt(1, supplied(Some(false))),
                    "declinationResponse": {
                        "messageGroups": [{
                            "message": { "plainTextMessage": { "value": "Cancelled." } },
                        }],
                    },
                },
            }),
        )),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateIntent to answer 200, got {status} {confirmed:?}"
    );
    let confirmation_prompt = |intent: &Value| {
        member(
            &member(intent, "intentConfirmationSetting"),
            "promptSpecification",
        )
    };
    assert_barge_in(
        case,
        "CreateIntent",
        &confirmation_prompt(&confirmed),
        1,
        false,
    );
    let confirm_intent_id = text(&confirmed, "intentId");
    let (status, read_back) = call(
        &router,
        "GET",
        &intent_uri(&bot_id, "DRAFT", "en_US", &confirm_intent_id),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeIntent to answer 200, got {status} {read_back:?}"
    );
    assert_eq!(
        confirmation_prompt(&read_back),
        confirmation_prompt(&confirmed),
        "case {case:?}: DescribeIntent must report the prompt CreateIntent stored, got \
         {read_back:?}"
    );
}
