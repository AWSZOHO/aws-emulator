// SPDX-License-Identifier: CC0-1.0

//! What a product VIEW says about a product, over the wire: the facet values a catalog
//! search groups products by, and whether a product has a DEFAULT launch path.
//!
//! Two rules under test:
//!
//! 1. `SearchProducts`' `ProductViewAggregations` are FACETS over the matched result, not a
//!    copy of each product's own members: the `Owner` facet groups products by the account
//!    that owns the catalog they live in (one 12-digit account id), and the `ProductType`
//!    facet by the catalog a product came FROM — `ServiceCatalog` for a product authored
//!    in Service Catalog, `Marketplace` for one published in AWS Marketplace — while the
//!    product's own `ProductViewSummary$Owner` and `$Type` keep the values the create
//!    supplied.
//! 2. `ProductViewSummary$HasDefaultPath` reports whether a DEFAULT launch path is
//!    designated for the product. Nothing in this API designates one, and the number of
//!    paths a product is reachable through does not: so every read of a product reports it
//!    false, and a client "call[s] `ListLaunchPaths` to disambiguate between paths".
//!
//! Each suite drives a table whose rows differ along what the rules generalise over — the
//! product type (every value the model declares), the owner string the create supplied,
//! and how many launch paths reach the product (none, one, several).

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, create_portfolio, emulator, error_code, seed_launch_path, ACCOUNT_ID};

/// Every value the modelled `ProductType` declares
/// (`smithy_query query="shape" shape="ProductType"`: CLOUD_FORMATION_TEMPLATE |
/// MARKETPLACE | TERRAFORM_OPEN_SOURCE | TERRAFORM_CLOUD | EXTERNAL), paired with the
/// product-source facet token a search groups a product of that type under.
///
/// The facet's vocabulary is not in the model: these are the values AWS answers a product
/// search with — the catalog the product came from, which is AWS Marketplace for the one
/// product type that names a product published there and Service Catalog for every other.
const PRODUCT_TYPE_FACETS: [(&str, &str); 5] = [
    ("CLOUD_FORMATION_TEMPLATE", "ServiceCatalog"),
    ("MARKETPLACE", "Marketplace"),
    ("TERRAFORM_OPEN_SOURCE", "ServiceCatalog"),
    ("TERRAFORM_CLOUD", "ServiceCatalog"),
    ("EXTERNAL", "ServiceCatalog"),
];

/// The modelled refusal of a product the end-user view cannot reach
/// (`DescribeProduct` errors: `InvalidParametersException` | `ResourceNotFoundException`,
/// both HTTP 400).
const NOT_FOUND: &str = "ResourceNotFoundException";

/// Create one product of `product_type` whose `Owner` attribute is `owner`, and answer the
/// id the service minted.
///
/// The shared seeder fixes the owner, and the owner is exactly the attribute these suites
/// vary — a facet must not echo it — so this is the create that varies it.
async fn create_owned_product(
    router: &MultiServiceRouter,
    name: &str,
    owner: &str,
    product_type: &str,
    token: &str,
) -> String {
    // The first version's `Type` is the `ProvisioningArtifactType` of the product type:
    // the two enums share every name but `MARKETPLACE`'s
    // (`smithy_query query="shape" shape="ProvisioningArtifactType"`).
    let artifact_type = match product_type {
        "MARKETPLACE" => "MARKETPLACE_AMI",
        shared => shared,
    };
    let (status, created) = call(
        router,
        "CreateProduct",
        &json!({
            "Name": name,
            "Owner": owner,
            "ProductType": product_type,
            "ProvisioningArtifactParameters": {
                "Name": "v1",
                "Type": artifact_type,
                // The accepted `Info` keys are the model's own:
                // `ProvisioningArtifactProperties$Info` documents
                // "Keys accepted: [ LoadTemplateFromURL, ImportFromPhysicalId ]".
                "Info": {"LoadTemplateFromURL": "https://example.invalid/template.json"},
            },
            "IdempotencyToken": token,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateProduct {name:?}: expected 200, got {status} with {created}"
    );
    // The create answers the same product view every later read of it does, so the flag
    // under test is asserted on it here too.
    assert_eq!(
        created
            .pointer("/ProductViewDetail/ProductViewSummary/HasDefaultPath")
            .and_then(Value::as_bool),
        Some(false),
        "CreateProduct {name:?}: a product no path yet reaches has no default path, got {created}"
    );
    created["ProductViewDetail"]["ProductViewSummary"]["ProductId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateProduct {name:?}: no ProductId in {created}"))
        .to_string()
}

/// One search, answered 200.
async fn search(router: &MultiServiceRouter, case: &str, request: &Value) -> Value {
    let (status, body) = call(router, "SearchProducts", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the search to be served, got {status} with {body}"
    );
    body
}

/// One facet of a search, as a value -> count map.
fn facet(case: &str, body: &Value, aggregation: &str) -> BTreeMap<String, i64> {
    body["ProductViewAggregations"][aggregation]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no {aggregation} aggregation in {body}"))
        .iter()
        .map(|pair| {
            let value = pair["Value"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a facet value with no Value: {pair}"))
                .to_string();
            let count = pair["ApproximateCount"]
                .as_i64()
                .unwrap_or_else(|| panic!("case {case:?}: a facet value with no count: {pair}"));
            (value, count)
        })
        .collect()
}

/// The summary a search reports for `product_id`.
fn summary_of<'a>(case: &str, body: &'a Value, product_id: &str) -> &'a Value {
    body["ProductViewSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no ProductViewSummaries in {body}"))
        .iter()
        .find(|summary| summary["ProductId"].as_str() == Some(product_id))
        .unwrap_or_else(|| panic!("case {case:?}: no summary for {product_id} in {body}"))
}

/// RULE 1: the `Owner` facet is the owning account id and the `ProductType` facet is the
/// catalog the product came from, for every product type the model declares — while the
/// product's own summary keeps the owner string and the modelled type the create supplied.
#[tokio::test]
async fn the_search_facets_group_by_owning_account_and_product_source() {
    let router = emulator();
    let portfolio_id = create_portfolio(&router, "faceted catalog", "acme", &[], "tok-facet").await;

    // Rows: one product per modelled product type, each with its OWN owner string, so a
    // facet that echoed the product's `Owner` would report five values instead of one.
    let mut products: Vec<(&str, &str, String)> = Vec::new();
    for (index, (product_type, expected_facet)) in PRODUCT_TYPE_FACETS.iter().enumerate() {
        let name = format!("facet-product-{index}");
        let owner = format!("owner-team-{index}");
        let product_id = create_owned_product(
            &router,
            &name,
            &owner,
            product_type,
            &format!("tok-facet-{index}"),
        )
        .await;
        seed_launch_path(&router, &product_id, &portfolio_id).await;
        products.push((product_type, expected_facet, product_id));
    }

    // One product at a time: the facets of a result of exactly one product are that
    // product's own facet values, which is what pins each row's token.
    for (product_type, expected_facet, product_id) in &products {
        let case = format!("the {product_type} product alone");
        let found = search(
            &router,
            &case,
            &json!({"Filters": {"ProductType": [product_type]}}),
        )
        .await;
        assert_eq!(
            facet(&case, &found, "Owner"),
            BTreeMap::from([(ACCOUNT_ID.to_string(), 1)]),
            "case {case:?}: the Owner facet is the owning account id, got {found}"
        );
        assert_eq!(
            facet(&case, &found, "ProductType"),
            BTreeMap::from([((*expected_facet).to_string(), 1)]),
            "case {case:?}: the ProductType facet is the catalog the product came from, got \
             {found}"
        );
        // The product's own members are untouched by the facets: the summary still carries
        // the owner string the create supplied and the modelled product type.
        let summary = summary_of(&case, &found, product_id);
        assert_eq!(
            summary["Type"].as_str(),
            Some(*product_type),
            "case {case:?}: the summary reports the modelled product type, got {summary}"
        );
        assert!(
            summary["Owner"]
                .as_str()
                .is_some_and(|owner| owner.starts_with("owner-team-")),
            "case {case:?}: the summary reports the stored owner string, got {summary}"
        );
    }

    // The whole catalog: one entry per DISTINCT facet value, counting the products that
    // carry it — five products of one account under one `Owner` value, and the four
    // Service-Catalog-authored products beside the one Marketplace product.
    let case = "the whole faceted catalog";
    let found = search(&router, case, &json!({})).await;
    assert_eq!(
        facet(case, &found, "Owner"),
        BTreeMap::from([(ACCOUNT_ID.to_string(), 5)]),
        "case {case:?}: every product of the account counts under its account id, got {found}"
    );
    let mut expected_types: BTreeMap<String, i64> = BTreeMap::new();
    for (_, expected_facet, _) in &products {
        *expected_types
            .entry((*expected_facet).to_string())
            .or_default() += 1;
    }
    assert_eq!(
        facet(case, &found, "ProductType"),
        expected_types,
        "case {case:?}: each product counts under the catalog it came from, got {found}"
    );
}

/// RULE 2: no product has a default path, however many launch paths reach it — and every
/// read of the product agrees, while `ListLaunchPaths` reports the paths themselves.
#[tokio::test]
async fn no_product_has_a_default_path_however_many_paths_reach_it() {
    // Rows differ along the COUNT of launch paths: none at all, exactly one (the count a
    // path-counting flag would call the default), and several.
    for paths in [0usize, 1, 2, 3] {
        let case = format!("{paths} launch path(s)");
        let router = emulator();
        let product_id = create_owned_product(
            &router,
            "default-path-product",
            "catalog-admin",
            "CLOUD_FORMATION_TEMPLATE",
            "tok-default-path",
        )
        .await;
        for index in 0..paths {
            let portfolio_id = create_portfolio(
                &router,
                &format!("portfolio-{index}"),
                "acme",
                &[],
                &format!("tok-default-path-{paths}-{index}"),
            )
            .await;
            seed_launch_path(&router, &product_id, &portfolio_id).await;
        }

        // The ADMIN read sees the product whether or not a path reaches it.
        let (status, admin) = call(
            &router,
            "DescribeProductAsAdmin",
            &json!({"Id": product_id}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the admin view, got {status} with {admin}"
        );
        assert_eq!(
            admin
                .pointer("/ProductViewDetail/ProductViewSummary/HasDefaultPath")
                .and_then(Value::as_bool),
            Some(false),
            "case {case:?}: the admin view reports no default path, got {admin}"
        );

        // The END-USER reads reach a product only through a launch path, so a product no
        // path reaches is refused rather than reported.
        let (status, described) = call(&router, "DescribeProduct", &json!({"Id": product_id})).await;
        if paths == 0 {
            assert_eq!(
                status, 400,
                "case {case:?}: a product no path reaches is outside the end-user view, got \
                 {status} with {described}"
            );
            assert_eq!(
                error_code(&described),
                NOT_FOUND,
                "case {case:?}: unexpected error in {described}"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected the end-user view, got {status} with {described}"
        );
        assert_eq!(
            described
                .pointer("/ProductViewSummary/HasDefaultPath")
                .and_then(Value::as_bool),
            Some(false),
            "case {case:?}: the end-user view reports no default path, got {described}"
        );
        // The paths themselves are reported, and there are as many as the row seeded: the
        // flag is false while the paths exist, which is what a client disambiguates.
        assert_eq!(
            described["LaunchPaths"].as_array().map(Vec::len),
            Some(paths),
            "case {case:?}: expected {paths} launch path(s) in {described}"
        );

        let view_id = described["ProductViewSummary"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no view id in {described}"))
            .to_string();
        let (status, view) = call(&router, "DescribeProductView", &json!({"Id": view_id})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the product view, got {status} with {view}"
        );
        assert_eq!(
            view.pointer("/ProductViewSummary/HasDefaultPath")
                .and_then(Value::as_bool),
            Some(false),
            "case {case:?}: the product view reports no default path, got {view}"
        );

        let found = search(&router, &case, &json!({})).await;
        let summary = summary_of(&case, &found, &product_id);
        assert_eq!(
            summary["HasDefaultPath"].as_bool(),
            Some(false),
            "case {case:?}: the search reports no default path, got {summary}"
        );

        let (status, listed) =
            call(&router, "ListLaunchPaths", &json!({"ProductId": product_id})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the launch paths, got {status} with {listed}"
        );
        assert_eq!(
            listed["LaunchPathSummaries"].as_array().map(Vec::len),
            Some(paths),
            "case {case:?}: expected {paths} path summary/summaries in {listed}"
        );
    }
}
