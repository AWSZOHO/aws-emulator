// SPDX-License-Identifier: CC0-1.0

//! What a catalog search's FACET values are computed from — pinned on the one dimension the
//! other search suites hold fixed: the TEMPLATE TYPE of the product's provisioning
//! artifacts, varied independently of the product's own type.
//!
//! The rules under test:
//!
//! 1. The `Owner` facet of `SearchProducts` is the account that owns the catalog the matched
//!    products live in — the twelve-digit account those products are ADDRESSED under, read
//!    back out of the service's own `ProductARN` — never a product attribute, however much
//!    an attribute looks like an account.
//! 2. The `ProductType` facet is the catalog a product came FROM, a two-token vocabulary
//!    (`Marketplace` for a product published in AWS Marketplace, `ServiceCatalog` for one
//!    authored here) derived from the product's own `ProductType`. It is INDEPENDENT of the
//!    `ProvisioningArtifactType` of the product's versions: a product's template type is a
//!    property of its artifacts, not a facet a catalog groups products by, so a product
//!    whose artifact is a Terraform template and one whose artifact is a CloudFormation
//!    template are grouped by where each product came from.
//! 3. `ProductViewSummary$HasDefaultPath` reports whether a DEFAULT launch path is
//!    designated for the product; nothing in this API designates one, so a product reachable
//!    through an explicit portfolio launch path — the path `ListLaunchPaths` reports — is
//!    still reported false, which is what tells a client to disambiguate its path.
//!
//! The table's rows differ along the pair (product type, artifact template type), including
//! the MISMATCHED pairs no other suite seeds and the versions that carry no type at all, so
//! a facet value copied from either the artifact's template type or the product's own type
//! member is visible in the facet the search answers.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    aggregation_facet, call, create_portfolio, emulator, launch_path_count, product_owning_account,
    searched_summary, seed_launch_path, ACCOUNT_ID, SOURCE_MARKETPLACE, SOURCE_SERVICE_CATALOG,
};

/// One row of the table: a product of `product_type` whose first version carries
/// `artifact_type`, and the product-source facet token the search must group it under.
struct Row {
    /// A value of the modelled `ProductType`
    /// (`smithy_query query="shape" shape="ProductType"`: CLOUD_FORMATION_TEMPLATE |
    /// MARKETPLACE | TERRAFORM_OPEN_SOURCE | TERRAFORM_CLOUD | EXTERNAL).
    product_type: &'static str,
    /// The version's `Type`, a value of the modelled `ProvisioningArtifactType`
    /// (`smithy_query query="shape" shape="ProvisioningArtifactType"`:
    /// CLOUD_FORMATION_TEMPLATE | MARKETPLACE_AMI | MARKETPLACE_CAR | TERRAFORM_OPEN_SOURCE |
    /// TERRAFORM_CLOUD | EXTERNAL), or `None` for a create that names none.
    artifact_type: Option<&'static str>,
    /// The `ProductType` facet value the search must report for this product.
    source: &'static str,
}

/// The table: every modelled product type, paired with an artifact template type that is
/// NOT the facet's answer — mismatched on purpose — plus the two rows whose create names no
/// template type at all.
const ROWS: [Row; 7] = [
    Row {
        product_type: "CLOUD_FORMATION_TEMPLATE",
        artifact_type: Some("TERRAFORM_OPEN_SOURCE"),
        source: SOURCE_SERVICE_CATALOG,
    },
    Row {
        product_type: "CLOUD_FORMATION_TEMPLATE",
        artifact_type: None,
        source: SOURCE_SERVICE_CATALOG,
    },
    Row {
        product_type: "MARKETPLACE",
        artifact_type: Some("CLOUD_FORMATION_TEMPLATE"),
        source: SOURCE_MARKETPLACE,
    },
    Row {
        product_type: "MARKETPLACE",
        artifact_type: None,
        source: SOURCE_MARKETPLACE,
    },
    Row {
        product_type: "TERRAFORM_OPEN_SOURCE",
        artifact_type: Some("MARKETPLACE_AMI"),
        source: SOURCE_SERVICE_CATALOG,
    },
    Row {
        product_type: "TERRAFORM_CLOUD",
        artifact_type: Some("EXTERNAL"),
        source: SOURCE_SERVICE_CATALOG,
    },
    Row {
        product_type: "EXTERNAL",
        artifact_type: Some("MARKETPLACE_CAR"),
        source: SOURCE_SERVICE_CATALOG,
    },
];

/// Create one product of `row.product_type` whose first version carries `row.artifact_type`,
/// owned by `owner`, and answer the id the service minted.
///
/// The shared seeders pair the version's template type with the product's type; this create
/// is the one that sets them INDEPENDENTLY, which is exactly the dimension this suite
/// varies.
async fn create_product_with_artifact_type(
    router: &MultiServiceRouter,
    name: &str,
    owner: &str,
    row: &Row,
    token: &str,
) -> String {
    let mut artifact = json!({
        "Name": "v1",
        // The accepted `Info` keys are the model's own:
        // `ProvisioningArtifactProperties$Info` documents
        // "Keys accepted: [ LoadTemplateFromURL, ImportFromPhysicalId ]".
        "Info": {"LoadTemplateFromURL": "https://example.invalid/template.json"},
    });
    if let Some(artifact_type) = row.artifact_type {
        artifact["Type"] = json!(artifact_type);
    }
    let (status, created) = call(
        router,
        "CreateProduct",
        &json!({
            "Name": name,
            "Owner": owner,
            "ProductType": row.product_type,
            "ProvisioningArtifactParameters": artifact,
            "IdempotencyToken": token,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateProduct {name:?}: expected 200, got {status} with {created}"
    );
    created["ProductViewDetail"]["ProductViewSummary"]["ProductId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateProduct {name:?}: no ProductId in {created}"))
        .to_string()
}

/// The template types the product's versions really carry, read back through the service's
/// own version list — the values a facet copied from the artifact would report.
async fn artifact_types(
    router: &MultiServiceRouter,
    case: &str,
    product_id: &str,
) -> Vec<Option<String>> {
    let (status, listed) = call(
        router,
        "ListProvisioningArtifacts",
        &json!({"ProductId": product_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the version list of {product_id}, got {status} with {listed}"
    );
    let details = listed["ProvisioningArtifactDetails"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no ProvisioningArtifactDetails in {listed}"));
    assert_eq!(
        details.len(),
        1,
        "case {case:?}: the create minted one version, got {listed}"
    );
    details
        .iter()
        .map(|detail| detail["Type"].as_str().map(str::to_string))
        .collect()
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

/// RULES 1-3 over the table: for every (product type, artifact template type) pair, the
/// `Owner` facet is the owning account, the `ProductType` facet is the catalog the product
/// came from — never the artifact's template type and never the product's own type member —
/// and the matched summary reports no default path while its launch path is reported.
#[tokio::test]
async fn the_search_facets_are_catalog_facets_not_artifact_template_types() {
    let router = emulator();
    let portfolio_id = create_portfolio(
        &router,
        "facet vocabulary catalog",
        "acme-provider",
        &[],
        "tok-facet-vocab",
    )
    .await;

    let mut account: Option<String> = None;
    let mut seeded: Vec<&Row> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        let case = format!(
            "a {} product whose version is {:?}",
            row.product_type, row.artifact_type
        );
        let name = format!("facet-vocab-product-{index}");
        // Each product carries its OWN owner attribute, so a facet echoing the attribute
        // would report one value per product instead of one per account.
        let owner = format!("owner-team-{index}");
        let product_id = create_product_with_artifact_type(
            &router,
            &name,
            &owner,
            row,
            &format!("tok-facet-vocab-{index}"),
        )
        .await;
        // An end user reaches a product only through a launch path: this is the explicit
        // portfolio path the product is reachable through, and the one RULE 3 is about.
        seed_launch_path(&router, &product_id, &portfolio_id).await;

        // The row really did seed the template type it names; the facet assertion below is
        // made against the types the SERVICE reports for this product's versions, not
        // against a value this suite assumed for them.
        let types = artifact_types(&router, &case, &product_id).await;
        if let Some(named) = row.artifact_type {
            assert_eq!(
                types,
                vec![Some(named.to_string())],
                "case {case:?}: expected the version to carry the template type the create named"
            );
        }

        let found = search(
            &router,
            &case,
            &json!({"Filters": {"FullTextSearch": [name.clone()]}}),
        )
        .await;

        // RULE 1: one `Owner` facet value, the account the service addresses this product
        // under — read out of the service's own answer rather than written into this suite.
        let addressed_under = product_owning_account(&router, &case, &product_id).await;
        // Both the facet and that ARN come from the account this emulator stands for, so the
        // account itself is pinned once against the canonical one rather than only against
        // the other read.
        assert_eq!(
            addressed_under, ACCOUNT_ID,
            "case {case:?}: expected this catalog's products to be addressed under the \
             emulated account"
        );
        match &account {
            None => account = Some(addressed_under.clone()),
            Some(first) => assert_eq!(
                &addressed_under, first,
                "case {case:?}: every product of one catalog is addressed under one account, \
                 got {addressed_under}"
            ),
        }
        assert_eq!(
            aggregation_facet(&case, &found, "Owner"),
            BTreeMap::from([(addressed_under.clone(), 1)]),
            "case {case:?}: the Owner facet is the owning account id, got {found}"
        );

        // RULE 2: the `ProductType` facet is the catalog the product came from, whatever
        // template type its versions carry.
        let facet = aggregation_facet(&case, &found, "ProductType");
        assert_eq!(
            facet,
            BTreeMap::from([(row.source.to_string(), 1)]),
            "case {case:?}: the ProductType facet is the catalog the product came from, got \
             {found}"
        );
        for value in facet.keys() {
            assert!(
                !types.contains(&Some(value.clone())),
                "case {case:?}: the facet must not report a version's template type, got \
                 {value:?} with versions {types:?}"
            );
            assert_ne!(
                value.as_str(),
                row.product_type,
                "case {case:?}: the facet must not report the modelled product type, got {found}"
            );
        }

        // The product's own view members are untouched by the facets.
        let summary = searched_summary(&case, &found, &product_id);
        assert_eq!(
            summary["Type"].as_str(),
            Some(row.product_type),
            "case {case:?}: the summary reports the modelled product type, got {summary}"
        );
        assert_eq!(
            summary["Owner"].as_str(),
            Some(owner.as_str()),
            "case {case:?}: the summary keeps the owner attribute the create supplied, got \
             {summary}"
        );

        // RULE 3: the product is reachable through exactly the one launch path seeded above,
        // and still has no DEFAULT path.
        assert_eq!(
            launch_path_count(&router, &case, &product_id).await,
            1,
            "case {case:?}: expected the one seeded launch path for {product_id}"
        );
        assert_eq!(
            summary["HasDefaultPath"].as_bool(),
            Some(false),
            "case {case:?}: a product reachable only through an explicit path has no default \
             path, got {summary}"
        );

        seeded.push(row);
    }
    let account = account.expect("the table seeds at least one product");

    // The whole catalog at once: one `Owner` facet value counting every product of the
    // account, and one `ProductType` facet value per SOURCE catalog — so a facet keyed on the
    // artifact template type (six distinct template states across these rows) or on the
    // product's own type (five distinct values) cannot produce it.
    let case = "the whole facet-vocabulary catalog";
    let found = search(&router, case, &json!({})).await;
    assert_eq!(
        aggregation_facet(case, &found, "Owner"),
        BTreeMap::from([(account, seeded.len() as i64)]),
        "case {case:?}: every product of the account counts under its account id, got {found}"
    );
    let mut expected: BTreeMap<String, i64> = BTreeMap::new();
    for row in &seeded {
        *expected.entry(row.source.to_string()).or_default() += 1;
    }
    assert_eq!(
        aggregation_facet(case, &found, "ProductType"),
        expected,
        "case {case:?}: each product counts under the catalog it came from, got {found}"
    );
}
