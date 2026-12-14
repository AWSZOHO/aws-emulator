// SPDX-License-Identifier: CC0-1.0

//! `DisassociateTagOptionFromResource` over the wire, driven as awsJson1_1 requests through
//! the same `MultiServiceRouter` the production emulator mounts.
//!
//! The rule under test: a TagOption association is the (resource, TagOption) pair, so
//! disassociating removes exactly that pair — every reader of the resource and every reader
//! of the TagOption then reports the other side without it, and the TagOption's own record
//! is untouched — while a pair the store does not hold is the modelled
//! `ResourceNotFoundException` and a resource identifier naming neither a portfolio nor a
//! product is the same refusal (`smithy_query query="operation"
//! operation="DisassociateTagOptionFromResource"`: ResourceNotFoundException and
//! TagOptionNotMigratedException, both client errors at HTTP 400). A TagOption no resource
//! carries any longer is no longer in use, so `DeleteTagOption` is then served where it was
//! refused before.
//!
//! Each row varies what the rule generalises over: the KIND of resource the pair hangs off
//! (`ResourceId` is "the specified portfolio or product", so each kind is a row), how many
//! resources one TagOption reaches, how many TagOptions one resource carries, and WHY a pair
//! is absent (never associated, already disassociated, or associated with another resource).
//! Every assertion is about STORED state: what a reader reports is compared against the
//! associations the case made.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, create_portfolio, create_product, emulator, error_code, message};

/// The kind of resource a row hangs its associations off.
#[derive(Debug, Clone, Copy)]
enum ResourceKind {
    Portfolio,
    Product,
}

impl ResourceKind {
    /// The admin reader that reports this kind of resource's `TagOptions`
    /// (`smithy_query query="operation" operation="DescribePortfolio,DescribeProductAsAdmin"`:
    /// both carry a `TagOptions` member targeting `TagOptionDetails`).
    fn reader(self) -> &'static str {
        match self {
            ResourceKind::Portfolio => "DescribePortfolio",
            ResourceKind::Product => "DescribeProductAsAdmin",
        }
    }
}

/// Seed one resource of `kind` and answer the id the emulator minted for it.
async fn seed_resource(router: &MultiServiceRouter, kind: ResourceKind, token: &str) -> String {
    match kind {
        ResourceKind::Portfolio => {
            create_portfolio(router, &format!("portfolio-{token}"), "acme", &[], token).await
        }
        ResourceKind::Product => create_product(router, &format!("product-{token}"), token).await,
    }
}

/// Create one TagOption and answer the id the service minted.
async fn seed_tag_option(router: &MultiServiceRouter, key: &str, value: &str) -> String {
    let (status, created) =
        call(router, "CreateTagOption", &json!({"Key": key, "Value": value})).await;
    assert_eq!(
        status, 200,
        "seed CreateTagOption({key:?}, {value:?}): expected 200, got {status} with {created}"
    );
    created["TagOptionDetail"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("seed CreateTagOption({key:?}): no Id in {created}"))
        .to_string()
}

/// Associate one (resource, TagOption) pair, which must succeed.
async fn associate(router: &MultiServiceRouter, case: &str, resource_id: &str, option_id: &str) {
    let (status, body) = call(
        router,
        "AssociateTagOptionWithResource",
        &json!({"ResourceId": resource_id, "TagOptionId": option_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: associating {option_id} with {resource_id} must succeed, got {status} \
         with {body}"
    );
}

/// Disassociate one pair, which must succeed and answer the modelled empty output.
async fn disassociate(router: &MultiServiceRouter, case: &str, resource_id: &str, option_id: &str) {
    let (status, body) = call(
        router,
        "DisassociateTagOptionFromResource",
        &json!({"ResourceId": resource_id, "TagOptionId": option_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a pair the store holds must be removed, got {status} with {body}"
    );
    assert_eq!(
        body,
        json!({}),
        "case {case:?}: the modelled output carries no member, got {body}"
    );
}

/// The TagOption ids the resource's own admin reader reports for it.
async fn resource_options(
    router: &MultiServiceRouter,
    case: &str,
    kind: ResourceKind,
    resource_id: &str,
) -> BTreeSet<String> {
    let (status, body) = call(router, kind.reader(), &json!({"Id": resource_id})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {}({resource_id}), got {status} with {body}",
        kind.reader()
    );
    body["TagOptions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|detail: &Value| {
            detail["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a TagOptionDetail has no Id: {detail}"))
                .to_string()
        })
        .collect()
}

/// The resource ids `ListResourcesForTagOption` reports for `option_id` — the other side of
/// the same stored pairs.
async fn option_resources(
    router: &MultiServiceRouter,
    case: &str,
    option_id: &str,
) -> BTreeSet<String> {
    let (status, body) = call(
        router,
        "ListResourcesForTagOption",
        &json!({"TagOptionId": option_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ListResourcesForTagOption({option_id}), got {status} \
         with {body}"
    );
    body["ResourceDetails"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|detail: &Value| {
            detail["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a ResourceDetail has no Id: {detail}"))
                .to_string()
        })
        .collect()
}

/// Drive the disassociation for a pair the store does not hold and assert the modelled
/// refusal.
async fn assert_pair_not_found(
    router: &MultiServiceRouter,
    case: &str,
    resource_id: &str,
    option_id: &str,
) {
    let (status, refused) = call(
        router,
        "DisassociateTagOptionFromResource",
        &json!({"ResourceId": resource_id, "TagOptionId": option_id}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: a pair the store does not hold must be refused, got {status} with \
         {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException, got {refused}"
    );
    assert_eq!(
        message(&refused),
        format!("TagOption with ID {option_id} is not associated with resource {resource_id}"),
        "case {case:?}: the refusal must name the pair it could not find, got {refused}"
    );
}

#[tokio::test]
async fn disassociating_removes_exactly_that_pair() {
    let router = emulator();
    // For each kind, two resources and two TagOptions of its own: one TagOption reaching two
    // resources and one resource carrying two TagOptions are both rows of this table, so
    // what is removed can be told apart from what stands — and each kind's pairs are its
    // own, so one row's associations cannot be read for another's.
    for (case, kind, token) in [
        ("portfolio", ResourceKind::Portfolio, "tagdisp"),
        ("product", ResourceKind::Product, "tagdisr"),
    ] {
        let kept_option = seed_tag_option(&router, "costcenter", &format!("research-{token}")).await;
        let dropped_option =
            seed_tag_option(&router, "costcenter", &format!("platform-{token}")).await;
        let resource_id = seed_resource(&router, kind, token).await;
        let elsewhere = seed_resource(&router, kind, &format!("{token}2")).await;

        associate(&router, case, &resource_id, &kept_option).await;
        associate(&router, case, &resource_id, &dropped_option).await;
        associate(&router, case, &elsewhere, &dropped_option).await;

        disassociate(&router, case, &resource_id, &dropped_option).await;

        // The resource reports only what it still carries, and the TagOption reports only
        // the resources that still carry it: one stored set, read from both sides.
        assert_eq!(
            resource_options(&router, case, kind, &resource_id).await,
            BTreeSet::from([kept_option.clone()]),
            "case {case:?}: only the removed pair is gone from the resource"
        );
        assert_eq!(
            option_resources(&router, case, &dropped_option).await,
            BTreeSet::from([elsewhere.clone()]),
            "case {case:?}: another resource's pair must survive the removal"
        );

        // The TagOption itself is untouched: it is the ASSOCIATION that was removed.
        let (status, described) = call(
            &router,
            "DescribeTagOption",
            &json!({"Id": dropped_option}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the disassociated TagOption must still exist, got {status} with \
             {described}"
        );
        assert_eq!(
            described["TagOptionDetail"]["Id"].as_str(),
            Some(dropped_option.as_str()),
            "case {case:?}: expected the TagOption's own record, got {described}"
        );

        // Rows for a pair the store does not hold: the one just removed, one never
        // associated with this resource, and a resource identifier nothing answers to.
        assert_pair_not_found(&router, case, &resource_id, &dropped_option).await;
        let unassociated = seed_tag_option(&router, "costcenter", &format!("free-{token}")).await;
        assert_pair_not_found(&router, case, &resource_id, &unassociated).await;

        let (status, refused) = call(
            &router,
            "DisassociateTagOptionFromResource",
            &json!({"ResourceId": "no-such-resource", "TagOptionId": kept_option}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a resource nothing answers to must be refused, got {status} with \
             {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {refused}"
        );

        // None of the refusals changed anything.
        assert_eq!(
            resource_options(&router, case, kind, &resource_id).await,
            BTreeSet::from([kept_option.clone()]),
            "case {case:?}: a refused disassociation must change nothing"
        );

        // ...and the pair can be made again: removing one frees it rather than blocking it.
        associate(&router, case, &resource_id, &dropped_option).await;
        assert_eq!(
            resource_options(&router, case, kind, &resource_id).await,
            BTreeSet::from([kept_option.clone(), dropped_option.clone()]),
            "case {case:?}: the freed pair must be storable again"
        );
    }
}

#[tokio::test]
async fn a_tag_option_released_by_every_resource_can_be_deleted() {
    let router = emulator();
    let option_id = seed_tag_option(&router, "costcenter", "delete-me").await;
    let portfolio_id = seed_resource(&router, ResourceKind::Portfolio, "tagdelp").await;
    let product_id = seed_resource(&router, ResourceKind::Product, "tagdelr").await;

    associate(&router, "in use", &portfolio_id, &option_id).await;
    associate(&router, "in use", &product_id, &option_id).await;

    // A TagOption a resource still carries is in use, which is what the delete refuses on,
    // and the refusal names every resource still holding it.
    for (case, released) in [
        ("held by both", Vec::new()),
        ("held by the product", vec![portfolio_id.clone()]),
    ] {
        for resource_id in &released {
            disassociate(&router, case, resource_id, &option_id).await;
        }
        let (status, refused) = call(&router, "DeleteTagOption", &json!({"Id": option_id})).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a TagOption in use must not be deleted, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceInUseException",
            "case {case:?}: expected ResourceInUseException, got {refused}"
        );
        for holder in option_resources(&router, case, &option_id).await {
            assert!(
                message(&refused).contains(&holder),
                "case {case:?}: the refusal must name {holder}, which still holds it, got \
                 {refused}"
            );
        }
    }

    // Released by the last resource, the same delete is served with an empty body and the
    // TagOption resolves to nothing afterwards.
    disassociate(&router, "released", &product_id, &option_id).await;
    assert!(
        option_resources(&router, "released", &option_id)
            .await
            .is_empty(),
        "case \"released\": no resource may hold the TagOption any longer"
    );
    let (status, deleted) = call(&router, "DeleteTagOption", &json!({"Id": option_id})).await;
    assert_eq!(
        status, 200,
        "case \"released\": a released TagOption must be deleted, got {status} with {deleted}"
    );
    assert_eq!(
        deleted,
        json!({}),
        "case \"released\": the modelled output carries no member, got {deleted}"
    );
    let (status, gone) = call(&router, "DescribeTagOption", &json!({"Id": option_id})).await;
    assert_eq!(
        status, 400,
        "case \"released\": the deleted TagOption must resolve to nothing, got {status} with \
         {gone}"
    );
    assert_eq!(
        error_code(&gone),
        "ResourceNotFoundException",
        "case \"released\": expected ResourceNotFoundException, got {gone}"
    );
}
