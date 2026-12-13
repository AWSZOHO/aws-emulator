// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `UpdateSlot`.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves
//! on its socket, so the restJson1 routing, the modelled constraints and the error
//! envelopes are exercised exactly as a client sees them. The harness, the bot/locale
//! setup and the intent, slot type and slot helpers are the other suites', reused rather
//! than copied.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one case:
//!
//! * an update REPLACES the stored slot record with the members the request carries —
//!   what the request leaves out the updated slot no longer carries — while the slot's
//!   identity (its id, the intent it lives in, when it was created) stays as it was, so a
//!   later `DescribeSlot` and `ListSlots` report exactly what the update stored;
//! * every resource the write has to resolve is resolved BEFORE anything is written: the
//!   parent chain of the request path, the slot the path names, and the slot type the new
//!   settings reference, each refused with this service's precondition failure and the
//!   sentence that states which of the two was absent, leaving the stored slot untouched;
//! * the constraints a create enforces on these members — a slot name unique in the
//!   intent, multiple values only in the one locale that allows them — bound an update
//!   too.

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{call, emulator, error_code, member, seconds, text};
use crate::intents_and_builds::{create_intent, intent_body};
use crate::slot_type::{create_slot_type, host_locale, slot_type_body};
use crate::slots::{listed_slot_names, slot_body, slot_uri, slots_uri};

/// The members `UpdateSlot` and `DescribeSlot` both report straight off the stored
/// record, so a replacement is observable through either reader.
const REPLACED_MEMBERS: [&str; 5] = [
    "slotName",
    "description",
    "slotTypeId",
    "obfuscationSetting",
    "multipleValuesSetting",
];

/// One sample utterance, which every intent these tests create carries.
fn utterance() -> Value {
    json!({ "sampleUtterances": [{ "utterance": "I want to order a pizza" }] })
}

/// Create a slot of `intent_id` and return its minted id.
async fn create_slot(
    router: &MultiServiceRouter,
    bot_id: &str,
    locale_id: &str,
    intent_id: &str,
    body: &Value,
) -> String {
    let (status, created) = call(
        router,
        "PUT",
        &slots_uri(bot_id, "DRAFT", locale_id, intent_id),
        Some(body.clone()),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateSlot {body:?}: expected 200, got {status} {created:?}"
    );
    text(&created, "slotId")
}

#[tokio::test]
async fn an_update_replaces_the_stored_slot_and_every_reader_reports_it() {
    let router = emulator();
    let bot_id = host_locale(&router, "SlotUpdateBot", "en_US").await;
    let intent_id = create_intent(
        &router,
        &bot_id,
        "en_US",
        &intent_body("OrderPizza", utterance()),
    )
    .await;
    let slot_type_id = create_slot_type(
        &router,
        &bot_id,
        "en_US",
        &slot_type_body("PizzaSize", json!({})),
    )
    .await;

    let created_body = slot_body(
        "Size",
        json!({
            "slotTypeId": slot_type_id,
            "description": "the size of the pizza",
            "obfuscationSetting": { "obfuscationSettingType": "DefaultObfuscation" },
        }),
    );
    let (status, created) = call(
        &router,
        "PUT",
        &slots_uri(&bot_id, "DRAFT", "en_US", &intent_id),
        Some(created_body.clone()),
    )
    .await;
    assert_eq!(status, 200, "the slot must be created, got {status} {created:?}");
    let slot_id = text(&created, "slotId");
    let created_at = seconds(&created, "creationDateTime");
    let uri = slot_uri(&bot_id, "DRAFT", "en_US", &intent_id, &slot_id);

    // Each row is a complete new set of settings for the same slot. They differ in the
    // name, in which optional members they carry at all (so a member the previous row set
    // has to disappear), in the KIND of slot type reference (a custom one of the locale, a
    // built-in one, none), and in what the slot elicits.
    let rows: Vec<(&str, Value)> = vec![
        (
            "a rename, keeping every other member",
            slot_body(
                "PizzaSize",
                json!({
                    "slotTypeId": slot_type_id,
                    "description": "the size of the pizza",
                    "obfuscationSetting": { "obfuscationSettingType": "DefaultObfuscation" },
                }),
            ),
        ),
        (
            "a built-in slot type and no description",
            slot_body("PizzaSize", json!({ "slotTypeId": "AMAZON.Number" })),
        ),
        (
            "another built-in slot type, with a new description",
            slot_body(
                "Quantity",
                json!({ "slotTypeId": "AMAZON.AlphaNumeric", "description": "how many" }),
            ),
        ),
        (
            "no slot type reference at all",
            slot_body("Quantity", json!({})),
        ),
        (
            "multiple values, which the en_US locale allows",
            slot_body(
                "Toppings",
                json!({
                    "slotTypeId": "AMAZON.AlphaNumeric",
                    "multipleValuesSetting": { "allowMultipleValues": true },
                }),
            ),
        ),
        (
            "an optional slot, which elicits nothing",
            json!({
                "slotName": "Note",
                "valueElicitationSetting": { "slotConstraint": "Optional" },
            }),
        ),
        (
            "back to the name and the custom slot type it was created under",
            created_body.clone(),
        ),
    ];

    for (case, request) in rows {
        let (status, updated) = call(&router, "PUT", &uri, Some(request.clone())).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateSlot to answer 200, got {status} {updated:?}"
        );
        for name in REPLACED_MEMBERS {
            assert_eq!(
                member(&updated, name),
                member(&request, name),
                "case {case:?}: UpdateSlot must report the stored {name}, got {updated:?}"
            );
        }
        assert_eq!(
            member(&updated, "valueElicitationSetting")
                .get("slotConstraint")
                .cloned()
                .unwrap_or(Value::Null),
            member(&request, "valueElicitationSetting")
                .get("slotConstraint")
                .cloned()
                .unwrap_or(Value::Null),
            "case {case:?}: UpdateSlot must report the stored slotConstraint, got {updated:?}"
        );
        // The slot's identity is not the request's to change.
        assert_eq!(
            text(&updated, "slotId"),
            slot_id,
            "case {case:?}: UpdateSlot must keep the slot's id, got {updated:?}"
        );
        assert_eq!(
            text(&updated, "intentId"),
            intent_id,
            "case {case:?}: UpdateSlot must keep the intent the slot lives in, got {updated:?}"
        );
        assert_eq!(
            text(&updated, "botId"),
            bot_id,
            "case {case:?}: UpdateSlot must keep the bot the slot lives in, got {updated:?}"
        );
        assert_eq!(
            text(&updated, "localeId"),
            "en_US",
            "case {case:?}: UpdateSlot must keep the locale the slot lives in, got {updated:?}"
        );
        assert!(
            (seconds(&updated, "creationDateTime") - created_at).abs() < 1e-3,
            "case {case:?}: creationDateTime must stay the one the create recorded \
             ({created_at}), got {updated:?}"
        );
        assert!(
            seconds(&updated, "lastUpdatedDateTime") >= created_at,
            "case {case:?}: lastUpdatedDateTime must not precede creationDateTime, got \
             {updated:?}"
        );

        // READ BACK — the stored record, member for member.
        let (status, described) = call(&router, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeSlot to answer 200, got {status} {described:?}"
        );
        for name in REPLACED_MEMBERS {
            assert_eq!(
                member(&described, name),
                member(&request, name),
                "case {case:?}: DescribeSlot must report what the update stored for \
                 {name}, got {described:?}"
            );
        }
        assert_eq!(
            member(&described, "valueElicitationSetting"),
            member(&updated, "valueElicitationSetting"),
            "case {case:?}: DescribeSlot must report the elicitation setting UpdateSlot \
             stored, got {described:?}"
        );
        assert_eq!(
            member(&described, "lastUpdatedDateTime"),
            member(&updated, "lastUpdatedDateTime"),
            "case {case:?}: DescribeSlot must report the update's lastUpdatedDateTime, \
             got {described:?}"
        );
        // The update replaced one record rather than adding another.
        let listed = listed_slot_names(&router, &bot_id, "en_US", &intent_id).await;
        assert_eq!(
            listed,
            vec![text(&request, "slotName")],
            "case {case:?}: ListSlots must report the one updated slot, got {listed:?}"
        );
    }
}

#[tokio::test]
async fn an_update_refuses_every_request_path_that_does_not_resolve() {
    let router = emulator();
    let bot_id = host_locale(&router, "SlotUpdateScopeBot", "en_US").await;
    let other_bot_id = host_locale(&router, "OtherSlotUpdateScopeBot", "en_US").await;
    let intent_id = create_intent(
        &router,
        &bot_id,
        "en_US",
        &intent_body("OrderPizza", utterance()),
    )
    .await;
    let sibling_id = create_intent(
        &router,
        &bot_id,
        "en_US",
        &intent_body("CancelOrder", utterance()),
    )
    .await;
    let other_intent_id = create_intent(
        &router,
        &other_bot_id,
        "en_US",
        &intent_body("OrderPizza", utterance()),
    )
    .await;
    let slot_id = create_slot(
        &router,
        &bot_id,
        "en_US",
        &intent_id,
        &slot_body("Size", json!({ "slotTypeId": "AMAZON.Number" })),
    )
    .await;
    // A slot of the sibling intent, deleted again: an id that was minted and is now gone
    // names no slot, exactly as an id never minted does.
    let deleted_id = create_slot(
        &router,
        &bot_id,
        "en_US",
        &sibling_id,
        &slot_body("Doomed", json!({})),
    )
    .await;
    let (status, _) = call(
        &router,
        "DELETE",
        &slot_uri(&bot_id, "DRAFT", "en_US", &sibling_id, &deleted_id),
        None,
    )
    .await;
    assert_eq!(status, 204, "the slot must be deleted, got {status}");

    // Rows differ in WHICH identifier of the path resolves to nothing. The sentence the
    // service states names the kind of thing that was absent: the parent the slot hangs
    // off, or the slot the path names.
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a slot id never minted",
            slot_uri(&bot_id, "DRAFT", "en_US", &intent_id, "ABCDEFGHIJ"),
            state::RESOURCE_NOT_FOUND_MESSAGE,
        ),
        (
            "a slot a delete has already taken away",
            slot_uri(&bot_id, "DRAFT", "en_US", &sibling_id, &deleted_id),
            state::RESOURCE_NOT_FOUND_MESSAGE,
        ),
        (
            "a slot of another intent of the same locale",
            slot_uri(&bot_id, "DRAFT", "en_US", &sibling_id, &slot_id),
            state::RESOURCE_NOT_FOUND_MESSAGE,
        ),
        (
            "a slot of another bot's intent",
            slot_uri(&other_bot_id, "DRAFT", "en_US", &other_intent_id, &slot_id),
            state::RESOURCE_NOT_FOUND_MESSAGE,
        ),
        (
            "an intent id never minted",
            slot_uri(&bot_id, "DRAFT", "en_US", "ABCDEFGHIJ", &slot_id),
            state::PARENT_RESOURCE_NOT_FOUND_MESSAGE,
        ),
        (
            "an intent of another bot",
            slot_uri(&bot_id, "DRAFT", "en_US", &other_intent_id, &slot_id),
            state::PARENT_RESOURCE_NOT_FOUND_MESSAGE,
        ),
        (
            "a locale the bot does not have",
            slot_uri(&bot_id, "DRAFT", "nl_NL", &intent_id, &slot_id),
            state::PARENT_RESOURCE_NOT_FOUND_MESSAGE,
        ),
        (
            "a bot id never minted",
            slot_uri("ZZZZZZZZZZ", "DRAFT", "en_US", &intent_id, &slot_id),
            state::PARENT_RESOURCE_NOT_FOUND_MESSAGE,
        ),
    ];

    for (case, uri, expected) in rows {
        let (status, refused) = call(
            &router,
            "PUT",
            &uri,
            Some(slot_body("Renamed", json!({ "description": "new" }))),
        )
        .await;
        assert_eq!(
            status, 412,
            "case {case:?}: expected UpdateSlot to refuse with 412, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "PreconditionFailedException",
            "case {case:?}: expected PreconditionFailedException, got {refused:?}"
        );
        let message = text(&refused, "message");
        assert_eq!(
            message, expected,
            "case {case:?}: expected the service's sentence for what was absent, got \
             {message:?}"
        );
        // Neither sentence has a variable part, so nothing the request carried reaches it.
        assert!(
            !message.contains(&slot_id) && !message.contains("Renamed"),
            "case {case:?}: the sentence names no identifier, got {message:?}"
        );
    }

    // Every refusal left the stored slot exactly as the create left it.
    let (status, described) = call(
        &router,
        "GET",
        &slot_uri(&bot_id, "DRAFT", "en_US", &intent_id, &slot_id),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "the stored slot must still be readable, got {status} {described:?}"
    );
    assert_eq!(
        text(&described, "slotName"),
        "Size",
        "a refused update must leave the stored slot as it was, got {described:?}"
    );
    assert_eq!(
        member(&described, "description"),
        Value::Null,
        "a refused update must write nothing, got {described:?}"
    );
}

#[tokio::test]
async fn an_update_bounds_the_references_and_the_settings_it_stores() {
    let router = emulator();
    let bot_id = host_locale(&router, "SlotUpdateRuleBot", "en_US").await;
    let other_bot_id = host_locale(&router, "OtherSlotUpdateRuleBot", "en_US").await;
    // A second locale of the same bot: a slot type defined there is a reference that
    // exists in the store but not where the slot lives, and a slot of it is one the
    // multiple-values restriction applies to.
    let (status, created) = call(
        &router,
        "PUT",
        &format!("/bots/{bot_id}/botversions/DRAFT/botlocales"),
        Some(json!({ "localeId": "de_DE", "nluIntentConfidenceThreshold": 0.4 })),
    )
    .await;
    assert_eq!(status, 202, "the second locale must be created, got {created:?}");

    let intent_id = create_intent(
        &router,
        &bot_id,
        "en_US",
        &intent_body("OrderPizza", utterance()),
    )
    .await;
    let elsewhere = create_slot_type(
        &router,
        &bot_id,
        "de_DE",
        &slot_type_body("PizzaSize", json!({})),
    )
    .await;
    let other_bots = create_slot_type(
        &router,
        &other_bot_id,
        "en_US",
        &slot_type_body("PizzaSize", json!({})),
    )
    .await;
    let slot_id = create_slot(
        &router,
        &bot_id,
        "en_US",
        &intent_id,
        &slot_body("Size", json!({ "slotTypeId": "AMAZON.Number" })),
    )
    .await;
    let sibling_slot = create_slot(
        &router,
        &bot_id,
        "en_US",
        &intent_id,
        &slot_body("Quantity", json!({})),
    )
    .await;
    assert_ne!(sibling_slot, slot_id, "the two slots are separate records");
    let uri = slot_uri(&bot_id, "DRAFT", "en_US", &intent_id, &slot_id);

    // A new slot type reference is resolved against the locale the slot lives in, so one
    // that satisfies every modelled constraint and still resolves to nothing is refused.
    let unresolvable: Vec<(&str, String)> = vec![
        ("an id no slot type was ever minted under", "ZZZZZZZZZZ".to_string()),
        ("a one-character id, the modelled minimum length", "Z".to_string()),
        (
            "the id of a slot type of another locale of the same bot",
            elsewhere.clone(),
        ),
        ("the id of a slot type of another bot", other_bots.clone()),
        (
            "an id that resolves to a resource of another kind",
            intent_id.clone(),
        ),
    ];
    for (case, slot_type_id) in unresolvable {
        let (status, refused) = call(
            &router,
            "PUT",
            &uri,
            Some(slot_body("Size", json!({ "slotTypeId": slot_type_id }))),
        )
        .await;
        assert_eq!(
            status, 412,
            "case {case:?}: expected UpdateSlot to refuse with 412, got {status} {refused:?}"
        );
        assert_eq!(
            text(&refused, "message"),
            state::PARENT_RESOURCE_NOT_FOUND_MESSAGE,
            "case {case:?}: expected the service's one precondition sentence, got {refused:?}"
        );
        let (status, described) = call(&router, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the stored slot must still be readable, got {described:?}"
        );
        assert_eq!(
            text(&described, "slotTypeId"),
            "AMAZON.Number",
            "case {case:?}: a refused update must leave the stored reference as it was, \
             got {described:?}"
        );
    }

    // The new name has to stay unique in the intent that contains the slot; the slot's
    // own name is not a clash.
    let (status, refused) = call(
        &router,
        "PUT",
        &uri,
        Some(slot_body("Quantity", json!({ "slotTypeId": "AMAZON.Number" }))),
    )
    .await;
    assert_eq!(
        status, 400,
        "a rename onto a sibling's name must be refused, got {status} {refused:?}"
    );
    assert_eq!(
        error_code(&refused),
        "ValidationException",
        "expected ValidationException, got {refused:?}"
    );
    assert_eq!(
        text(&refused, "message"),
        state::name_already_exists(state::SLOT_RESOURCE_LABEL, "Quantity"),
        "expected the service's name-in-use sentence, got {refused:?}"
    );
    let (status, kept) = call(
        &router,
        "PUT",
        &uri,
        Some(slot_body("Size", json!({ "description": "unchanged name" }))),
    )
    .await;
    assert_eq!(
        status, 200,
        "an update keeping the slot's own name must be accepted, got {status} {kept:?}"
    );

    // "Multiple value slots are only available in the en-US locale": the restriction is
    // on the locale the slot lives in, whichever operation stores the setting.
    let de_intent = create_intent(
        &router,
        &bot_id,
        "de_DE",
        &intent_body("OrderPizza", utterance()),
    )
    .await;
    let de_slot = create_slot(
        &router,
        &bot_id,
        "de_DE",
        &de_intent,
        &slot_body("Groesse", json!({})),
    )
    .await;
    let de_uri = slot_uri(&bot_id, "DRAFT", "de_DE", &de_intent, &de_slot);
    let rows: Vec<(&str, &str, String, u16)> = vec![
        (
            "multiple values in the locale that allows them",
            "en_US",
            uri.clone(),
            200,
        ),
        (
            "multiple values in any other locale",
            "de_DE",
            de_uri.clone(),
            400,
        ),
    ];
    for (case, locale_id, target, expected_status) in rows {
        let (status, answered) = call(
            &router,
            "PUT",
            &target,
            Some(slot_body(
                "Size",
                json!({ "multipleValuesSetting": { "allowMultipleValues": true } }),
            )),
        )
        .await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected UpdateSlot in {locale_id} to answer \
             {expected_status}, got {status} {answered:?}"
        );
        if expected_status == 400 {
            assert_eq!(
                error_code(&answered),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {answered:?}"
            );
            assert!(
                text(&answered, "message").contains(state::MULTIPLE_VALUES_LOCALE_ID),
                "case {case:?}: the refusal must name the locale that allows multiple \
                 values, got {answered:?}"
            );
            // The refusal wrote nothing.
            let (status, described) = call(&router, "GET", &target, None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the stored slot must still be readable, got {described:?}"
            );
            assert_eq!(
                member(&described, "multipleValuesSetting"),
                Value::Null,
                "case {case:?}: a refused update must write nothing, got {described:?}"
            );
            assert_eq!(
                text(&described, "slotName"),
                "Groesse",
                "case {case:?}: a refused update must leave the stored name, got \
                 {described:?}"
            );
        }
    }
}
