// SPDX-License-Identifier: CC0-1.0

//! The `accountScope` a Savings Plans recommendation reports, driven end-to-end
//! over the wire (`awsJson1_0`) through the same multi-service router the
//! emulator boots.
//!
//! The rule under test: the member reports which accounts the recommendation's
//! figures were calculated over, as one of the two values its own documentation
//! names (`smithy_query(query="doc",
//! shape="ComputeSavingsPlansConfiguration", member="accountScope")`) —
//! calculated "including the management account and member accounts" for the
//! account that pays the bill the usage is on, and "for individual member
//! accounts only" for a member account of an organization another account
//! manages. So the value follows the organization role of the account that OWNS
//! the recommendation, and never a spelling outside the two.
//!
//! The tables span what the rule generalises over: whether the store records an
//! organization at all, whether the owning account manages it, whether the
//! owning account is the caller or another member read through the
//! organization's view, and both halves of every commitment detail an answer
//! carries.

use serde_json::{json, Value};
use service_com_amazonaws_costoptimizationhub_costoptimizationhubservice::state::{
    ACCOUNT_SCOPE_LINKED, ACCOUNT_SCOPE_PAYER,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::cost_optimization_hub::{
    catalog_rows_for, enrolled, management_account_router_with_store, member_account_router, ok,
    record_enrollment, router_with_store, Store,
};

/// A member account of the organization the store records: twelve digits, which
/// is what the `AccountId` shape's `^[0-9]{12}$` pattern admits, and not the
/// account the emulator presents.
const MEMBER: &str = "555566667777";

/// How many of the catalog's rows a member account is given copies of, so the
/// copies reach the commitment-purchase row rather than stopping before it.
fn catalog_depth(store: &Store) -> usize {
    store.lock().recommendation_order.len()
}

/// The two halves of a recommendation's detail view: the configuration the
/// resource has today and the one the recommendation proposes. Both describe the
/// same opportunity for the same account, so both report its scope.
const HALVES: [&str; 2] = ["currentResourceDetails", "recommendedResourceDetails"];

/// The ids of the commitment-purchase recommendations one list read serves,
/// which are the rows whose details carry a Savings Plans configuration.
async fn commitment_ids(router: &MultiServiceRouter, filter: Option<Value>) -> Vec<String> {
    let mut request = json!({"includeAllRecommendations": true});
    if let Some(filter) = filter {
        request["filter"] = filter;
    }
    let payload = ok(router, "ListRecommendations", &request).await;
    payload["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|item| item["currentResourceType"].as_str() == Some("ComputeSavingsPlans"))
        .map(|item| {
            item["recommendationId"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The `accountScope` each half of one recommendation's detail view reports, as
/// `(half, value)` — a half whose configuration carries no such member is left
/// out, so a non-commitment row contributes nothing.
async fn reported_scopes(
    router: &MultiServiceRouter,
    recommendation_id: &str,
) -> Vec<(&'static str, Option<String>)> {
    let detail = ok(
        router,
        "GetRecommendation",
        &json!({"recommendationId": recommendation_id}),
    )
    .await;
    let mut reported = Vec::new();
    for half in HALVES {
        let configuration = &detail[half]["computeSavingsPlans"]["configuration"];
        if configuration.is_object() {
            reported.push((
                half,
                configuration["accountScope"].as_str().map(str::to_string),
            ));
        }
    }
    assert_eq!(
        reported.len(),
        HALVES.len(),
        "case {recommendation_id}: expected a Savings Plans configuration in both halves, \
         got {detail}"
    );
    reported
}

/// Assert every commitment row of `ids` reports `expected` in both halves.
async fn assert_scope(
    router: &MultiServiceRouter,
    case: &str,
    ids: &[String],
    expected: &str,
) {
    assert!(
        !ids.is_empty(),
        "case {case:?}: expected at least one commitment-purchase row to read"
    );
    for id in ids {
        for (half, reported) in reported_scopes(router, id).await {
            assert_eq!(
                reported.as_deref(),
                Some(expected),
                "case {case:?} row {id} {half}: expected {expected}, got {reported:?}"
            );
        }
    }
}

/// An account that pays for the spend its own recommendations are about — one
/// with no organization recorded above it, and the management account of the
/// organization the store does record — is that spend's payer, so its
/// commitment recommendations are calculated over the payer's scope.
#[tokio::test]
async fn an_account_that_pays_its_own_bill_is_served_the_payer_scope() {
    // (case, the router whose caller reads its own rows)
    let standalone = enrolled(router_with_store().0).await;
    let management = enrolled(management_account_router_with_store().0).await;
    let cases = [
        ("no organization recorded", standalone),
        ("the caller manages the organization", management),
    ];

    for (case, router) in cases {
        let ids = commitment_ids(&router, None).await;
        assert_scope(&router, case, &ids, ACCOUNT_SCOPE_PAYER).await;
    }
}

/// A member account of an organization another account manages has only its own
/// usage analysed, so its commitment recommendations are calculated over the
/// linked scope — whether that account is the caller reading its own rows, or
/// another member read through the organization's view.
#[tokio::test]
async fn a_member_account_of_someone_elses_organization_is_served_the_linked_scope() {
    // The caller itself is a member of an organization it does not manage.
    let caller_is_a_member = enrolled(member_account_router()).await;
    let ids = commitment_ids(&caller_is_a_member, None).await;
    assert_scope(
        &caller_is_a_member,
        "the caller is a member of an organization it does not manage",
        &ids,
        ACCOUNT_SCOPE_LINKED,
    )
    .await;

    // A member of the organization the caller manages, read through the
    // organization's view: this emulator has no Organizations control plane, so
    // the member's enrollment and its catalog rows are recorded in the store.
    let (router, store) = management_account_router_with_store();
    let router = enrolled(router).await;
    record_enrollment(&store, MEMBER, "Active", true);
    let depth = catalog_depth(&store);
    catalog_rows_for(&store, MEMBER, depth);
    let member_ids = commitment_ids(&router, Some(json!({"accountIds": [MEMBER]}))).await;
    assert_scope(
        &router,
        "a member of the organization the caller manages",
        &member_ids,
        ACCOUNT_SCOPE_LINKED,
    )
    .await;

    // The management account's own rows are unaffected: the scope is the
    // owning account's role, not the reader's.
    let own_ids = commitment_ids(&router, None).await;
    assert_scope(
        &router,
        "the management account's own rows beside the member's",
        &own_ids,
        ACCOUNT_SCOPE_PAYER,
    )
    .await;
}

/// Whatever the organization role of the owning account, the member reports one
/// of the two documented values and nothing else — no third spelling of either.
#[tokio::test]
async fn the_reported_scope_is_always_one_of_the_documented_values() {
    let documented = [ACCOUNT_SCOPE_PAYER, ACCOUNT_SCOPE_LINKED];

    // (case, the router, the accounts whose rows are read through it)
    let (management_router, store) = management_account_router_with_store();
    let management_router = enrolled(management_router).await;
    record_enrollment(&store, MEMBER, "Active", true);
    let depth = catalog_depth(&store);
    catalog_rows_for(&store, MEMBER, depth);

    let standalone = enrolled(router_with_store().0).await;
    let member_caller = enrolled(member_account_router()).await;
    let cases: Vec<(&str, &MultiServiceRouter, Option<Value>)> = vec![
        ("no organization recorded", &standalone, None),
        ("the caller is a plain member account", &member_caller, None),
        ("the management account's own rows", &management_router, None),
        (
            "a member of the caller's organization",
            &management_router,
            Some(json!({"accountIds": [MEMBER]})),
        ),
    ];

    for (case, router, filter) in cases {
        let ids = commitment_ids(router, filter).await;
        assert!(
            !ids.is_empty(),
            "case {case:?}: expected at least one commitment-purchase row to read"
        );
        for id in &ids {
            for (half, reported) in reported_scopes(router, id).await {
                let reported = reported.unwrap_or_default();
                assert!(
                    documented.contains(&reported.as_str()),
                    "case {case:?} row {id} {half}: expected one of {documented:?}, \
                     got {reported:?}"
                );
            }
        }
    }
}
