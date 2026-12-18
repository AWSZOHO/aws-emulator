// SPDX-License-Identifier: CC0-1.0

//! The `format` a type REPORT is asked in, end to end over HTTP, when the value is outside
//! the set its shape enumerates.
//!
//! The rule asserted here is stated over a CLASS of requests rather than over the one that
//! exposed the defect: a `format` bound to the QUERY STRING of an operation that only
//! REPORTS stored type definitions — `GetType`, `ListTypes` and `ListTypesByAssociation`,
//! the three whose `format` targets `TypeDefinitionFormat` as an `@httpQuery` member
//! (`smithy_query(query="operation", operation="GetType,ListTypes,
//! ListTypesByAssociation")`) — is NOT held to that enumerated set: the request is SERVED
//! (200), the value SELECTS the representation each definition is rendered in (the
//! introspection JSON for `JSON`, this service's own SDL for anything else), and the
//! submitted value is ECHOED back in every reported `Type$format`. The model is stricter
//! than the service here, so the recorded service governs; the member stays `@required`,
//! since the request does not address a type collection without it.
//!
//! The other half of the rule: the set IS enforced where the `format` says how to READ a
//! caller-supplied definition — the BODY member of `CreateType` and `UpdateType`, which
//! state the definition as unreadable — and on `GetIntrospectionSchema`, whose `format`
//! targets `OutputType` and is refused naming the rejected value. Those two refusals are
//! asserted here beside the served reads, so the rule says which member is screened rather
//! than switching the screening off service-wide.
//!
//! The rows span what the rule generalises over: the OPERATION that reports the types, and
//! the VALUE submitted — a format name the service does not report in, another one, the
//! right value in the wrong case and a value holding no letters at all — over types of
//! several kinds and bodies, and both enumerated values as the control that the value still
//! selects the representation.
//!
//! Every assertion goes through the router the production emulator mounts. The harness
//! (`router`, `call`, `create_api`, `create_type`, `get_type`, the SDL rendering and the
//! association pair) is the sibling suites' own, reused rather than copied.

use serde_json::{json, Value};
use service_com_amazonaws_appsync_awsdeepdishcontrolplaneservice::state;
use smithy_server_runtime::MultiServiceRouter;

use super::graphql_api_lifecycle::router;
use super::graphql_types::{call, create_api, create_type, get_type, rendered_sdl, Answer, FORMATS};
use super::source_api_association::create_pair;
use super::type_listing::associate;

/// Values OUTSIDE the set `TypeDefinitionFormat` enumerates.
///
/// Source: `smithy_query(query="shape", shape="TypeDefinitionFormat")` — the set holds
/// `SDL` and `JSON`, so each row below is a value the shape does not admit: an unknown
/// format name, another one, an admitted value in the wrong case (the set is case
/// sensitive) and a value with no letters at all.
const OUTSIDE_THE_SET: &[(&str, &str)] = &[
    ("a format name the service does not report in", "YAML"),
    ("another unknown format name", "GRAPHQL"),
    ("an admitted value in the wrong case", "sdl"),
    ("a value holding no letters at all", "42"),
];

/// The types every API of this suite holds: an object type of two fields, an interface and
/// an enum, so a listing reports several elements and the rule is read over more than one
/// body shape.
const HELD: &[(&str, &str)] = &[
    ("Ledger", "type Ledger { id: ID! total: Int }"),
    ("Node", "interface Node { id: ID! }"),
    ("Shelf", "enum Shelf { NEW OLD }"),
];

/// AppSync's fixed text for a definition it could not read in the stated format, which is
/// how the two operations that READ a definition refuse a format outside the set. Written
/// out here rather than read off the service's own constant, so a change of wording is
/// caught rather than followed.
const DEFINITION_NOT_READABLE: &str = "Unable to parse provided type definition.";

/// The status and error shape every refusal below carries.
const BAD_REQUEST: (u16, &str) = (400, "BadRequestException");

/// Create every type of [`HELD`] under `api_id`.
async fn seed_types(router: &MultiServiceRouter, api_id: &str) {
    for (name, definition) in HELD {
        let created = create_type(router, api_id, definition, state::SDL_FORMAT).await;
        assert_eq!(
            created.status, 200,
            "case seed {name:?}: expected CreateType 200, got {created:?}"
        );
    }
}

/// Send one `ListTypes` for `api_id` in `format`.
async fn list_types(router: &MultiServiceRouter, api_id: &str, format: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/v1/apis/{api_id}/types?format={format}"),
        None,
    )
    .await
}

/// Send one `ListTypesByAssociation` for the pair, in `format`.
async fn list_types_by_association(
    router: &MultiServiceRouter,
    merged_api_identifier: &str,
    association_id: &str,
    format: &str,
) -> Answer {
    call(
        router,
        "GET",
        &format!(
            "/v1/mergedApis/{merged_api_identifier}/sourceApiAssociations/{association_id}\
             /types?format={format}"
        ),
        None,
    )
    .await
}

/// The definition a reported `Type` carries.
fn definition_of(reported: &Value) -> &str {
    reported["definition"].as_str().unwrap_or_default()
}

/// Assert one reported `Type` echoes `format` and carries this service's SDL rendering of
/// the definition the type was created from.
fn assert_reported_in_sdl(reported: &Value, name: &str, format: &str, case: &str) {
    assert_eq!(
        reported["format"].as_str(),
        Some(format),
        "case {case}: expected {format:?} echoed back for {name:?}, got {reported:?}"
    );
    let definition = HELD
        .iter()
        .find(|(held, _)| *held == name)
        .map(|(_, definition)| rendered_sdl(definition))
        .unwrap_or_else(|| panic!("case {case}: {name:?} is one of the seeded types"));
    assert_eq!(
        definition_of(reported),
        definition,
        "case {case}: expected the SDL rendering {definition:?} for {name:?}, got {:?}",
        definition_of(reported)
    );
}

/// The types one listing answer reports, keyed by name.
fn listed(answer: &Answer) -> Vec<(String, Value)> {
    answer.body["types"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|reported| {
            (
                reported["name"].as_str().unwrap_or_default().to_string(),
                reported,
            )
        })
        .collect()
}

/// RULE: `ListTypes` and `GetType` serve a `format` outside the enumerated set, reporting
/// every type in SDL with the submitted value echoed back.
#[tokio::test]
async fn a_type_read_serves_a_format_outside_the_enumerated_set() {
    let router = router();
    let api_id = create_api(&router, "format-outside-the-set-reads").await;
    seed_types(&router, &api_id).await;

    for (class, format) in OUTSIDE_THE_SET {
        let case = format!("ListTypes asked in {format:?} ({class})");
        let listing = list_types(&router, &api_id, format).await;
        assert_eq!(
            listing.status, 200,
            "case {case}: expected the page served, got {listing:?}"
        );
        let reported = listed(&listing);
        let names: Vec<&str> = reported.iter().map(|(name, _)| name.as_str()).collect();
        let held: Vec<&str> = HELD.iter().map(|(name, _)| *name).collect();
        assert_eq!(
            names, held,
            "case {case}: expected every type held in the API's own order, got {names:?}"
        );
        for (name, element) in &reported {
            assert_reported_in_sdl(element, name, format, &case);
        }

        // The same value through the single read, which reports one type with the same
        // document the listing reports.
        for (name, _) in HELD {
            let case = format!("GetType {name:?} asked in {format:?} ({class})");
            let read = get_type(&router, &api_id, name, format).await;
            assert_eq!(
                read.status, 200,
                "case {case}: expected the type served, got {read:?}"
            );
            assert_reported_in_sdl(&read.body["type"], name, format, &case);
        }
    }
}

/// RULE: `ListTypesByAssociation` serves it too — the same member, bound to the same place,
/// on the listing reached through a Merged API.
#[tokio::test]
async fn a_listing_by_association_serves_a_format_outside_the_enumerated_set() {
    let router = router();
    let (source, merged) = create_pair(&router, "format-outside-the-set-association").await;
    let association_id = associate(&router, &source.id, &merged.id).await;
    seed_types(&router, &source.id).await;

    for (class, format) in OUTSIDE_THE_SET {
        let case = format!("ListTypesByAssociation asked in {format:?} ({class})");
        let listing =
            list_types_by_association(&router, &merged.id, &association_id, format).await;
        assert_eq!(
            listing.status, 200,
            "case {case}: expected the page served, got {listing:?}"
        );
        let reported = listed(&listing);
        let names: Vec<&str> = reported.iter().map(|(name, _)| name.as_str()).collect();
        let held: Vec<&str> = HELD.iter().map(|(name, _)| *name).collect();
        assert_eq!(
            names, held,
            "case {case}: expected the source API's types in order, got {names:?}"
        );
        for (name, element) in &reported {
            assert_reported_in_sdl(element, name, format, &case);
        }
    }
}

/// RULE's control: the value still SELECTS the representation — the enumerated `JSON` is
/// the only value that reports the introspection document, and every other value reports
/// the SDL one.
#[tokio::test]
async fn the_submitted_format_selects_the_representation_it_reports() {
    let router = router();
    let api_id = create_api(&router, "format-outside-the-set-selection").await;
    seed_types(&router, &api_id).await;

    for format in FORMATS {
        let case = format!("the enumerated {format:?}");
        let listing = list_types(&router, &api_id, format).await;
        assert_eq!(
            listing.status, 200,
            "case {case}: expected the page served, got {listing:?}"
        );
        for (name, element) in listed(&listing) {
            assert_eq!(
                element["format"].as_str(),
                Some(*format),
                "case {case}: expected {format:?} reported back for {name:?}, got {element:?}"
            );
            if *format == state::JSON_FORMAT {
                // The JSON representation is a document the SDL rendering is not: it is
                // read as JSON and names the kind introspection reports.
                let parsed: Value = serde_json::from_str(definition_of(&element))
                    .unwrap_or_else(|_| panic!("case {case}: expected JSON for {name:?}"));
                assert_eq!(
                    parsed["name"].as_str(),
                    Some(name.as_str()),
                    "case {case}: expected the introspection document of {name:?}, got {parsed:?}"
                );
            } else {
                assert_reported_in_sdl(&element, &name, format, &case);
            }
        }
    }
}

/// RULE's other half: the enumerated set is still enforced where the `format` says how to
/// READ a definition, and on the introspection schema's own `OutputType`.
#[tokio::test]
async fn the_set_is_still_enforced_where_the_service_enforces_it() {
    let router = router();
    let api_id = create_api(&router, "format-outside-the-set-refusals").await;
    seed_types(&router, &api_id).await;

    for (class, format) in OUTSIDE_THE_SET {
        // The two operations that READ a caller-supplied definition in that format state
        // the DEFINITION as unreadable.
        for (operation, method, path) in [
            (
                "CreateType",
                "POST",
                format!("/v1/apis/{api_id}/types"),
            ),
            (
                "UpdateType",
                "POST",
                format!("/v1/apis/{api_id}/types/Ledger"),
            ),
        ] {
            let case = format!("{operation} stating a definition in {format:?} ({class})");
            let refused = call(
                &router,
                method,
                &path,
                Some(json!({
                    "definition": "type Ledger { id: ID! total: Int }",
                    "format": format,
                })),
            )
            .await;
            assert_eq!(
                (
                    refused.status,
                    refused.error_type.as_str(),
                    refused.body["message"].as_str().unwrap_or_default()
                ),
                (BAD_REQUEST.0, BAD_REQUEST.1, DEFINITION_NOT_READABLE),
                "case {case}: expected {} {} {DEFINITION_NOT_READABLE:?}, got {refused:?}",
                BAD_REQUEST.0,
                BAD_REQUEST.1
            );
        }

        // And the introspection schema, whose `format` is an `OutputType`, names the
        // rejected value.
        let case = format!("GetIntrospectionSchema asked in {format:?} ({class})");
        let refused = call(
            &router,
            "GET",
            &format!("/v1/apis/{api_id}/schema?format={format}"),
            None,
        )
        .await;
        assert_eq!(
            (
                refused.status,
                refused.error_type.as_str(),
                refused.body["message"].as_str().unwrap_or_default()
            ),
            (
                BAD_REQUEST.0,
                BAD_REQUEST.1,
                format!("Invalid format {format} given").as_str()
            ),
            "case {case}: expected the value named in the refusal, got {refused:?}"
        );
    }

    // The types the refused calls addressed are exactly as they were: a refusal wrote
    // nothing.
    for (name, definition) in HELD {
        let read = get_type(&router, &api_id, name, state::SDL_FORMAT).await;
        assert_eq!(
            definition_of(&read.body["type"]),
            rendered_sdl(definition),
            "case {name:?} after the refusals: expected the stored definition, got {read:?}"
        );
    }
}
