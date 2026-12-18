// SPDX-License-Identifier: CC0-1.0

//! ONE product has ONE product-view projection, and a catalog search's facets are computed
//! over the matched result rather than copied out of it.
//!
//! The rules under test:
//!
//! 1. Every operation of this service that reports a `ProductViewSummary` reports the SAME
//!    one for a given product: the `Owner` attribute and the modelled `Type` the product
//!    carries, and `HasDefaultPath` false — "indicates whether the product has a default
//!    path. If the product does not have a default path, call `ListLaunchPaths` to
//!    disambiguate between paths" (`smithy_query query="shape" shape="ProductViewSummary"`,
//!    member `HasDefaultPath`, a boolean defaulting to false), and nothing in this API
//!    designates a default path for a product.
//! 2. `SearchProducts`' `ProductViewAggregations` are facets OVER the matched result: the
//!    `Owner` facet is the account the matched products are addressed under, the
//!    `ProductType` facet is the catalog each product came from, and the `Vendor` facet is
//!    the distributor each product names — so changing a product's own attributes changes the
//!    `Vendor` facet, which is keyed on the distributor, and never the other two.
//!
//! The rows differ along the attributes the product carries — the `Owner` the create supplied
//! and then each of a series an `UpdateProduct` sets, chosen to LOOK like facet values (a
//! display string, a well-formed account id that is not this catalog's, the product-source
//! token itself, a principal ARN), with and without a `Distributor` — crossed with the
//! product's source catalog. The readers are asked again after every update, so a reader that
//! projected one product differently from its siblings, or a facet that echoed an attribute,
//! shows up in whichever row changed it.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    aggregation_facet, call, create_portfolio, create_product_of_type, emulator, launch_path_count,
    searched_summary, seed_launch_path, ACCOUNT_ID, SOURCE_MARKETPLACE, SOURCE_SERVICE_CATALOG,
};

/// The `Owner` attribute the shared product seeder supplies
/// (`crate::harness::create_product_of_type`) — what every reader reports until a round sets
/// another.
const SEEDED_OWNER: &str = "acme";

/// One product type, paired with the product-source facet token a search groups a product of
/// that type under.
///
/// Both source tokens are covered: `MARKETPLACE` is the one modelled `ProductType` that names
/// a product published in AWS Marketplace rather than authored here
/// (`smithy_query query="shape" shape="ProductType"`).
const ROWS: [(&str, &str); 2] = [
    ("CLOUD_FORMATION_TEMPLATE", SOURCE_SERVICE_CATALOG),
    ("MARKETPLACE", SOURCE_MARKETPLACE),
];

/// One round of a row: the product's own attributes, as they stand when every reader is asked.
struct Round {
    /// What this round is reported as.
    case: &'static str,
    /// The `Owner` attribute an `UpdateProduct` sets for this round ("the owner of the
    /// product. Contact the product administrator for the significance of this value" —
    /// `smithy_query query="shape" shape="ProductViewSummary"`, member `Owner`, a free-form
    /// string), or `None` to leave the create's own in place.
    owner: Option<String>,
    /// The `Distributor` attribute an `UpdateProduct` sets for this round ("the distributor of
    /// the product", same shape), or `None` to leave the product without one.
    distributor: Option<&'static str>,
}

/// The rounds every row is driven through, in order: the create's own attributes, then each
/// `Owner` a round sets — none of which may reach the `Owner` or `ProductType` facet — and
/// finally a product that also names a distributor, which IS what the `Vendor` facet groups by.
fn rounds() -> Vec<Round> {
    vec![
        Round {
            case: "the attributes the create supplied",
            owner: None,
            distributor: None,
        },
        Round {
            case: "an owner that is a display string",
            owner: Some("Example Owner".to_string()),
            distributor: None,
        },
        Round {
            // Twelve digits, well formed as an account id, and a different account from the
            // one this catalog lives in, so a facet echoing the attribute is visible.
            case: "an owner that is another account's id",
            owner: Some("999999999999".to_string()),
            distributor: None,
        },
        Round {
            case: "an owner that is the product-source token itself",
            owner: Some(SOURCE_SERVICE_CATALOG.to_string()),
            distributor: None,
        },
        Round {
            case: "an owner that is a principal ARN, beside a distributor",
            owner: Some(format!("arn:aws:iam::{ACCOUNT_ID}:root")),
            distributor: Some("acme-distribution"),
        },
    ]
}

/// One search of the whole catalog, answered 200.
async fn search(router: &MultiServiceRouter, case: &str) -> Value {
    let (status, body) = call(router, "SearchProducts", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the search to be served, got {status} with {body}"
    );
    body
}

/// The ONE `ProductViewDetails` entry the ADMIN search reports for `product_id`, as its
/// `ProductViewSummary`.
fn admin_searched_summary(case: &str, body: &Value, product_id: &str) -> Value {
    let matching: Vec<&Value> = body["ProductViewDetails"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no ProductViewDetails in {body}"))
        .iter()
        .filter(|detail| detail["ProductViewSummary"]["ProductId"].as_str() == Some(product_id))
        .collect();
    assert_eq!(
        matching.len(),
        1,
        "case {case:?}: expected {product_id} reported once by the admin search, got {} entries \
         in {body}",
        matching.len()
    );
    matching[0]["ProductViewSummary"].clone()
}

/// Every operation that reports a `ProductViewSummary` for one product, each paired with the
/// summary it reports for `product_id` right now.
async fn reported_projections(
    router: &MultiServiceRouter,
    case: &str,
    product_id: &str,
    view_id: &str,
) -> Vec<(&'static str, Value)> {
    let mut reported: Vec<(&'static str, Value)> = Vec::new();

    let (status, described) = call(router, "DescribeProduct", &json!({"Id": product_id})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the end-user view of {product_id}, got {status} with {described}"
    );
    reported.push(("DescribeProduct", described["ProductViewSummary"].clone()));

    let (status, admin) = call(router, "DescribeProductAsAdmin", &json!({"Id": product_id})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the admin view of {product_id}, got {status} with {admin}"
    );
    reported.push((
        "DescribeProductAsAdmin",
        admin["ProductViewDetail"]["ProductViewSummary"].clone(),
    ));

    let (status, view) = call(router, "DescribeProductView", &json!({"Id": view_id})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the product view {view_id}, got {status} with {view}"
    );
    reported.push(("DescribeProductView", view["ProductViewSummary"].clone()));

    let found = search(router, case).await;
    reported.push((
        "SearchProducts",
        searched_summary(case, &found, product_id).clone(),
    ));

    let (status, admin_found) = call(router, "SearchProductsAsAdmin", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the admin search to be served, got {status} with {admin_found}"
    );
    reported.push((
        "SearchProductsAsAdmin",
        admin_searched_summary(case, &admin_found, product_id),
    ));

    reported
}

/// RULES 1 and 2 over the table: whatever a product's own attributes are set to, every reader
/// of it reports the same projection with no default path, while the search's `Owner` and
/// `ProductType` facets stay the owning account and the product's source catalog and only the
/// `Vendor` facet follows the distributor the product names.
#[tokio::test]
async fn every_reader_agrees_on_one_product_view_and_the_facets_are_not_its_attributes() {
    for (product_type, source) in ROWS {
        // One catalog per row, holding exactly one product, so the facets of a search over the
        // whole catalog are that product's own facet values.
        let router = emulator();
        let portfolio_id = create_portfolio(
            &router,
            &format!("{product_type} projection catalog"),
            "acme",
            &[],
            &format!("tok-projection-{product_type}"),
        )
        .await;
        let name = format!("projection-product-{product_type}");
        let product_id = create_product_of_type(
            &router,
            &name,
            product_type,
            &format!("tok-projection-product-{product_type}"),
        )
        .await;
        // An end user reaches a product only through a launch path, so the end-user readers
        // need the one this seeds — and a product reachable through exactly one path still has
        // no DEFAULT path.
        seed_launch_path(&router, &product_id, &portfolio_id).await;
        assert_eq!(
            launch_path_count(&router, product_type, &product_id).await,
            1,
            "case {product_type:?}: expected the one seeded launch path for {product_id}"
        );

        // The product view's own id, which `DescribeProductView` is asked by.
        let (status, admin) = call(&router, "DescribeProductAsAdmin", &json!({"Id": product_id}))
            .await;
        assert_eq!(
            status, 200,
            "case {product_type:?}: expected the admin view of {product_id}, got {status} with \
             {admin}"
        );
        let view_id = admin["ProductViewDetail"]["ProductViewSummary"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {product_type:?}: no product view id in {admin}"))
            .to_string();

        let mut owner = SEEDED_OWNER.to_string();
        let mut distributor: Option<&str> = None;
        for round in rounds() {
            let case = format!("a {product_type} product with {}", round.case);

            // What this round sets, through the one operation that changes a product's own
            // attributes. Its OWN answer carries the product view too, so it is asked to
            // report the projection alongside the readers.
            let mut updated: Option<Value> = None;
            if round.owner.is_some() || round.distributor.is_some() {
                let mut request = json!({"Id": product_id});
                if let Some(new_owner) = &round.owner {
                    request["Owner"] = json!(new_owner);
                }
                if let Some(new_distributor) = round.distributor {
                    request["Distributor"] = json!(new_distributor);
                }
                let (status, body) = call(&router, "UpdateProduct", &request).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the update to be served, got {status} with {body}"
                );
                if let Some(new_owner) = &round.owner {
                    owner = new_owner.clone();
                }
                if let Some(new_distributor) = round.distributor {
                    distributor = Some(new_distributor);
                }
                updated = Some(body["ProductViewDetail"]["ProductViewSummary"].clone());
            }

            let mut projections = reported_projections(&router, &case, &product_id, &view_id).await;
            if let Some(summary) = updated {
                projections.push(("UpdateProduct", summary));
            }

            // RULE 1: every reader reports the product's own attributes and no default path.
            for (reader, summary) in &projections {
                assert_eq!(
                    summary["HasDefaultPath"].as_bool(),
                    Some(false),
                    "case {case:?}: {reader} must report no default path, got {summary}"
                );
                assert_eq!(
                    summary["Owner"].as_str(),
                    Some(owner.as_str()),
                    "case {case:?}: {reader} must report the stored owner attribute, got {summary}"
                );
                assert_eq!(
                    summary["Type"].as_str(),
                    Some(product_type),
                    "case {case:?}: {reader} must report the modelled product type, got {summary}"
                );
                assert_eq!(
                    summary["ProductId"].as_str(),
                    Some(product_id.as_str()),
                    "case {case:?}: {reader} must report the product it was asked for, got \
                     {summary}"
                );
                assert_eq!(
                    summary["Name"].as_str(),
                    Some(name.as_str()),
                    "case {case:?}: {reader} must report the product's name, got {summary}"
                );
            }

            // ONE projection: every reader of a product reports it the same way, member for
            // member.
            let (first_reader, first) = &projections[0];
            for (reader, summary) in &projections[1..] {
                assert_eq!(
                    summary, first,
                    "case {case:?}: {reader} reports a different product view than {first_reader}"
                );
            }

            // RULE 2: the facets of the search that matched this product.
            let found = search(&router, &case).await;
            assert_eq!(
                aggregation_facet(&case, &found, "Owner"),
                BTreeMap::from([(ACCOUNT_ID.to_string(), 1)]),
                "case {case:?}: the Owner facet is the account the product is addressed under, \
                 got {found}"
            );
            assert_eq!(
                aggregation_facet(&case, &found, "ProductType"),
                BTreeMap::from([(source.to_string(), 1)]),
                "case {case:?}: the ProductType facet is the catalog the product came from, got \
                 {found}"
            );
            // The `Vendor` facet IS keyed on an attribute — the distributor — so it is empty
            // until the product names one, and carries exactly it afterwards.
            let expected_vendor: BTreeMap<String, i64> = distributor
                .map(|vendor| BTreeMap::from([(vendor.to_string(), 1)]))
                .unwrap_or_default();
            assert_eq!(
                aggregation_facet(&case, &found, "Vendor"),
                expected_vendor,
                "case {case:?}: the Vendor facet is the distributor the product names, got {found}"
            );
        }
    }
}
