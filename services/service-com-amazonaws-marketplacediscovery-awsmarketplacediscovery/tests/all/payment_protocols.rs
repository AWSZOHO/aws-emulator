// SPDX-License-Identifier: CC0-1.0

//! The PAYMENT PROTOCOLS a listing supports, and the search surface that filters on them.
//!
//! THE RULE UNDER TEST, over the class rather than over one listing: a listing reports exactly
//! the payment protocols its products' fulfillment options accept.
//! `ListingSummary$paymentProtocols` is "[t]he payment protocols that the listing supports",
//! and the only place this model states that a protocol is accepted is an API fulfillment
//! option's agentic-commerce access model
//! (`ApiAgenticCommerceConfiguration$paymentProtocols`) — so the listing's list is the
//! de-duplicated union of its products' options', a listing no option of which accepts one
//! reports no such member, and the `PAYMENT_PROTOCOL` facet and filter read that same
//! projection: a protocol the facet counts selects exactly the listings it was counted over.
//!
//! Every value here is read back out of the service rather than written by hand: the suite
//! walks the catalog, reads each product's fulfillment options, and computes what each listing
//! must report from them. Every request goes through the `MultiServiceRouter`, so the
//! protocol, the routing table and the framework's input walk are exercised end to end.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_marketplacediscovery_awsmarketplacediscovery::ops::types::{
    API_PAYMENT_PROTOCOL_VALUES, PAYMENT_PROTOCOL_TYPE_VALUES,
};

use crate::catalog_drilldown::{array, ok, router, text, whole_catalog};

/// Every fulfillment option of one product, paged to exhaustion.
async fn fulfillment_options(router: &MultiServiceRouter, product_id: &str) -> Vec<Value> {
    let mut options: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut input = json!({ "productId": product_id, "maxResults": 25 });
        if let Some(token) = &token {
            input["nextToken"] = json!(token);
        }
        let body = ok(router, "listFulfillmentOptions", &input).await;
        options.extend(array(&body, "fulfillmentOptions"));
        match body.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
        assert!(
            options.len() < 1_000,
            "case {product_id}: paging must terminate, collected {}",
            options.len()
        );
    }
    options
}

/// The payment protocols one fulfillment option accepts, read off its agentic-commerce access
/// model — and none at all for an option that publishes no such model.
fn accepted_protocols(option: &Value) -> Vec<String> {
    let Some(api) = option.get("apiFulfillmentOption") else {
        return Vec::new();
    };
    array(api, "accessModels")
        .iter()
        .filter_map(|model| model.get("agenticCommerce").cloned())
        .flat_map(|agentic| {
            array(&agentic, "paymentProtocols")
                .iter()
                .filter_map(|protocol| protocol.as_str().map(ToString::to_string))
                .collect::<Vec<String>>()
        })
        .collect()
}

/// What each listing of the catalog must report in `paymentProtocols`, computed from its own
/// products' fulfillment options.
async fn expected_protocols(router: &MultiServiceRouter) -> BTreeMap<String, BTreeSet<String>> {
    let mut expected: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for summary in whole_catalog(router).await {
        let listing_id = text(&summary, "listingId");
        let mut protocols: BTreeSet<String> = BTreeSet::new();
        for associated in array(&summary, "associatedEntities") {
            let Some(product) = associated.get("product") else {
                continue;
            };
            let product_id = text(product, "productId");
            for option in fulfillment_options(router, &product_id).await {
                protocols.extend(accepted_protocols(&option));
            }
        }
        expected.insert(listing_id, protocols);
    }
    assert!(
        expected.values().any(|protocols| !protocols.is_empty()),
        "case the whole catalog: some listing must support a payment protocol, or this suite \
         asserts nothing"
    );
    assert!(
        expected.values().any(BTreeSet::is_empty),
        "case the whole catalog: some listing must support none, or the absent-member rule \
         asserts nothing"
    );
    expected
}

/// The payment protocols a listing summary reports, as a set.
fn reported_protocols(summary: &Value) -> BTreeSet<String> {
    array(summary, "paymentProtocols")
        .iter()
        .map(|protocol| text(protocol, "paymentProtocolType"))
        .collect()
}

/// RULE: a listing reports exactly the payment protocols its products' options accept, with
/// `displayName` on every one of them, and no member at all when its options accept none.
#[tokio::test]
async fn a_listing_reports_the_payment_protocols_its_fulfillment_options_accept() {
    let router = router();
    let expected = expected_protocols(&router).await;
    for summary in whole_catalog(&router).await {
        let listing_id = text(&summary, "listingId");
        let want = expected.get(&listing_id).cloned().unwrap_or_default();
        assert_eq!(
            reported_protocols(&summary),
            want,
            "case {listing_id}: expected the protocols its options accept, got {summary}"
        );
        assert_eq!(
            summary.get("paymentProtocols").is_some(),
            !want.is_empty(),
            "case {listing_id}: an optional member is reported only where the record has a \
             value for it, got {summary}"
        );
        for protocol in array(&summary, "paymentProtocols") {
            let protocol_type = text(&protocol, "paymentProtocolType");
            assert!(
                PAYMENT_PROTOCOL_TYPE_VALUES.contains(&protocol_type.as_str()),
                "case {listing_id}: {protocol_type} must be a modelled PaymentProtocolType, \
                 which are {PAYMENT_PROTOCOL_TYPE_VALUES:?}"
            );
            assert!(
                !text(&protocol, "displayName").trim().is_empty(),
                "case {listing_id}: PaymentProtocol$displayName is required and non-blank, got \
                 {protocol}"
            );
        }
    }
}

/// The protocol an access model accepts is one the listing surface can report: the two enums
/// the model declares for a payment protocol carry the same values.
#[test]
fn an_accepted_protocol_is_one_a_listing_can_report() {
    for protocol in API_PAYMENT_PROTOCOL_VALUES {
        assert!(
            PAYMENT_PROTOCOL_TYPE_VALUES.contains(protocol),
            "case {protocol}: a protocol an access model accepts must be one a listing can \
             report, which are {PAYMENT_PROTOCOL_TYPE_VALUES:?}"
        );
    }
}

/// RULE: the `PAYMENT_PROTOCOL` facet counts the listings that support each protocol, and
/// passing a counted value back as a `PAYMENT_PROTOCOL` filter selects exactly those listings.
#[tokio::test]
async fn the_payment_protocol_facet_and_filter_read_the_same_projection() {
    let router = router();
    let expected = expected_protocols(&router).await;

    let facets = ok(
        &router,
        "searchFacets",
        &json!({ "facetTypes": ["PAYMENT_PROTOCOL"] }),
    )
    .await;
    let counted = facets
        .get("listingFacets")
        .and_then(|map| map.get("PAYMENT_PROTOCOL"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(
        !counted.is_empty(),
        "case the whole catalog: the PAYMENT_PROTOCOL facet must report the protocols the \
         catalog supports, got {facets}"
    );

    // Rows: every protocol the facet counts; every protocol the model declares that the
    // facet counted none (none today, one as soon as `PaymentProtocolType` grows); and a
    // value outside the enum — a filter value is a term, so a value nothing carries selects
    // nothing rather than failing.
    let mut rows: Vec<String> = counted
        .iter()
        .map(|facet| text(facet, "value"))
        .collect::<Vec<String>>();
    let uncounted: Vec<String> = PAYMENT_PROTOCOL_TYPE_VALUES
        .iter()
        .filter(|protocol| !rows.iter().any(|counted| counted == *protocol))
        .map(|protocol| (*protocol).to_string())
        .collect();
    rows.extend(uncounted);
    rows.push("NOT_A_PAYMENT_PROTOCOL".to_string());

    for value in rows {
        let facet_count = counted
            .iter()
            .find(|facet| text(facet, "value") == value)
            .and_then(|facet| facet.get("count").and_then(Value::as_u64))
            .unwrap_or(0);
        let want: BTreeSet<String> = expected
            .iter()
            .filter(|(_, protocols)| protocols.contains(&value))
            .map(|(listing_id, _)| listing_id.clone())
            .collect();
        assert_eq!(
            u64::try_from(want.len()).unwrap_or(u64::MAX),
            facet_count,
            "case PAYMENT_PROTOCOL={value}: the facet counts the listings that support it, \
             got {counted:?}"
        );

        let filtered = ok(
            &router,
            "searchListings",
            &json!({
                "maxResults": 100,
                "filters": [
                    { "filterType": "PAYMENT_PROTOCOL", "filterValues": [value.clone()] },
                ],
            }),
        )
        .await;
        let selected: BTreeSet<String> = array(&filtered, "listingSummaries")
            .iter()
            .map(|summary| text(summary, "listingId"))
            .collect();
        assert_eq!(
            selected, want,
            "case PAYMENT_PROTOCOL={value}: the filter must select the listings that support \
             it, got {filtered}"
        );
    }
}
