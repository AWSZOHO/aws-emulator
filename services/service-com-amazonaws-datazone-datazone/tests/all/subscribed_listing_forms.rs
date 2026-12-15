// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the `forms` a SUBSCRIBED asset listing reports.
//!
//! The rule under test, asserted over a TABLE of published entities rather than one
//! request: every operation that reports a subscribed listing reports, as the modelled
//! `Forms` string, the service's own descriptive form for the published entity — one JSON
//! object keyed by that form's name, whose content states how the entity is named and, when
//! it has one, how it is described — whatever metadata forms the producer attached to the
//! entity. The producer's own form input is the CATALOG's record of the publication and is
//! what a read of the listing reports, which the cases here assert beside it so the two
//! surfaces cannot be confused for one another.
//!
//! Every assertion is made on the HTTP answer alone: the subscription-request create and
//! its reader, the accept that grants a pending ask, and the subscription reads the grant
//! is visible through. A handler answering from the asset's stored `formsInput` instead of
//! from this projection fails here.

use crate::harness::{attribute_project_to, Emulator};
use serde_json::{json, Value};
use service_com_amazonaws_datazone_datazone::state::{
    SUBSCRIPTION_REQUEST_STATUS_ACCEPTED, SUBSCRIPTION_REQUEST_STATUS_PENDING,
};

/// The form name the service reports its own descriptive form under, read from the
/// service's own constant so a drift between it and the value on the wire fails here.
const SERVICE_FORM_NAME: &str =
    service_com_amazonaws_datazone_datazone::state::SUBSCRIBED_LISTING_FORM_NAME;

/// `ListingName`'s modelled length bound (smithy_query shape="ListingName"), which is what
/// clips the name a listing records for a longer-named entity.
const LISTING_NAME_MAX_LEN: usize = 64;

/// A DataZone user profile id of the form the model admits (smithy_query
/// shape="UserProfileId"), and NOT the one this emulator authenticates the caller as, so a
/// project attributed to it is one the caller does not own and an ask against its listing
/// awaits a decision.
const ANOTHER_OWNER: &str = "a21c5b80-2d3e-4f11-8ab7-0c1d2e3f4a5c";

/// The document a subscribed listing's `forms` string must parse to for an entity named
/// `name` and described by `description` (empty when it has none).
///
/// Shared with [`crate::subscription_requests`], so the two suites cannot assert two
/// different projections of one published entity.
pub(crate) fn service_form_document(name: &str, description: &str) -> Value {
    let mut content = serde_json::Map::new();
    content.insert("name".to_string(), json!(name));
    if !description.is_empty() {
        content.insert("description".to_string(), json!(description));
    }
    json!({ SERVICE_FORM_NAME: Value::Object(content) })
}

/// One published entity and what the rule says a subscribed listing reports for it.
struct FormsCase {
    label: &'static str,
    /// The `CreateAsset` body, minus `owningProjectIdentifier` (filled by the fixture).
    asset: Value,
    /// The name the LISTING records for it — the entity's own, clipped to the listing's
    /// modelled bound.
    expect_name: String,
    /// The description the listing records, empty when the entity has none.
    expect_description: String,
    /// The document a read of the LISTING must report under `item.assetListing.forms`:
    /// the producer's own form input, keyed by form name. Absent when the entity carries
    /// no form at all.
    expect_catalog_forms: Option<Value>,
}

/// The rows differ along what the rule generalises over: whether the published entity
/// carries no form, one form or several, whether a form's content is JSON or not, whether
/// the entity is described, and whether its name fits the listing's own bound.
fn forms_cases() -> Vec<FormsCase> {
    let long_name = "quarterly-orders-fact-table-".repeat(4);
    vec![
        FormsCase {
            label: "an entity with no form and no description",
            asset: json!({ "name": "plain-asset" }),
            expect_name: "plain-asset".to_string(),
            expect_description: String::new(),
            expect_catalog_forms: None,
        },
        FormsCase {
            label: "a described entity carrying one JSON form",
            asset: json!({
                "name": "orders-table",
                "description": "the orders fact table",
                "formsInput": [{
                    "formName": "Feed",
                    "content": "{\"region_code\":\"emea\",\"refresh\":\"hourly\"}",
                }],
            }),
            expect_name: "orders-table".to_string(),
            expect_description: "the orders fact table".to_string(),
            expect_catalog_forms: Some(json!({
                "Feed": { "region_code": "emea", "refresh": "hourly" },
            })),
        },
        FormsCase {
            label: "a described entity carrying two forms, one of them not JSON",
            asset: json!({
                "name": "shipments-table",
                "description": "d".repeat(512),
                "formsInput": [
                    { "formName": "OwnershipForm", "content": "{\"owner\":\"data-eng\"}" },
                    { "formName": "Plain", "content": "not json" },
                ],
            }),
            expect_name: "shipments-table".to_string(),
            expect_description: "d".repeat(512),
            expect_catalog_forms: Some(json!({
                "OwnershipForm": { "owner": "data-eng" },
                "Plain": "not json",
            })),
        },
        FormsCase {
            label: "an undescribed entity whose name is longer than a listing's bound",
            asset: json!({
                "name": long_name.clone(),
                "formsInput": [{ "formName": "NoContent" }],
            }),
            expect_name: long_name.chars().take(LISTING_NAME_MAX_LEN).collect(),
            expect_description: String::new(),
            expect_catalog_forms: Some(json!({ "NoContent": Value::Null })),
        },
    ]
}

/// Create the asset type every case publishes against, answering nothing: the type carries
/// the empty `formsInput` the docs allow, so what a case varies is the ASSET's forms.
async fn asset_type(dz: &Emulator, domain: &str, producer: &str, name: &str) {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/asset-types"),
            Some(json!({
                "name": name,
                "owningProjectIdentifier": producer,
                "formsInput": {},
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating asset type {name:?}: expected 201, got {} {:?}",
        created.status, created.body
    );
}

/// Publish `asset` (a `CreateAsset` body) owned by `producer` into the catalog, answering
/// the asset id and the listing id the change set recorded it under.
async fn publish(
    dz: &Emulator,
    domain: &str,
    producer: &str,
    type_name: &str,
    mut asset: Value,
) -> (String, String) {
    asset["owningProjectIdentifier"] = json!(producer);
    asset["typeIdentifier"] = json!(type_name);
    let created = dz
        .call("POST", &format!("/v2/domains/{domain}/assets"), Some(asset))
        .await;
    assert_eq!(
        created.status, 201,
        "creating the asset: expected 201, got {} {:?}",
        created.status, created.body
    );
    let asset_id = created.s("id");
    let published = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/listings/change-set"),
            Some(json!({
                "entityIdentifier": asset_id,
                "entityType": "ASSET",
                "action": "PUBLISH",
            })),
        )
        .await;
    assert_eq!(
        published.status, 200,
        "publishing the asset: expected 200, got {} {:?}",
        published.status, published.body
    );
    (asset_id, published.s("listingId"))
}

/// The `forms` string of the subscribed listing at `path` within `body`, parsed back from
/// the modelled `Forms` string, or `Value::Null` when the member is absent — so an
/// assertion message says "absent" rather than failing to parse.
fn subscribed_forms(body: &Value, pointer: &str) -> Value {
    body.pointer(pointer)
        .and_then(Value::as_str)
        .map(|forms| {
            serde_json::from_str::<Value>(forms)
                .unwrap_or_else(|_| panic!("the forms member is a JSON document, got {forms:?}"))
        })
        .unwrap_or(Value::Null)
}

/// Ask for access to `listing` on behalf of `principal`, answering the create's response.
async fn ask(dz: &Emulator, domain: &str, listing: &str, principal: &str) -> Value {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/subscription-requests"),
            Some(json!({
                "subscribedPrincipals": [{ "project": { "identifier": principal } }],
                "subscribedListings": [{ "identifier": listing }],
                "requestReason": "the consumer needs the published asset",
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "asking for access to {listing:?}: expected 201, got {} {:?}",
        created.status, created.body
    );
    created.body
}

#[tokio::test]
async fn a_subscribed_listing_reports_the_services_own_form_for_the_published_entity() {
    let dz = Emulator::new();
    let domain = dz.available_domain("subscribed-listing-forms").await;
    let producer = dz.project(&domain, "producer").await;

    for (index, case) in forms_cases().into_iter().enumerate() {
        let type_name = format!("FormsCaseType{index}");
        asset_type(&dz, &domain, &producer, &type_name).await;
        let (asset_id, listing) =
            publish(&dz, &domain, &producer, &type_name, case.asset.clone()).await;
        let expected = service_form_document(&case.expect_name, &case.expect_description);

        // The ask itself: the caller owns the producing project, so it resolves when it is
        // made and the access it asks for is granted with it.
        let created = ask(&dz, &domain, &listing, &producer).await;
        assert_eq!(
            created.get("status").and_then(Value::as_str),
            Some(SUBSCRIPTION_REQUEST_STATUS_ACCEPTED),
            "case {:?}: the owner's own ask resolves when it is made, got {created:?}",
            case.label
        );
        assert_eq!(
            subscribed_forms(&created, "/subscribedListings/0/item/assetListing/forms"),
            expected,
            "case {:?}: the create reports the service's descriptive form for the published \
             entity, got {created:?}",
            case.label
        );

        // The reader of the same record reports the same document.
        let request_id = created
            .get("id")
            .and_then(Value::as_str)
            .expect("the created request reports an id")
            .to_string();
        let read = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/subscription-requests/{request_id}"),
                None,
            )
            .await;
        assert_eq!(
            read.status, 200,
            "case {:?}: reading the request back: expected 200, got {} {:?}",
            case.label, read.status, read.body
        );
        assert_eq!(
            subscribed_forms(&read.body, "/subscribedListings/0/item/assetListing/forms"),
            expected,
            "case {:?}: the reader reports the same forms the create did, got {:?}",
            case.label,
            read.body
        );

        // The access the resolved ask granted is read through the subscription surface,
        // which reports that same document.
        let listed = dz
            .call("GET", &format!("/v2/domains/{domain}/subscriptions"), None)
            .await;
        assert_eq!(
            listed.status, 200,
            "case {:?}: listing subscriptions: expected 200, got {} {:?}",
            case.label, listed.status, listed.body
        );
        let held = listed
            .body
            .get("items")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter(|item| {
                        item.pointer("/subscribedListing/id").and_then(Value::as_str)
                            == Some(listing.as_str())
                    })
                    .cloned()
                    .collect::<Vec<Value>>()
            })
            .unwrap_or_default();
        assert_eq!(
            held.len(),
            1,
            "case {:?}: the resolved ask granted exactly one subscription on {listing:?}, got \
             {:?}",
            case.label,
            listed.body
        );
        assert_eq!(
            subscribed_forms(&held[0], "/subscribedListing/item/assetListing/forms"),
            expected,
            "case {:?}: the subscription reports the same forms, got {:?}",
            case.label,
            held[0]
        );

        // And the CATALOG's own read of the same listing still reports the producer's form
        // input: the two surfaces report different documents, which is what the rule says.
        let catalog = dz
            .call("GET", &format!("/v2/domains/{domain}/listings/{listing}"), None)
            .await;
        assert_eq!(
            catalog.status, 200,
            "case {:?}: reading the listing: expected 200, got {} {:?}",
            case.label, catalog.status, catalog.body
        );
        let catalog_forms = catalog
            .body
            .pointer("/item/assetListing/forms")
            .and_then(Value::as_str)
            .map(|forms| {
                serde_json::from_str::<Value>(forms).expect("the listing's forms are a document")
            });
        assert_eq!(
            catalog_forms, case.expect_catalog_forms,
            "case {:?}: the catalog read reports the published entity's own forms, got {:?}",
            case.label, catalog.body
        );
        assert_eq!(
            catalog
                .body
                .pointer("/item/assetListing/assetId")
                .and_then(Value::as_str),
            Some(asset_id.as_str()),
            "case {:?}: and reports them for the asset that was published, got {:?}",
            case.label,
            catalog.body
        );
    }
}

#[tokio::test]
async fn accepting_a_pending_ask_reports_the_same_forms_the_create_reported() {
    let (dz, engine) = Emulator::with_engine();
    let domain = dz.available_domain("accepted-subscribed-listing-forms").await;
    let producer = dz.project(&domain, "producer").await;
    let consumer = dz.project(&domain, "consumer").await;

    for (index, case) in forms_cases().into_iter().enumerate() {
        let type_name = format!("AcceptedFormsCaseType{index}");
        asset_type(&dz, &domain, &producer, &type_name).await;
        let (_, listing) = publish(&dz, &domain, &producer, &type_name, case.asset.clone()).await;
        // The producing project belongs to somebody else, so the ask awaits a decision and
        // there is an accept to take.
        attribute_project_to(&engine, &domain, &producer, ANOTHER_OWNER);
        let expected = service_form_document(&case.expect_name, &case.expect_description);

        let created = ask(&dz, &domain, &listing, &consumer).await;
        assert_eq!(
            created.get("status").and_then(Value::as_str),
            Some(SUBSCRIPTION_REQUEST_STATUS_PENDING),
            "case {:?}: an ask against somebody else's listing awaits a decision, got \
             {created:?}",
            case.label
        );
        let request_id = created
            .get("id")
            .and_then(Value::as_str)
            .expect("the created request reports an id")
            .to_string();

        let accepted = dz
            .call(
                "PUT",
                &format!("/v2/domains/{domain}/subscription-requests/{request_id}/accept"),
                Some(json!({ "decisionComment": "approved for the quarterly report" })),
            )
            .await;
        assert_eq!(
            accepted.status, 200,
            "case {:?}: accepting the ask: expected 200, got {} {:?}",
            case.label, accepted.status, accepted.body
        );
        assert_eq!(
            subscribed_forms(
                &accepted.body,
                "/subscribedListings/0/item/assetListing/forms"
            ),
            expected,
            "case {:?}: the accept reports the forms the create reported, got {:?}",
            case.label,
            accepted.body
        );
    }
}
