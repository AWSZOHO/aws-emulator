// SPDX-License-Identifier: CC0-1.0

//! The two ACCOUNT-level reads of this service, end to end over the wire:
//! `ListAvailableVoiceConnectorRegions` (`GET /voice-connector-regions`) and
//! `GetPhoneNumberSettings` (`GET /settings/phone-number`).
//!
//! Two rules, each asserted over a set of inputs rather than one request:
//!
//! 1. the Region catalog reports every Region a Voice Connector may be created in — the
//!    value set of the model's `VoiceConnectorAwsRegion` enum, which is what a create admits
//!    for `AwsRegion` — and reports it unchanged whatever the store holds, so the Region of
//!    every stored connector is in it;
//! 2. the account's phone number settings report the default outbound calling name the
//!    account last had SET and the instant of that write, and report both as ABSENT until
//!    something sets one — never a failure, which the operation models none of for this.
//!
//! Rows differ along the dimensions each rule generalises over: for the catalog, which
//! Region a connector was created in and how many connectors the store holds; for the
//! settings, the FORM of the calling name (both published pattern bounds, the empty name the
//! pattern admits, digits, letters and the inner spaces it allows), whether anything has
//! been written yet, and how many writes preceded the read.
//!
//! The harness is the sibling suite's (`crate::voice_connector_lifecycle`): one shared
//! engine, the service and the router dispatching signed restJson1 requests to it, so
//! routing, deserialization, the modelled constraints, the handler and the response envelope
//! are all exercised.

use std::collections::BTreeSet;

use serde_json::json;

use crate::voice_connector_lifecycle::{call, emulator, iso8601_secs, MODELLED_RULE_CLASS};

/// Every Region `VoiceConnectorAwsRegion` admits, which is the catalog this read reports.
/// Source: `smithy_query(query="shape", shape="VoiceConnectorAwsRegion")`.
const AWS_REGIONS: [&str; 10] = [
    "us-east-1",
    "us-west-2",
    "ca-central-1",
    "eu-central-1",
    "eu-west-1",
    "eu-west-2",
    "ap-northeast-2",
    "ap-northeast-1",
    "ap-southeast-1",
    "ap-southeast-2",
];

/// The Region a connector created without one is given.
/// Source: `smithy_query(query="shape", shape="VoiceConnector")`, member `AwsRegion`
/// ("Default: us-east-1").
const DEFAULT_AWS_REGION: &str = "us-east-1";

/// The Regions one answer of `ListAvailableVoiceConnectorRegions` reports, as a set.
async fn reported_regions(
    router: &smithy_server_runtime::multi_service_router::MultiServiceRouter,
    case: &str,
) -> BTreeSet<String> {
    let reply = call(router, "GET", "/voice-connector-regions", None).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected HTTP 200, got {} with body {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    let body = reply.json(case);
    let listed = body["VoiceConnectorRegions"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a VoiceConnectorRegions array, got {body}")
        })
        .clone();
    listed
        .iter()
        .map(|region| {
            region
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a Region is not a string: {region}"))
                .to_string()
        })
        .collect()
}

/// Create one Voice Connector, optionally in `region`, and hand back its id.
async fn create_connector(
    router: &smithy_server_runtime::multi_service_router::MultiServiceRouter,
    case: &str,
    name: &str,
    region: Option<&str>,
) -> String {
    let mut body = json!({ "Name": name, "RequireEncryption": true });
    if let Some(region) = region {
        body["AwsRegion"] = json!(region);
    }
    let created = call(router, "POST", "/voice-connectors", Some(body)).await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: expected HTTP 201, got {} with body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    let answered = created.json(case);
    answered["VoiceConnector"]["VoiceConnectorId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no VoiceConnectorId in {answered}"))
        .to_string()
}

/// RULE (1): the read reports the whole Region catalog the model declares, and reports it
/// identically however many connectors the store holds and whichever Regions they are in —
/// so the Region of every stored connector appears in it.
#[tokio::test]
async fn the_region_catalog_holds_every_region_a_connector_can_be_created_in() {
    let router = emulator();
    let catalog: BTreeSet<String> = AWS_REGIONS.iter().map(|r| (*r).to_string()).collect();

    // Row 0: an empty store. The catalog is the model's, not a projection of what exists.
    let on_empty = reported_regions(&router, "empty store").await;
    assert_eq!(
        on_empty, catalog,
        "case {:?}: expected the modelled Region catalog, got {on_empty:?}",
        "empty store"
    );

    // One row per Region of the catalog, plus the row whose create named none and so took
    // the documented default: after each create the Region that connector lives in must be
    // among the Regions reported, and the reported set must not have drifted.
    let mut asked_for: Vec<Option<&str>> = AWS_REGIONS.iter().map(|r| Some(*r)).collect();
    asked_for.push(None);
    for (n, region) in asked_for.into_iter().enumerate() {
        let case = format!("connector in {}", region.unwrap_or("the default Region"));
        create_connector(&router, &case, &format!("regional-{n}"), region).await;

        let reported = reported_regions(&router, &case).await;
        let lives_in = region.unwrap_or(DEFAULT_AWS_REGION);
        assert!(
            reported.contains(lives_in),
            "case {case:?}: expected the Regions to include {lives_in:?}, got {reported:?}"
        );
        assert_eq!(
            reported, catalog,
            "case {case:?}: expected the modelled Region catalog, got {reported:?}"
        );
    }
}

/// RULE (1), the reporting half: the read writes nothing, so repeated reads answer alike and
/// a read does not change what a later read of any other operation sees.
#[tokio::test]
async fn reading_the_region_catalog_changes_nothing() {
    let router = emulator();
    let id = create_connector(&router, "stored connector", "untouched", Some("eu-west-1")).await;

    let first = reported_regions(&router, "first read").await;
    for n in 0..3 {
        let case = format!("read {n}");
        let again = reported_regions(&router, &case).await;
        assert_eq!(
            again, first,
            "case {case:?}: expected the same Regions as the first read ({first:?}), got {again:?}"
        );
    }

    let fetched = call(&router, "GET", &format!("/voice-connectors/{id}"), None).await;
    assert_eq!(
        fetched.status, 200,
        "case {:?}: expected the connector to still be readable, got HTTP {} with body {:?}",
        "connector after the reads",
        fetched.status,
        String::from_utf8_lossy(&fetched.body)
    );
}

/// One row of the calling-name table: a name the modelled pattern
/// `^$|^[a-zA-Z0-9 ]{2,15}$` admits.
/// Source: `smithy_query(query="shape", shape="CallingName")`.
fn admitted_calling_names() -> Vec<(&'static str, String)> {
    vec![
        ("the minimum length 2", "Ab".to_string()),
        ("the maximum length 15", "a".repeat(15)),
        ("the empty name the pattern admits", String::new()),
        ("digits only", "0123456789".to_string()),
        ("letters either case", "AcmeSupport".to_string()),
        ("inner spaces", "Acme Support 1".to_string()),
    ]
}

/// RULE (2): an account that has never had a calling name set is answered the modelled 200
/// with BOTH optional members absent — an empty document — and stays that way however many
/// times it is read and whatever else the store holds.
#[tokio::test]
async fn an_account_with_no_calling_name_is_answered_an_empty_document() {
    let router = emulator();

    // Rows: the untouched account, the same account read again, and the account after a
    // write to an unrelated resource — none of which sets a calling name.
    for case in ["clean account", "clean account read again"] {
        let reply = call(&router, "GET", "/settings/phone-number", None).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected HTTP 200, got {} with body {:?}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        assert_eq!(
            reply.json(case),
            json!({}),
            "case {case:?}: expected an empty document, got {:?}",
            String::from_utf8_lossy(&reply.body)
        );
    }

    create_connector(&router, "unrelated create", "unrelated", Some("us-west-2")).await;
    let after = call(&router, "GET", "/settings/phone-number", None).await;
    assert_eq!(
        after.json("after an unrelated create"),
        json!({}),
        "case {:?}: expected an empty document, got {:?}",
        "after an unrelated create",
        String::from_utf8_lossy(&after.body)
    );
}

/// RULE (2), the stored half: the read reports the name the last write SET, with the instant
/// of that write — for every form of name the modelled pattern admits — and reports the same
/// value on every later read until another write replaces it.
#[tokio::test]
async fn the_calling_name_a_write_set_is_what_every_later_read_reports() {
    let router = emulator();
    let mut previous_instant: Option<f64> = None;

    for (case, name) in admitted_calling_names() {
        let written = call(
            &router,
            "PUT",
            "/settings/phone-number",
            Some(json!({ "CallingName": name })),
        )
        .await;
        assert_eq!(
            written.status, 204,
            "case {case:?}: expected HTTP 204, got {} with body {:?}",
            written.status,
            String::from_utf8_lossy(&written.body)
        );
        assert!(
            written.body.is_empty(),
            "case {case:?}: expected an empty 204 body, got {:?}",
            String::from_utf8_lossy(&written.body)
        );

        let read = call(&router, "GET", "/settings/phone-number", None).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected HTTP 200, got {} with body {:?}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        let body = read.json(case);
        assert_eq!(
            body["CallingName"],
            json!(name),
            "case {case:?}: expected the submitted CallingName {name:?}, got {}",
            body["CallingName"]
        );
        let instant = iso8601_secs(
            case,
            "CallingNameUpdatedTimestamp",
            &body["CallingNameUpdatedTimestamp"],
        );

        // A second read reports the very same document: the read writes nothing, so neither
        // the name nor the instant moves because it was read.
        let again = call(&router, "GET", "/settings/phone-number", None).await;
        assert_eq!(
            again.json(case),
            body,
            "case {case:?}: expected the second read to report {body}, got {}",
            again.json(case)
        );

        // Each write is at or after the one before it, so the reported instant belongs to
        // the write that set the name rather than to the read that reported it.
        if let Some(earlier) = previous_instant {
            assert!(
                instant >= earlier,
                "case {case:?}: expected an update instant at or after the previous write's \
                 ({earlier}), got {instant}"
            );
        }
        previous_instant = Some(instant);
    }
}

/// RULE (2), the boundary: a name the modelled pattern does NOT admit never becomes the
/// account's setting — it is refused before the handler runs, and the read still reports what
/// the last admitted write set.
#[tokio::test]
async fn a_name_outside_the_published_pattern_is_refused_and_changes_nothing() {
    let router = emulator();
    let kept = "Acme Support";
    call(
        &router,
        "PUT",
        "/settings/phone-number",
        Some(json!({ "CallingName": kept })),
    )
    .await;

    // Rows: one character past each published bound of `^$|^[a-zA-Z0-9 ]{2,15}$`, and a
    // character outside its class.
    let refused: [(&str, String); 3] = [
        ("one character below the minimum length 2", "A".to_string()),
        ("one character past the maximum length 15", "a".repeat(16)),
        ("a character outside the class", "Acme-Support".to_string()),
    ];
    for (case, name) in refused {
        let reply = call(
            &router,
            "PUT",
            "/settings/phone-number",
            Some(json!({ "CallingName": name })),
        )
        .await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        assert_eq!(
            reply.error_code(case),
            MODELLED_RULE_CLASS,
            "case {case:?}: expected the modelled-rule refusal class, got {:?}",
            reply.error_code(case)
        );

        let read = call(&router, "GET", "/settings/phone-number", None).await;
        assert_eq!(
            read.json(case)["CallingName"],
            json!(kept),
            "case {case:?}: expected the refused write to leave {kept:?} in place, got {}",
            read.json(case)["CallingName"]
        );
    }
}
