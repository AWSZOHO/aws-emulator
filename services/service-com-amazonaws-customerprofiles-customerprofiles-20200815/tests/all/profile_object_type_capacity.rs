// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a profile object type REPORTS and what a domain still holds:
//! `PutProfileObjectType`, `GetProfileObjectType`, `ListProfileObjectTypes`,
//! `DeleteProfileObjectType` and the published template catalogue.
//!
//! The rules under test:
//!
//! 1. `MaxAvailableProfileObjectCount` is "the amount of provisioned profile object max
//!    count available", so every read of an object type reports it: the allowance
//!    provisioned for the type — `MaxProfileObjectCount`, "the amount of profile object max
//!    count assigned to the object type", when a request assigned one, otherwise the
//!    service's default allowance — less the profile objects the domain holds under that
//!    type, never below zero. `Tags` is reported the same way: the tags the type carries,
//!    and the EMPTY map for one carrying none.
//! 2. A listing reports exactly what the domain still holds, so what a delete removed is
//!    not listed and what the listing reports is what `GetProfileObjectType` resolves.
//! 3. "Each ProfileObject can have only 1 UNIQUE key but multiple PROFILE keys", so a key
//!    map a definition states declares exactly one key that identifies the object; any other
//!    arrangement is refused as `BadRequestException` (400) with the service's fixed
//!    sentence, and nothing is persisted.
//! 4. The template catalogue is the SERVICE's: it publishes the standard object types the
//!    service defines by their `TemplateId` alone, in its own order, beside the connector
//!    templates that name the source application and object they read — and a standard
//!    object type's identifier is one `PutProfileObjectType` builds a definition from.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test harness,
//! in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{error_code, Emulator};
use crate::profile_object_types::error_message;

/// The refusal a key map that does not declare exactly one key identifying the object is
/// answered with: one fixed sentence for the class, interpolating nothing of the request.
const UNIQUE_KEY_MESSAGE: &str = "Need one and only one _unique identifier";

/// The allowance the service provisions a type whose definition assigns none, as the
/// recorded listing of a freshly defined object type reports it.
const DEFAULT_ALLOWANCE: i64 = 1000;

/// The `Fields` the types below map their objects through.
fn fields() -> Value {
    json!({
        "visit": {
            "ContentType": "STRING",
            "Source": "_source.visit",
            "Target": "_profile.Attributes.visit",
        },
    })
}

/// A `Keys` map declaring the one key that identifies the object.
fn unique_keys() -> Value {
    json!({
        "_visitId": [{ "StandardIdentifiers": ["UNIQUE"], "FieldNames": ["visit"] }],
    })
}

/// `PutProfileObjectType` over the wire:
/// `PUT /domains/{DomainName}/object-types/{ObjectTypeName}`.
async fn put(emulator: &Emulator, domain: &str, name: &str, body: Value) -> (u16, Value) {
    emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/object-types/{name}"),
            Some(body),
        )
        .await
}

/// `GetProfileObjectType` over the wire.
async fn get(emulator: &Emulator, domain: &str, name: &str) -> (u16, Value) {
    emulator
        .send("GET", &format!("/domains/{domain}/object-types/{name}"), None)
        .await
}

/// `DeleteProfileObjectType` over the wire.
async fn delete(emulator: &Emulator, domain: &str, name: &str) -> (u16, Value) {
    emulator
        .send(
            "DELETE",
            &format!("/domains/{domain}/object-types/{name}"),
            None,
        )
        .await
}

/// `ListProfileObjectTypes` over the wire: `GET /domains/{DomainName}/object-types`,
/// answering its `Items`.
async fn listed(emulator: &Emulator, case: &str, domain: &str) -> Vec<Value> {
    let (status, body) = emulator
        .send(
            "GET",
            &format!("/domains/{domain}/object-types?max-results=100"),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the object type listing to answer 200, got {status} {body:?}"
    );
    body.get("Items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The listed item for one object type name, or `None` when the listing does not report it.
fn listed_item(items: &[Value], name: &str) -> Option<Value> {
    items
        .iter()
        .find(|item| item.get("ObjectTypeName").and_then(Value::as_str) == Some(name))
        .cloned()
}

/// `PutProfileObject` over the wire, asserting the object landed.
async fn ingest(emulator: &Emulator, case: &str, domain: &str, object_type: &str, visit: &str) {
    let (status, body) = emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/profiles/objects"),
            Some(json!({
                "ObjectTypeName": object_type,
                "Object": json!({ "visit": visit }).to_string(),
            })),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the ingest of {visit:?} to be served, got {status} {body:?}"
    );
}

/// RULE 1, over a table spanning what decides the reported capacity and tags: whether the
/// definition assigned an allowance, how large it is, how many objects the domain holds
/// under the type, and whether the type carries tags and of what shape. The put, the
/// listing and the single read must agree, because all three report the same stored type.
#[tokio::test]
async fn an_object_type_reports_its_remaining_capacity_and_its_tag_map() {
    let emulator = Emulator::new();
    emulator.create_domain("capacitydom", 30).await;

    // The longest tag key and value the model admits: `TagKey` is @length(1..128) and
    // `TagValue` @length(0..256) (`smithy_query(query="shape", shape="TagKey,TagValue")`).
    let longest_key = "k".repeat(128);
    let longest_value = "v".repeat(256);

    // (case, object type name, the members beside the shared ones, objects to ingest,
    //  the expected MaxAvailableProfileObjectCount, the expected Tags)
    let rows: Vec<(&str, &str, Value, usize, i64, Value)> = vec![
        (
            "no assigned allowance and no tags",
            "Default_Allowance",
            json!({}),
            0,
            DEFAULT_ALLOWANCE,
            json!({}),
        ),
        (
            "no assigned allowance, with objects held under the type",
            "Default_With_Objects",
            json!({}),
            2,
            DEFAULT_ALLOWANCE - 2,
            json!({}),
        ),
        (
            "an assigned allowance at the modelled floor",
            "Floor_Allowance",
            json!({ "MaxProfileObjectCount": 1 }),
            0,
            1,
            json!({}),
        ),
        (
            "an assigned allowance exhausted by the objects held",
            "Exhausted_Allowance",
            json!({ "MaxProfileObjectCount": 2 }),
            2,
            0,
            json!({}),
        ),
        (
            "an assigned allowance partly used",
            "Partly_Used_Allowance",
            json!({ "MaxProfileObjectCount": 5 }),
            2,
            3,
            json!({}),
        ),
        (
            "a tagged type",
            "Tagged_Type",
            json!({ "Tags": { "team": "crm", "env": "test" } }),
            0,
            DEFAULT_ALLOWANCE,
            json!({ "team": "crm", "env": "test" }),
        ),
        (
            "a type carrying the longest tag key and value the model admits",
            "Longest_Tag_Type",
            json!({ "Tags": { longest_key.as_str(): longest_value.as_str() } }),
            0,
            DEFAULT_ALLOWANCE,
            json!({ longest_key.as_str(): longest_value.as_str() }),
        ),
        (
            "an assigned allowance far above the service's default, partly used",
            "Large_Allowance",
            json!({ "MaxProfileObjectCount": 100_000, "Tags": { "team": "crm" } }),
            1,
            99_999,
            json!({ "team": "crm" }),
        ),
    ];

    for (case, name, extra, objects, available, tags) in rows {
        let mut body = json!({
            "Description": "a type whose capacity is reported",
            "AllowProfileCreation": true,
            "Fields": fields(),
            "Keys": unique_keys(),
        });
        for (member, value) in extra.as_object().expect("an object of extra members") {
            body[member] = value.clone();
        }

        let (status, put_response) = put(&emulator, "capacitydom", name, body.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the definition {body:?} to be stored, got {status} \
             {put_response:?}"
        );
        // The PUT answers the record it stored, so it reports both members too — the whole
        // provisioned allowance, since the objects below are ingested after it.
        let available_at_put = available + objects as i64;
        assert_eq!(
            (
                put_response
                    .get("MaxAvailableProfileObjectCount")
                    .and_then(Value::as_i64),
                put_response.get("Tags")
            ),
            (Some(available_at_put), Some(&tags)),
            "case {case:?}: expected the put to report {available_at_put} available and \
             the tags {tags:?}, got {put_response:?}"
        );
        for index in 0..objects {
            ingest(
                &emulator,
                case,
                "capacitydom",
                name,
                &format!("{name}-visit-{index}"),
            )
            .await;
        }

        let item = listed_item(&listed(&emulator, case, "capacitydom").await, name)
            .unwrap_or_else(|| panic!("case {case:?}: expected the listing to report {name:?}"));
        assert_eq!(
            item.get("MaxAvailableProfileObjectCount")
                .and_then(Value::as_i64),
            Some(available),
            "case {case:?}: expected the listing to report {available} available, \
             got {item:?}"
        );
        assert_eq!(
            item.get("Tags"),
            Some(&tags),
            "case {case:?}: expected the listing to report the tags {tags:?}, got {item:?}"
        );
        // The allowance a request ASSIGNED is reported only when a request assigned one:
        // the default allowance is provisioned, not assigned.
        assert_eq!(
            item.get("MaxProfileObjectCount"),
            extra.get("MaxProfileObjectCount"),
            "case {case:?}: expected the assigned count to be reported exactly as the \
             request carried it, got {item:?}"
        );

        let (status, read) = get(&emulator, "capacitydom", name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the read to answer 200, got {status} {read:?}"
        );
        for member in ["MaxAvailableProfileObjectCount", "Tags"] {
            assert_eq!(
                read.get(member),
                item.get(member),
                "case {case:?}: expected the read to report {member} as the listing does \
                 ({:?}), got {:?}",
                item.get(member),
                read.get(member)
            );
        }
    }
}

/// RULE 2: the listing reports exactly the object types the domain still holds — a deleted
/// one is gone from it, the ones beside it stay, and a domain whose every type was deleted
/// lists nothing.
#[tokio::test]
async fn the_listing_reports_exactly_what_the_domain_still_holds() {
    let emulator = Emulator::new();
    emulator.create_domain("deletedom", 30).await;

    let definition = json!({
        "Description": "Loyalty card records for one member",
        "Fields": fields(),
        "Keys": unique_keys(),
    });
    for name in ["Card_Records", "Other_Records"] {
        let (status, body) = put(&emulator, "deletedom", name, definition.clone()).await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected the definition to be stored, got {status} {body:?}"
        );
    }

    let items = listed(&emulator, "both types held", "deletedom").await;
    assert_eq!(
        items.len(),
        2,
        "case \"both types held\": expected both types listed, got {items:?}"
    );

    let (status, body) = delete(&emulator, "deletedom", "Card_Records").await;
    assert_eq!(
        status, 200,
        "case \"the delete\": expected 200, got {status} {body:?}"
    );

    // What the delete removed cannot be read, and is not listed; what it did not touch is
    // still both.
    let (status, read) = get(&emulator, "deletedom", "Card_Records").await;
    assert_eq!(
        (status, error_code(&read)),
        (404, "ResourceNotFoundException"),
        "case \"after the delete\": expected the deleted type to resolve to nothing, \
         got {status} {read:?}"
    );
    let items = listed(&emulator, "after the delete", "deletedom").await;
    assert_eq!(
        items
            .iter()
            .filter_map(|item| item.get("ObjectTypeName").and_then(Value::as_str))
            .collect::<Vec<_>>(),
        vec!["Other_Records"],
        "case \"after the delete\": expected only the type the delete did not name, \
         got {items:?}"
    );

    let (status, body) = delete(&emulator, "deletedom", "Other_Records").await;
    assert_eq!(
        status, 200,
        "case \"the second delete\": expected 200, got {status} {body:?}"
    );
    let items = listed(&emulator, "after every delete", "deletedom").await;
    assert!(
        items.is_empty(),
        "case \"after every delete\": expected the listing of a domain holding no object \
         type to report nothing, got {items:?}"
    );
}

/// RULE 3, over a table spanning how a key map can state the key that identifies the
/// object: exactly one of them, one carrying another role beside `UNIQUE`, none at all,
/// several under distinct key names, several under one key name, and the empty map. A
/// definition that states no key map at all states no keys, and a definition built from a
/// template inherits the template's.
#[tokio::test]
async fn a_stated_key_map_declares_exactly_one_key_that_identifies_the_object() {
    let emulator = Emulator::new();
    emulator.create_domain("keyruledom", 30).await;

    // (case, the Keys the request carries, whether the definition is stored)
    let rows: Vec<(&str, Option<Value>, bool)> = vec![
        ("one key identifying the object", Some(unique_keys()), true),
        (
            "one key identifying the object and tying it to a profile",
            Some(json!({
                "_visitId": [{ "StandardIdentifiers": ["UNIQUE", "PROFILE"], "FieldNames": ["visit"] }],
            })),
            true,
        ),
        (
            "one key identifying the object beside a profile key",
            Some(json!({
                "_visitId": [{ "StandardIdentifiers": ["UNIQUE"], "FieldNames": ["visit"] }],
                "_account": [{ "StandardIdentifiers": ["PROFILE"], "FieldNames": ["visit"] }],
            })),
            true,
        ),
        (
            "no key identifying the object",
            Some(json!({
                "_account": [{ "StandardIdentifiers": ["PROFILE"], "FieldNames": ["visit"] }],
            })),
            false,
        ),
        (
            "two keys identifying the object",
            Some(json!({
                "_visitId": [{ "StandardIdentifiers": ["UNIQUE"], "FieldNames": ["visit"] }],
                "_secondId": [{ "StandardIdentifiers": ["UNIQUE"], "FieldNames": ["visit"] }],
            })),
            false,
        ),
        (
            "two definitions under one key name, both identifying the object",
            Some(json!({
                "_visitId": [
                    { "StandardIdentifiers": ["UNIQUE"], "FieldNames": ["visit"] },
                    { "StandardIdentifiers": ["UNIQUE", "SECONDARY"], "FieldNames": ["visit"] },
                ],
            })),
            false,
        ),
        (
            "a key carrying no standard identifier at all",
            Some(json!({ "_visitId": [{ "FieldNames": ["visit"] }] })),
            false,
        ),
        ("an empty key map", Some(json!({})), false),
        ("no key map at all", None, true),
    ];

    for (index, (case, keys, stored)) in rows.into_iter().enumerate() {
        let name = format!("Keyed_Type_{index}");
        let mut body = json!({
            "Description": "a type whose keys are under test",
            "Fields": fields(),
        });
        if let Some(keys) = &keys {
            body["Keys"] = keys.clone();
        }

        let (status, response) = put(&emulator, "keyruledom", &name, body.clone()).await;
        if stored {
            assert_eq!(
                status, 200,
                "case {case:?}: expected {body:?} to be stored, got {status} {response:?}"
            );
            let (status, read) = get(&emulator, "keyruledom", &name).await;
            assert_eq!(
                (status, read.get("Keys")),
                (200, keys.as_ref()),
                "case {case:?}: expected the read to report the stored keys, got {status} \
                 {read:?}"
            );
            continue;
        }

        assert_eq!(
            (status, error_code(&response), error_message(&response)),
            (400, "BadRequestException", UNIQUE_KEY_MESSAGE),
            "case {case:?}: expected 400 BadRequestException {UNIQUE_KEY_MESSAGE:?} for \
             {body:?}, got {status} {response:?}"
        );
        // The refused definition was not written: it cannot be read, and it is not listed.
        let (status, read) = get(&emulator, "keyruledom", &name).await;
        assert_eq!(
            (status, error_code(&read)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: a refused definition must create nothing, got {status} {read:?}"
        );
        assert_eq!(
            listed_item(&listed(&emulator, case, "keyruledom").await, &name),
            None,
            "case {case:?}: a refused definition must not be listed"
        );
    }

    // A definition built from a template states no keys of its own: the template's are what
    // it inherits, and every published template declares the one key that identifies its
    // objects.
    let (status, response) = put(
        &emulator,
        "keyruledom",
        "From_Template",
        json!({ "Description": "built from a template", "TemplateId": "Salesforce-Contact" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a definition built from a template\": expected 200, got {status} {response:?}"
    );
}

/// RULE 4: the catalogue publishes the service's standard object types by their identifier
/// alone, in the service's order, and each is an identifier a definition can be built from.
///
/// The rows the catalogue is checked on include the standard objects the model names beyond
/// the ones a caller meets first — a travel preference and a loyalty object — so the
/// assertion spans the catalogue rather than its head.
#[tokio::test]
async fn the_catalogue_publishes_the_standard_object_types_the_service_defines() {
    let emulator = Emulator::new();

    let (status, body) = emulator
        .send("GET", "/templates?max-results=100", None)
        .await;
    assert_eq!(
        status, 200,
        "case \"the whole catalogue\": expected 200, got {status} {body:?}"
    );
    let items = body
        .get("Items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let published: Vec<&str> = items
        .iter()
        .filter_map(|item| item.get("TemplateId").and_then(Value::as_str))
        .collect();

    // The head of the catalogue, in the order the service publishes it: the standard object
    // types, with the connector template whose source IS one of them published beside it.
    let head = [
        "_profile",
        "_asset",
        "_case",
        "_order",
        "_device",
        "_webAnalytics",
        "WebAnalytics-Clickstream",
        "_communicationRecord",
        "_airPreference",
        "_hotelPreference",
    ];
    assert_eq!(
        published.iter().take(head.len()).copied().collect::<Vec<_>>(),
        head.to_vec(),
        "case \"the catalogue's order\": expected the service's own order, got {published:?}"
    );

    // Every standard object type is published by its identifier alone; a connector template
    // names the application and the object it reads.
    for item in &items {
        let template_id = item
            .get("TemplateId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("expected a TemplateId on {item:?}"));
        let standard = template_id.starts_with('_');
        for member in ["SourceName", "SourceObject"] {
            assert_eq!(
                item.get(member).is_none(),
                standard,
                "case {template_id:?}: expected {member} to be reported for a connector \
                 template only, got {item:?}"
            );
        }
    }

    // A standard object type is created by naming its template, including ones outside the
    // head asserted above.
    emulator.create_domain("templatedom", 30).await;
    for template_id in [
        "_order",
        "_hotelPreference",
        "_loyaltyTransaction",
        "WebAnalytics-Clickstream",
    ] {
        assert!(
            published.contains(&template_id),
            "case {template_id:?}: expected the catalogue to publish it, got {published:?}"
        );
        let name = template_id.trim_start_matches('_').replace('-', "_");
        let (status, response) = put(
            &emulator,
            "templatedom",
            &name,
            json!({
                "Description": "built from a published template",
                "TemplateId": template_id,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {template_id:?}: expected a published template to build a definition, \
             got {status} {response:?}"
        );
        let (status, read) = get(&emulator, "templatedom", &name).await;
        assert_eq!(
            (
                status,
                read.get("TemplateId").and_then(Value::as_str),
            ),
            (200, Some(template_id)),
            "case {template_id:?}: expected the read to report the template it was built \
             from, got {status} {read:?}"
        );
    }

    // An identifier the catalogue does not publish builds nothing.
    for unpublished in ["_profiles", "_Order", "Workday-Worker"] {
        let (status, response) = put(
            &emulator,
            "templatedom",
            "Unpublished",
            json!({
                "Description": "built from an unpublished template",
                "TemplateId": unpublished,
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&response), error_message(&response)),
            (
                400,
                "BadRequestException",
                format!("Template {unpublished} is not known").as_str()
            ),
            "case {unpublished:?}: expected the unknown-template refusal, got {status} \
             {response:?}"
        );
    }
}
