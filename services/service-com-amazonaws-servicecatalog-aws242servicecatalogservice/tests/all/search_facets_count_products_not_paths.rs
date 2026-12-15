// SPDX-License-Identifier: CC0-1.0

//! What `SearchProducts` says about a catalog whose products are reachable through SEVERAL
//! launch paths each.
//!
//! The rules under test, on the one dimension the other search suites hold fixed — how many
//! launch paths reach each matched product:
//!
//! 1. A search reports PRODUCTS, not the paths that reach them: one `ProductViewSummary`
//!    per matched product, and each aggregation counts that product once, whatever number
//!    of portfolios carry it.
//! 2. An aggregation value is the CATALOG facet the service groups products by — the
//!    account that owns them for `Owner`, the catalog a product came from for
//!    `ProductType` — never a copy of the matched product's own view members, which keep
//!    the owner string and the modelled product type the create supplied.
//! 3. `ProductViewSummary$HasDefaultPath` reports whether a DEFAULT path is designated, so
//!    it stays false however many paths reach the product and a client "call[s]
//!    `ListLaunchPaths` to disambiguate between paths".

use std::collections::BTreeMap;

use serde_json::json;

use crate::harness::{
    aggregation_facet, call, create_portfolio, create_product_of_type, emulator, launch_path_count,
    searched_summary, seed_launch_path, ACCOUNT_ID,
};

/// The owner string `harness::create_product_of_type` supplies at the create — the free-text
/// `ProductViewSummary$Owner` attribute, which the `Owner` FACET must not echo.
const STORED_OWNER: &str = "acme";

/// The product-source facet token a search groups a product authored in Service Catalog
/// under; the facet's vocabulary is not in the model — these are the values AWS answers a
/// product search with.
const SOURCE_SERVICE_CATALOG: &str = "ServiceCatalog";

/// The same facet's token for a product published in AWS Marketplace (`ProductType`
/// `MARKETPLACE`); see [`SOURCE_SERVICE_CATALOG`].
const SOURCE_MARKETPLACE: &str = "Marketplace";

/// RULES 1-3: a catalog of two products, each carried by the same `paths` portfolios, is
/// reported as two product views under one `Owner` facet value and one `ProductType` facet
/// value per source catalog — with no product counted once per path and no default path.
#[tokio::test]
async fn a_search_counts_each_product_once_however_many_paths_reach_it() {
    // Rows differ along the number of launch paths every matched product is reachable
    // through: one (the count a path-counting flag would call a default), and several.
    for paths in [1usize, 2, 3] {
        let case = format!("{paths} launch path(s) per product");
        let router = emulator();

        // Two products of the SAME account and the SAME owner string, of two product types
        // that come from two different catalogs — so the facets must report one `Owner`
        // value counting both and two `ProductType` values counting one each.
        let authored = create_product_of_type(
            &router,
            "authored-product",
            "CLOUD_FORMATION_TEMPLATE",
            &format!("tok-authored-{paths}"),
        )
        .await;
        let published = create_product_of_type(
            &router,
            "published-product",
            "MARKETPLACE",
            &format!("tok-published-{paths}"),
        )
        .await;

        for index in 0..paths {
            let portfolio_id = create_portfolio(
                &router,
                &format!("portfolio-{index}"),
                "acme-provider",
                &[],
                &format!("tok-portfolio-{paths}-{index}"),
            )
            .await;
            seed_launch_path(&router, &authored, &portfolio_id).await;
            seed_launch_path(&router, &published, &portfolio_id).await;
        }

        // Each product really is reachable through every path the row seeded: that is the
        // state the counts below must NOT be a count of.
        for product_id in [&authored, &published] {
            assert_eq!(
                launch_path_count(&router, &case, product_id).await,
                paths,
                "case {case:?}: expected {paths} launch path(s) for {product_id}"
            );
        }

        let (status, found) = call(&router, "SearchProducts", &json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the search to be served, got {status} with {found}"
        );

        // RULE 1: two products in view, each reported once.
        assert_eq!(
            found["ProductViewSummaries"].as_array().map(Vec::len),
            Some(2),
            "case {case:?}: a search reports one view per product, got {found}"
        );

        // RULE 2: the facets count products under the catalog facet values, so the account
        // id carries both products and neither facet echoes the stored owner string.
        assert_eq!(
            aggregation_facet(&case, &found, "Owner"),
            BTreeMap::from([(ACCOUNT_ID.to_string(), 2)]),
            "case {case:?}: both products count once under the owning account id, got {found}"
        );
        assert_eq!(
            aggregation_facet(&case, &found, "ProductType"),
            BTreeMap::from([
                (SOURCE_SERVICE_CATALOG.to_string(), 1),
                (SOURCE_MARKETPLACE.to_string(), 1),
            ]),
            "case {case:?}: each product counts once under the catalog it came from, got {found}"
        );

        // RULES 2 and 3: every product's own view keeps the members the create supplied,
        // and no product has a default path however many paths reach it.
        for (product_id, product_type) in [
            (&authored, "CLOUD_FORMATION_TEMPLATE"),
            (&published, "MARKETPLACE"),
        ] {
            let summary = searched_summary(&case, &found, product_id);
            assert_eq!(
                summary["Owner"].as_str(),
                Some(STORED_OWNER),
                "case {case:?}: the summary keeps the stored owner string, got {summary}"
            );
            assert_eq!(
                summary["Type"].as_str(),
                Some(product_type),
                "case {case:?}: the summary reports the modelled product type, got {summary}"
            );
            assert_eq!(
                summary["HasDefaultPath"].as_bool(),
                Some(false),
                "case {case:?}: no default path is designated for {product_id}, got {summary}"
            );
        }
    }
}
