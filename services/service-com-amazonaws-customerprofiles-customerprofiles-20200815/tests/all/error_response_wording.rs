// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHAT a refused request is answered with: the status, the error shape
//! and the SENTENCE each operation words its refusal in.
//!
//! The rule under test: an error response's HTTP status, its error class and its message are
//! part of the API contract, so each operation answers the status and class the service
//! classifies that failure as, and the message that operation words it in — its fixed text
//! exactly, with only the request's own values (the URI labels and body members it carried)
//! filling the variable slots. Two operations addressing the same resource may word the same
//! absence differently, so each is asserted for the operation that answers it rather than for
//! the resource.
//!
//! Each rule is asserted over a SET of inputs, the rows differing along what the rule
//! generalises over — the identifier's shape and length, the intent type, the bound broken,
//! the standard object type named — and the recorded case is one row among them. Every case
//! goes through the real router, so what is asserted is the wire behaviour a client sees; the
//! HTTP plumbing and the create helpers are this crate's one test harness, in
//! `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use service_com_amazonaws_customerprofiles_customerprofiles_20200815::ops::types::INTENT_TYPE_VALUES;
use service_com_amazonaws_customerprofiles_customerprofiles_20200815::state::{
    standard_object_type_names, INTENT_DOMAIN_DEFAULT,
};

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};
use crate::profile_objects::put_object_type;

/// The error shape a client-input failure is answered as (HTTP 400).
const BAD_REQUEST: &str = "BadRequestException";

/// The error shape a missing resource is answered as (HTTP 404).
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The `DomainName`s every table below addresses, spanning what the modelled `name` type
/// admits: `@length(min: 1, max: 64)` with `@pattern ^[a-zA-Z0-9_-]+$`
/// (`smithy_query(query="operation", operation="GetIntentDefinition")`), so the rows carry
/// the shortest and the longest name a request may carry at all beside the ordinary ones.
fn domain_names() -> Vec<(&'static str, String)> {
    vec![
        ("an ordinary name", "wordingdom".to_string()),
        ("a name carrying a hyphen and digits", "probe-dom-9".to_string()),
        ("a name carrying an underscore", "probe_dom".to_string()),
        ("the shortest name the model admits", "d".to_string()),
        ("the longest name the model admits", "d".repeat(64)),
    ]
}

/// The resource names every table addressing a resource OF a domain uses, spanning the same
/// modelled `name` bounds.
fn resource_names() -> Vec<(&'static str, String)> {
    vec![
        ("an ordinary name", "Probe_Resource".to_string()),
        ("a name carrying a hyphen and digits", "probe-9".to_string()),
        ("the shortest name the model admits", "r".to_string()),
        ("the longest name the model admits", "r".repeat(64)),
    ]
}

/// One entry of a `PutIntentDefinition` request's `Intents` list: the union member that
/// configures `intent_type` (`smithy_query(query="shape", shape="IntentConfig")`), carrying
/// the one required member every configuration declares.
fn config(intent_type: &str, enabled: bool) -> Value {
    let member = match intent_type {
        "PRICE_SENSITIVITY" => "PriceSensitivityConfig",
        "WEB_SESSION_SUMMARY" => "WebSessionSummaryConfig",
        "UPGRADE_UPSELL_PROPENSITY" => "UpgradeUpsellPropensityConfig",
        "LAST_SEARCH_INTENT" => "LastSearchIntentConfig",
        other => panic!("case {other:?}: not a published intent type"),
    };
    json!({ member: { "Enabled": enabled } })
}

/// Assert the status, the error shape named in the `x-amzn-errortype` header and in the
/// body's discriminator, and the whole sentence of one refusal.
async fn assert_refused(
    emulator: &Emulator,
    case: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
    expected: (u16, &str, &str),
) {
    let (status, error_type, answered) = emulator.send_parts(method, path, body).await;
    let (expected_status, expected_shape, expected_message) = expected;
    assert_eq!(
        (status, error_type.as_str(), error_code(&answered)),
        (expected_status, expected_shape, expected_shape),
        "case {case:?} ({method} {path}): expected {expected_status} {expected_shape}, got \
         {status} {error_type:?} {answered:?}"
    );
    let stated = error_message(&answered);
    assert_eq!(
        stated, expected_message,
        "case {case:?} ({method} {path}): expected the message {expected_message:?}, got \
         {stated:?}"
    );
}

/// RULE: the intent-definition operations word an intent definition the domain does not hold
/// with one sentence naming BOTH identifiers the definition is addressed by — the domain and
/// the intent domain, each quoted — so the refusal says which domain lacked the definition.
#[tokio::test]
async fn an_absent_intent_definition_names_its_domain_and_intent_domain() {
    let emulator = Emulator::new();

    for (case, domain) in domain_names() {
        emulator.create_domain(&domain, 90).await;
        let expected_message = format!(
            "IntentDefinition not found for domain '{domain}' and intentDomain \
             '{INTENT_DOMAIN_DEFAULT}'."
        );
        let path = format!("/domains/{domain}/intents/{INTENT_DOMAIN_DEFAULT}");

        // The read of a definition the domain holds none of, and its delete, word the same
        // absence the same way.
        for method in ["GET", "DELETE"] {
            assert_refused(
                &emulator,
                case,
                method,
                &path,
                None,
                (404, NOT_FOUND, &expected_message),
            )
            .await;
        }

        // A definition that IS stored is served, and once it is deleted the same sentence
        // comes back — so the wording is reported from the store and not from the route.
        let (status, written) = emulator
            .send(
                "PUT",
                &path,
                Some(json!({ "Intents": [config("PRICE_SENSITIVITY", true)] })),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected PutIntentDefinition 200, got {status} {written:?}"
        );
        let (status, removed) = emulator.send("DELETE", &path, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteIntentDefinition 200, got {status} {removed:?}"
        );
        assert_refused(
            &emulator,
            case,
            "GET",
            &path,
            None,
            (404, NOT_FOUND, &expected_message),
        )
        .await;
    }
}

/// RULE: a write whose `Intents` list configures one intent type twice is refused 400
/// `BadRequestException` with one sentence naming the repeated type, quoted, and what the
/// request did with it.
#[tokio::test]
async fn a_repeated_intent_type_is_named_in_the_requests_own_words() {
    let emulator = Emulator::new();
    emulator.create_domain("dupdom", 90).await;
    let path = format!("/domains/dupdom/intents/{INTENT_DOMAIN_DEFAULT}");

    // Every type the model's `IntentType` enum declares, repeated — so the rule is asserted
    // on types the recorded case did not name.
    for repeated in INTENT_TYPE_VALUES {
        let expected_message = format!("Intent type '{repeated}' appears more than once in the request.");
        // The rows differ along where the repeat sits and whether the two entries agree.
        let lists: Vec<(String, Value)> = vec![
            (
                format!("{repeated} configured twice, identically"),
                json!({ "Intents": [config(repeated, true), config(repeated, true)] }),
            ),
            (
                format!("{repeated} configured twice, disagreeing"),
                json!({ "Intents": [config(repeated, true), config(repeated, false)] }),
            ),
            (
                format!("{repeated} repeated across another type"),
                json!({
                    "Intents": [
                        config(repeated, true),
                        config(
                            INTENT_TYPE_VALUES
                                .iter()
                                .find(|other| *other != repeated)
                                .expect("another published intent type"),
                            true,
                        ),
                        config(repeated, false),
                    ],
                }),
            ),
        ];
        for (case, request) in lists {
            assert_refused(
                &emulator,
                &case,
                "PUT",
                &path,
                Some(request),
                (400, BAD_REQUEST, &expected_message),
            )
            .await;
        }
    }

    // Nothing was stored by any refused write.
    let (status, read) = emulator.send("GET", &path, None).await;
    assert_eq!(
        status, 404,
        "case \"after the refused writes\": expected nothing stored, got {status} {read:?}"
    );
}

/// RULE: which of the two constraint-violation report forms an operation answers in is a
/// property of the API surface it belongs to — the Predictive Intent surface states the
/// member and the requirement and NO value, while the surfaces that quote the value keep
/// quoting it.
#[tokio::test]
async fn the_intent_surface_states_no_value_in_a_constraint_clause() {
    let emulator = Emulator::new();
    emulator.create_domain("clausedom", 90).await;

    // `ListIntentTypes$MaxResults` targets `ListIntentTypesRequestMaxResultsInteger`,
    // `@range(min: 10, max: 100)`, bound to the query string as `max-results`
    // (`smithy_query(query="operation", operation="ListIntentTypes")`): the rows break each
    // published bound by one and further outside it.
    let floor = "Member must have value greater than or equal to 10";
    let ceiling = "Member must have value less than or equal to 100";
    for (case, submitted, requirement) in [
        ("one below the floor", "9", floor),
        ("zero", "0", floor),
        ("negative", "-7", floor),
        ("one above the ceiling", "101", ceiling),
        ("far above the ceiling", "1000", ceiling),
    ] {
        let expected_message = format!(
            "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: \
             {requirement}"
        );
        assert_refused(
            &emulator,
            case,
            "GET",
            &format!("/intent-types?max-results={submitted}"),
            None,
            (400, BAD_REQUEST, &expected_message),
        )
        .await;
    }

    // Each published bound itself is inside the range and answers the catalog.
    for (case, submitted) in [("the floor", 10), ("the ceiling", 100)] {
        let (status, listed) = emulator
            .send("GET", &format!("/intent-types?max-results={submitted}"), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListIntentTypes 200 for max-results={submitted}, got \
             {status} {listed:?}"
        );
    }

    // The same class of violation on a listing of another surface still quotes the value, so
    // the withholding above is keyed on the surface and not on the member or the class.
    assert_refused(
        &emulator,
        "a page size below the floor on the domains listing",
        "GET",
        "/domains?max-results=0",
        None,
        (
            400,
            BAD_REQUEST,
            "1 validation error detected: Value '0' at 'maxResults' failed to satisfy \
             constraint: Member must have value greater than or equal to 1",
        ),
    )
    .await;
}

/// RULE: each operation addressing one segment definition words its absence in its OWN fixed
/// text — the delete says the definition "could not be found", the read says it "is not
/// found" — with the name the request carried as the only variable part.
#[tokio::test]
async fn an_absent_segment_definition_is_worded_by_the_operation_reporting_it() {
    let emulator = Emulator::new();
    emulator.create_domain("segdom", 90).await;

    for (case, name) in resource_names() {
        let path = format!("/domains/segdom/segment-definitions/{name}");
        let deleted = format!("Segment definition with name {name} could not be found");
        let read = format!("Segment definition {name} is not found");

        // A name the domain never held.
        assert_refused(&emulator, case, "DELETE", &path, None, (404, NOT_FOUND, &deleted)).await;
        assert_refused(&emulator, case, "GET", &path, None, (404, NOT_FOUND, &read)).await;

        // The same name after it was created and deleted: the delete that removed it is a
        // 200, and the delete that finds nothing left reports the delete's own sentence.
        let (status, created) = emulator
            .post(
                &path,
                json!({
                    "DisplayName": "a probe segment",
                    "SegmentSqlQuery": "select profile_id from profiles",
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateSegmentDefinition 200, got {status} {created:?}"
        );
        let (status, removed) = emulator.send("DELETE", &path, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteSegmentDefinition 200, got {status} {removed:?}"
        );
        assert_refused(&emulator, case, "DELETE", &path, None, (404, NOT_FOUND, &deleted)).await;
        assert_refused(&emulator, case, "GET", &path, None, (404, NOT_FOUND, &read)).await;
    }
}

/// RULE: each operation addressing one event trigger words its absence in its OWN fixed text
/// — the edit spells the resource "Event Trigger", the read and the delete spell it "Event
/// trigger" — with the name the request's URI label carried as the only variable part.
#[tokio::test]
async fn an_absent_event_trigger_is_worded_by_the_operation_reporting_it() {
    let emulator = Emulator::new();
    emulator.create_domain("trigwording", 90).await;
    put_object_type(
        &emulator,
        "trigwording",
        "Watched_Type",
        json!({ "Description": "a type an event trigger watches" }),
    )
    .await;

    for (case, name) in resource_names() {
        let path = format!("/domains/trigwording/event-triggers/{name}");
        let read = format!("Event trigger with name {name} not found");
        let edited = format!("Event Trigger with name {name} not found");

        // (the operation, its method, the body it carries, the sentence it words the
        // absence in)
        let rows: Vec<(&str, &str, Option<Value>, &String)> = vec![
            ("GetEventTrigger", "GET", None, &read),
            ("DeleteEventTrigger", "DELETE", None, &read),
            (
                "UpdateEventTrigger",
                "PUT",
                Some(json!({ "Description": "an edit of a trigger that is not there" })),
                &edited,
            ),
        ];
        for (operation, method, body, expected_message) in rows {
            assert_refused(
                &emulator,
                &format!("{case} through {operation}"),
                method,
                &path,
                body,
                (404, NOT_FOUND, expected_message),
            )
            .await;
        }

        // The same three sentences come back once a stored trigger of that name is deleted.
        let (status, created) = emulator
            .post(
                &path,
                json!({
                    "ObjectTypeName": "Watched_Type",
                    "EventTriggerConditions": [{
                        "EventTriggerDimensions": [{
                            "ObjectAttributes": [{
                                "Source": "source",
                                "FieldName": "Amount",
                                "ComparisonOperator": "GREATER_THAN",
                                "Values": ["100"],
                            }],
                        }],
                        "LogicalOperator": "ANY",
                    }],
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateEventTrigger 200, got {status} {created:?}"
        );
        let (status, removed) = emulator.send("DELETE", &path, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteEventTrigger 200, got {status} {removed:?}"
        );
        assert_refused(
            &emulator,
            &format!("{case} after the delete, through UpdateEventTrigger"),
            "PUT",
            &path,
            Some(json!({ "Description": "an edit of a deleted trigger" })),
            (404, NOT_FOUND, &edited),
        )
        .await;
        assert_refused(
            &emulator,
            &format!("{case} after the delete, through GetEventTrigger"),
            "GET",
            &path,
            None,
            (404, NOT_FOUND, &read),
        )
        .await;
    }
}

/// RULE: a standard object type the SERVICE defines is not one a caller's event trigger can
/// watch, so a write naming one is refused as invalid INPUT — 400 `BadRequestException`,
/// "Unsupported object type: <ObjectTypeName>" — while a CUSTOM name the domain has not
/// defined stays the missing resource it is (404 `ResourceNotFoundException`).
#[tokio::test]
async fn a_standard_object_type_cannot_be_watched_by_an_event_trigger() {
    let emulator = Emulator::new();
    emulator.create_domain("stddom", 90).await;
    put_object_type(
        &emulator,
        "stddom",
        "Custom_Type",
        json!({ "Description": "a type a caller defined" }),
    )
    .await;

    /// The conditions every create below carries, which `EventTriggerConditions` requires.
    fn conditions() -> Value {
        json!([{
            "EventTriggerDimensions": [{
                "ObjectAttributes": [{
                    "Source": "source",
                    "FieldName": "Amount",
                    "ComparisonOperator": "GREATER_THAN",
                    "Values": ["100"],
                }],
            }],
            "LogicalOperator": "ANY",
        }])
    }

    // A trigger watching the caller's own type, which every refused edit below leaves alone.
    let stored_path = "/domains/stddom/event-triggers/Stored";
    let (status, created) = emulator
        .post(
            stored_path,
            json!({ "ObjectTypeName": "Custom_Type", "EventTriggerConditions": conditions() }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"the stored trigger\": expected CreateEventTrigger 200, got {status} {created:?}"
    );

    // Every standard object type the service defines — one per standard object it publishes
    // a template for — so the rule is asserted on types the recorded case did not name.
    for (index, standard) in standard_object_type_names().into_iter().enumerate() {
        let expected_message = format!("Unsupported object type: {standard}");
        let created_path = format!("/domains/stddom/event-triggers/Std{index}");

        assert_refused(
            &emulator,
            &format!("a create watching {standard}"),
            "POST",
            &created_path,
            Some(json!({
                "ObjectTypeName": standard,
                "EventTriggerConditions": conditions(),
            })),
            (400, BAD_REQUEST, &expected_message),
        )
        .await;
        // The refused create stored nothing.
        let (status, read) = emulator.send("GET", &created_path, None).await;
        assert_eq!(
            status, 404,
            "case {standard:?}: expected the refused create to store nothing, got {status} \
             {read:?}"
        );

        assert_refused(
            &emulator,
            &format!("an edit rebinding to {standard}"),
            "PUT",
            stored_path,
            Some(json!({ "ObjectTypeName": standard })),
            (400, BAD_REQUEST, &expected_message),
        )
        .await;
        // The refused edit left the stored trigger on the caller's own type.
        let (status, read) = emulator.send("GET", stored_path, None).await;
        assert_eq!(
            (status, read.get("ObjectTypeName").and_then(Value::as_str)),
            (200, Some("Custom_Type")),
            "case {standard:?}: expected the refused edit to change nothing, got {status} \
             {read:?}"
        );
    }

    // A CUSTOM name the domain has not defined is a different failure: the type could be
    // defined, so it is reported as the missing resource it is.
    for (case, object_type) in [
        ("a custom type the domain never defined", "Absent_Type"),
        (
            "a custom type spelled with the leading underscore the service writes its own \
             names behind",
            "_Custom-Type9",
        ),
    ] {
        let expected_message = format!("Object type with name {object_type} not found");
        assert_refused(
            &emulator,
            case,
            "POST",
            "/domains/stddom/event-triggers/Undefined",
            Some(json!({
                "ObjectTypeName": object_type,
                "EventTriggerConditions": conditions(),
            })),
            (404, NOT_FOUND, &expected_message),
        )
        .await;
    }
}
