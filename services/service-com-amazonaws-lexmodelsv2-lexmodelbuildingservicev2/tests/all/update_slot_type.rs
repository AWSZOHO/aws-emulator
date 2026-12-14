// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `UpdateSlotType`.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves
//! on its socket, so the restJson1 routing, the modelled constraints and the error
//! envelopes are exercised exactly as a client sees them. The harness, the bot/locale
//! setup and the slot type and slot helpers are the other suites', reused rather than
//! copied.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one case:
//!
//! * an update REPLACES the stored slot type definition with the members the request
//!   carries — what the request leaves out the updated slot type no longer carries —
//!   while its identity (its id, the locale it is defined in, when it was created) stays
//!   as it was, so a later `DescribeSlotType` and `ListSlotTypes` report exactly what the
//!   update stored;
//! * every resource the write has to resolve is resolved BEFORE anything is written: the
//!   locale of the request path and the slot type the path names, each refused with this
//!   service's precondition failure and the sentence stating which of the two was absent,
//!   leaving the stored slot type untouched;
//! * the constraints a create enforces on these members — a slot type name unique in the
//!   locale, a parent signature the service supports — bound an update too.

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{call, emulator, error_code, member, seconds, text};
use crate::slot_type::{create_slot_type, host_locale, slot_type_body, slot_type_uri, slot_types_uri};

/// The members `UpdateSlotType` and `DescribeSlotType` both report straight off the
/// stored record, so a replacement is observable through either reader.
const REPLACED_MEMBERS: [&str; 5] = [
    "slotTypeName",
    "description",
    "slotTypeValues",
    "valueSelectionSetting",
    "parentSlotTypeSignature",
];

/// One `slotTypeValues` entry: a sample value and, when any are given, its synonyms.
fn value(sample: &str, synonyms: &[&str]) -> Value {
    let mut entry = json!({ "sampleValue": { "value": sample } });
    if !synonyms.is_empty() {
        entry["synonyms"] = synonyms.iter().map(|value| json!({ "value": value })).collect();
    }
    entry
}

/// The `slotTypeNames` `ListSlotTypes` reports for one locale.
async fn listed_names(router: &MultiServiceRouter, bot_id: &str, locale_id: &str) -> Vec<String> {
    let (status, listed) = call(
        router,
        "POST",
        &slot_types_uri(bot_id, "DRAFT", locale_id),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected ListSlotTypes to answer 200, got {status} {listed:?}"
    );
    member(&listed, "slotTypeSummaries")
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| text(entry, "slotTypeName"))
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn an_update_replaces_the_stored_slot_type_and_every_reader_reports_it() {
    let router = emulator();
    let bot_id = host_locale(&router, "SlotTypeUpdateBot", "en_US").await;
    let created_body = slot_type_body(
        "RoomKind",
        json!({
            "description": "kinds of room",
            "slotTypeValues": [value("single", &[])],
            "valueSelectionSetting": { "resolutionStrategy": "OriginalValue" },
        }),
    );
    let slot_type_id = create_slot_type(&router, &bot_id, "en_US", &created_body).await;
    let uri = slot_type_uri(&bot_id, "DRAFT", "en_US", &slot_type_id);
    let (status, described) = call(&router, "GET", &uri, None).await;
    assert_eq!(
        status, 200,
        "the created slot type must be readable, got {status} {described:?}"
    );
    let created_at = seconds(&described, "creationDateTime");

    // Each row is a complete new definition of the same slot type. They differ in the
    // name, in which optional members they carry at all (so a member the previous row set
    // has to disappear), in how many values they enumerate and whether those carry
    // synonyms, and in the resolution strategy — every member the modelled
    // `SlotValueResolutionStrategy` enum admits
    // (`smithy_query(query="shape",shape="SlotValueResolutionStrategy")`:
    // OriginalValue | TopResolution | Concatenation).
    let rows: Vec<(&str, Value)> = vec![
        (
            "more values, synonyms added, and another strategy",
            slot_type_body(
                "RoomKind",
                json!({
                    "description": "kinds of room offered",
                    "slotTypeValues": [
                        value("single", &["one bed"]),
                        value("double", &[]),
                        value("suite", &["apartment", "penthouse"]),
                    ],
                    "valueSelectionSetting": { "resolutionStrategy": "TopResolution" },
                }),
            ),
        ),
        (
            "a rename, the third strategy, and no description at all",
            slot_type_body(
                "RoomChoice",
                json!({
                    "slotTypeValues": [value("single", &[]), value("double", &[])],
                    "valueSelectionSetting": { "resolutionStrategy": "Concatenation" },
                }),
            ),
        ),
        (
            "one value again, with a regex filter beside the strategy",
            slot_type_body(
                "RoomChoice",
                json!({
                    "description": "one value only",
                    "slotTypeValues": [value("suite", &["apartment"])],
                    "valueSelectionSetting": {
                        "resolutionStrategy": "OriginalValue",
                        "regexFilter": { "pattern": "[A-Za-z]+" },
                    },
                }),
            ),
        ),
        (
            "a parent signature the service supports, and no values",
            slot_type_body(
                "RoomChoice",
                json!({
                    "parentSlotTypeSignature": state::SUPPORTED_PARENT_SLOT_TYPE_SIGNATURE,
                    "valueSelectionSetting": { "resolutionStrategy": "TopResolution" },
                }),
            ),
        ),
        (
            "back to the definition the create stored",
            created_body.clone(),
        ),
    ];

    for (case, request) in rows {
        let (status, updated) = call(&router, "PUT", &uri, Some(request.clone())).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected UpdateSlotType to answer 202, got {status} {updated:?}"
        );
        for name in REPLACED_MEMBERS {
            assert_eq!(
                member(&updated, name),
                member(&request, name),
                "case {case:?}: UpdateSlotType must report the stored {name}, got {updated:?}"
            );
        }
        // The slot type's identity is not the request's to change.
        assert_eq!(
            text(&updated, "slotTypeId"),
            slot_type_id,
            "case {case:?}: UpdateSlotType must keep the slot type's id, got {updated:?}"
        );
        assert_eq!(
            text(&updated, "localeId"),
            "en_US",
            "case {case:?}: UpdateSlotType must keep the locale it is defined in, got \
             {updated:?}"
        );
        assert_eq!(
            text(&updated, "botId"),
            bot_id,
            "case {case:?}: UpdateSlotType must keep the bot it is defined in, got {updated:?}"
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
            "case {case:?}: expected DescribeSlotType to answer 200, got {status} {described:?}"
        );
        for name in REPLACED_MEMBERS {
            assert_eq!(
                member(&described, name),
                member(&request, name),
                "case {case:?}: DescribeSlotType must report what the update stored for \
                 {name}, got {described:?}"
            );
        }
        assert_eq!(
            member(&described, "lastUpdatedDateTime"),
            member(&updated, "lastUpdatedDateTime"),
            "case {case:?}: DescribeSlotType must report the update's lastUpdatedDateTime, \
             got {described:?}"
        );
        // The update replaced one record rather than adding another.
        let listed = listed_names(&router, &bot_id, "en_US").await;
        assert_eq!(
            listed,
            vec![text(&request, "slotTypeName")],
            "case {case:?}: ListSlotTypes must report the one updated slot type, got \
             {listed:?}"
        );
    }
}

#[tokio::test]
async fn an_update_that_names_no_selection_setting_settles_on_the_documented_default() {
    let router = emulator();
    let bot_id = host_locale(&router, "SlotTypeUpdateDefaultBot", "en_US").await;
    let slot_type_id = create_slot_type(
        &router,
        &bot_id,
        "en_US",
        &slot_type_body(
            "RoomKind",
            json!({
                "slotTypeValues": [value("single", &[])],
                "valueSelectionSetting": { "resolutionStrategy": "TopResolution" },
            }),
        ),
    )
    .await;
    let uri = slot_type_uri(&bot_id, "DRAFT", "en_US", &slot_type_id);
    let (status, updated) = call(
        &router,
        "PUT",
        &uri,
        Some(slot_type_body(
            "RoomKind",
            json!({ "slotTypeValues": [value("double", &[])] }),
        )),
    )
    .await;
    assert_eq!(
        status, 202,
        "expected UpdateSlotType to answer 202, got {status} {updated:?}"
    );
    let expected = json!({ "resolutionStrategy": state::DEFAULT_RESOLUTION_STRATEGY });
    assert_eq!(
        member(&updated, "valueSelectionSetting"),
        expected,
        "an update naming no valueSelectionSetting must report the documented default, \
         got {updated:?}"
    );
    let (status, described) = call(&router, "GET", &uri, None).await;
    assert_eq!(
        status, 200,
        "expected DescribeSlotType to answer 200, got {status} {described:?}"
    );
    assert_eq!(
        member(&described, "valueSelectionSetting"),
        expected,
        "DescribeSlotType must report what the update stored, got {described:?}"
    );
}

#[tokio::test]
async fn an_update_refuses_every_request_path_that_does_not_resolve() {
    let router = emulator();
    let bot_id = host_locale(&router, "SlotTypeUpdateScopeBot", "en_US").await;
    let other_bot_id = host_locale(&router, "OtherSlotTypeUpdateScopeBot", "en_US").await;
    let slot_type_id = create_slot_type(
        &router,
        &bot_id,
        "en_US",
        &slot_type_body("RoomKind", json!({ "description": "kinds of room" })),
    )
    .await;
    // A slot type deleted again: an id that was minted and is now gone names no slot
    // type, exactly as an id never minted does.
    let deleted_id = create_slot_type(
        &router,
        &bot_id,
        "en_US",
        &slot_type_body("Doomed", json!({})),
    )
    .await;
    let (status, _) = call(
        &router,
        "DELETE",
        &slot_type_uri(&bot_id, "DRAFT", "en_US", &deleted_id),
        None,
    )
    .await;
    assert_eq!(status, 204, "the slot type must be deleted, got {status}");

    // Rows differ in WHICH identifier of the path resolves to nothing. The sentence the
    // service states names the kind of thing that was absent: the parent the slot type is
    // defined in, or the slot type the path names.
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a slot type id never minted",
            slot_type_uri(&bot_id, "DRAFT", "en_US", "ABCDEFGHIJ"),
            state::RESOURCE_NOT_FOUND_MESSAGE,
        ),
        (
            "a slot type a delete has already taken away",
            slot_type_uri(&bot_id, "DRAFT", "en_US", &deleted_id),
            state::RESOURCE_NOT_FOUND_MESSAGE,
        ),
        (
            "a slot type of another bot's locale",
            slot_type_uri(&other_bot_id, "DRAFT", "en_US", &slot_type_id),
            state::RESOURCE_NOT_FOUND_MESSAGE,
        ),
        (
            "a locale the bot does not have",
            slot_type_uri(&bot_id, "DRAFT", "nl_NL", &slot_type_id),
            state::PARENT_RESOURCE_NOT_FOUND_MESSAGE,
        ),
        (
            "a bot id never minted",
            slot_type_uri("ZZZZZZZZZZ", "DRAFT", "en_US", &slot_type_id),
            state::PARENT_RESOURCE_NOT_FOUND_MESSAGE,
        ),
    ];

    for (case, target, expected) in rows {
        let (status, refused) = call(
            &router,
            "PUT",
            &target,
            Some(slot_type_body("Renamed", json!({ "description": "new" }))),
        )
        .await;
        assert_eq!(
            status, 412,
            "case {case:?}: expected UpdateSlotType to refuse with 412, got {status} \
             {refused:?}"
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
    }

    // Every refusal left the stored slot type exactly as the create left it.
    let (status, described) = call(
        &router,
        "GET",
        &slot_type_uri(&bot_id, "DRAFT", "en_US", &slot_type_id),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "the stored slot type must still be readable, got {status} {described:?}"
    );
    assert_eq!(
        text(&described, "slotTypeName"),
        "RoomKind",
        "a refused update must leave the stored slot type as it was, got {described:?}"
    );
    assert_eq!(
        text(&described, "description"),
        "kinds of room",
        "a refused update must write nothing, got {described:?}"
    );
}

#[tokio::test]
async fn an_update_bounds_the_name_and_the_parent_signature_it_stores() {
    let router = emulator();
    let bot_id = host_locale(&router, "SlotTypeUpdateRuleBot", "en_US").await;
    let slot_type_id = create_slot_type(
        &router,
        &bot_id,
        "en_US",
        &slot_type_body("RoomKind", json!({ "description": "kinds of room" })),
    )
    .await;
    let sibling = create_slot_type(
        &router,
        &bot_id,
        "en_US",
        &slot_type_body("BedKind", json!({})),
    )
    .await;
    assert_ne!(sibling, slot_type_id, "the two slot types are separate records");
    let uri = slot_type_uri(&bot_id, "DRAFT", "en_US", &slot_type_id);

    // The new name has to stay unique in the locale that holds the slot type; the slot
    // type's own name is not a clash.
    let (status, refused) = call(
        &router,
        "PUT",
        &uri,
        Some(slot_type_body("BedKind", json!({}))),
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
        state::name_already_exists(state::SLOT_TYPE_RESOURCE_LABEL, "BedKind"),
        "expected the service's name-in-use sentence, got {refused:?}"
    );
    let (status, kept) = call(
        &router,
        "PUT",
        &uri,
        Some(slot_type_body("RoomKind", json!({ "description": "unchanged name" }))),
    )
    .await;
    assert_eq!(
        status, 202,
        "an update keeping the slot type's own name must be accepted, got {status} {kept:?}"
    );

    // A parent signature the service does not support is refused, whichever write stores
    // it, and the refusal writes nothing.
    let (status, refused) = call(
        &router,
        "PUT",
        &uri,
        Some(slot_type_body(
            "RoomKind",
            json!({ "parentSlotTypeSignature": "AMAZON.Number" }),
        )),
    )
    .await;
    assert_eq!(
        status, 400,
        "an unsupported parent signature must be refused, got {status} {refused:?}"
    );
    assert_eq!(
        error_code(&refused),
        "ValidationException",
        "expected ValidationException, got {refused:?}"
    );
    let (status, described) = call(&router, "GET", &uri, None).await;
    assert_eq!(
        status, 200,
        "the stored slot type must still be readable, got {status} {described:?}"
    );
    assert_eq!(
        member(&described, "parentSlotTypeSignature"),
        Value::Null,
        "a refused update must write nothing, got {described:?}"
    );
    assert_eq!(
        text(&described, "description"),
        "unchanged name",
        "the accepted update's description must still be the stored one, got {described:?}"
    );
}
