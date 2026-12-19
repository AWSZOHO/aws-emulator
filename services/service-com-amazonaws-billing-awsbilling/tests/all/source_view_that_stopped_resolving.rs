// SPDX-License-Identifier: CC0-1.0

//! A source view a billing view draws from that the plane no longer resolves,
//! end to end over the awsJson1_0 wire.
//!
//! RULE under test: a billing view whose source list names a billing view this
//! account does not have AT THE INSTANT OF THE READ cannot aggregate it, so every
//! read of that view reports it `UNHEALTHY` with the modelled
//! `SOURCE_VIEW_NOT_FOUND` reason — and reports it `HEALTHY` again as soon as the
//! ARN resolves once more — while the list itself, which is the view's definition
//! and only a request of the caller's own rewrites, is reported exactly as it was
//! persisted. Which ARNs resolve is the existence answer of the whole plane: the
//! views this service stores AND the `BILLING_GROUP` views projected off Billing
//! Conductor's groups, so a source of either kind is weighed the same way and a
//! source whose group that service dropped is a source that resolves to nothing.
//!
//! Sources (the model, not a recording): `smithy_query(query="shape",
//! shape="BillingViewStatus,BillingViewStatusReason")` = HEALTHY, UNHEALTHY,
//! CREATING, UPDATING and AGGREGATE_SOURCE, CYCLIC_DEPENDENCY,
//! SOURCE_VIEW_ACCESS_DENIED, SOURCE_VIEW_DEPTH_EXCEEDED, SOURCE_VIEW_NOT_FOUND,
//! SOURCE_VIEW_UNHEALTHY, SOURCE_VIEW_UPDATING,
//! VIEW_OWNER_NOT_MANAGEMENT_ACCOUNT — the enum declares a reason for a source
//! view that is NOT FOUND, so the state is one a view reports rather than one the
//! service hides; `smithy_query(query="shape",
//! shape="BillingViewSourceViewsList")` is `@length` 1..10, so no read can answer
//! the empty list a dropped entry would leave behind.
//!
//! The rows differ along what the rule generalises over: how many sources the
//! view draws from, how many of them stop resolving, where in the list they sit,
//! whether the ones beside them are the account's default view or another
//! group's, and how far down a chain of views the event is read.
//!
//! The harness (`call`, `emulator_with_engine`, `error_code`, `PRIMARY_ARN`) is
//! the one `billing_views.rs` owns, the billing-group world (`groups`,
//! `record_group`, `forget_group`, `group_view_arn`, `Group`) is
//! `billing_group_billing_views.rs`'s, and the health readers are
//! `billing_view_health_propagation.rs`'s.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::billing_group_billing_views::{
    forget_group, group_view_arn, groups, record_group, Group,
};
use crate::billing_view_health_propagation::{health_of, listed_health_of};
use crate::billing_views::{call, emulator_with_engine, error_code, PRIMARY_ARN};
use crate::rejection_fidelity::message;

/// The `BillingViewStatus` of a view that depends on nothing unsound.
const HEALTHY: &str = "HEALTHY";

/// The `BillingViewStatus` of a view that cannot serve its data.
const UNHEALTHY: &str = "UNHEALTHY";

/// The `BillingViewStatusReason` for a source view that is no view of this
/// account any more.
const SOURCE_VIEW_NOT_FOUND: &str = "SOURCE_VIEW_NOT_FOUND";

/// The `BillingViewStatusReason` for a source view that is itself unhealthy —
/// what a view one step further down the chain carries.
const SOURCE_VIEW_UNHEALTHY: &str = "SOURCE_VIEW_UNHEALTHY";

/// A world whose Billing Conductor store holds every group of `held`, and whose
/// caller may mint a `CUSTOM` billing view at all.
fn world(held: &[Group]) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = emulator_with_engine();
    for group in held {
        record_group(&engine, group);
    }
    (router, engine)
}

/// Mint one `CUSTOM` view over `sources` through the wire and answer its ARN.
async fn create(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    sources: &[String],
) -> String {
    let (status, created) = call(
        router,
        "CreateBillingView",
        &json!({ "name": name, "sourceViews": sources, "clientToken": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the harness create over {sources:?} must answer 200, got {status} \
         {created:?}"
    );
    created["arn"].as_str().unwrap_or_default().to_string()
}

/// The `sourceViews` `ListSourceViewsForBillingView` reports for `arn`, beside
/// the `sourceViewCount` `GetBillingView` derives for the same view: the two
/// reads of one view's definition, which must agree.
async fn definition_of(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
) -> (Vec<String>, Option<u64>) {
    let (status, listed) = call(
        router,
        "ListSourceViewsForBillingView",
        &json!({ "arn": arn, "maxResults": 100 }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the sources of {arn} to be listed, got {status} {listed:?}"
    );
    let sources = listed["sourceViews"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: sourceViews is a list, got {listed:?}"))
        .iter()
        .map(|entry| entry.as_str().unwrap_or_default().to_string())
        .collect();
    let (status, got) = call(router, "GetBillingView", &json!({ "arn": arn })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetBillingView({arn}) to answer 200, got {status} {got:?}"
    );
    (sources, got["billingView"]["sourceViewCount"].as_u64())
}

/// Whether the plane resolves `arn` at all, as `GetBillingView` answers it.
async fn resolves(router: &MultiServiceRouter, case: &str, arn: &str) -> bool {
    let (status, got): (u16, Value) =
        call(router, "GetBillingView", &json!({ "arn": arn })).await;
    match status {
        200 => true,
        404 => {
            assert_eq!(
                error_code(&got),
                "ResourceNotFoundException",
                "case {case:?}: an ARN this plane does not resolve is 404 \
                 ResourceNotFoundException, got {got:?}"
            );
            false
        }
        other => panic!("case {case:?}: GetBillingView({arn}) answered {other} {got:?}"),
    }
}

#[tokio::test]
async fn a_view_is_unhealthy_exactly_while_a_source_it_draws_from_resolves_to_nothing() {
    let held = groups();
    let group_views: Vec<String> = held.iter().map(|group| group_view_arn(group.id)).collect();

    // (case, the sources the view is minted over, the groups that go away)
    let rows: Vec<(&str, Vec<String>, Vec<usize>)> = vec![
        (
            "its only source is the view of a billing group",
            vec![group_views[0].clone()],
            vec![0],
        ),
        (
            "a group's view first, the account's default view last",
            vec![group_views[1].clone(), PRIMARY_ARN.to_string()],
            vec![1],
        ),
        (
            "a group's view in the middle of three, the others resolving",
            vec![
                PRIMARY_ARN.to_string(),
                group_views[2].clone(),
                group_views[0].clone(),
            ],
            vec![2],
        ),
        (
            "two of its three sources are groups' views and both go away",
            vec![
                group_views[0].clone(),
                PRIMARY_ARN.to_string(),
                group_views[1].clone(),
            ],
            vec![0, 1],
        ),
    ];

    for (index, (case, sources, gone)) in rows.iter().enumerate() {
        let (router, engine) = world(&held);
        let arn = create(&router, case, &format!("over-group-views-{index}"), sources).await;

        // Before anything goes away the view aggregates views that all resolve,
        // so it is HEALTHY with nothing to explain.
        let got = health_of(&router, case, &arn).await;
        assert_eq!(
            got,
            (HEALTHY.to_string(), Vec::new()),
            "case {case:?}: a view whose every source resolves is HEALTHY, got {got:?}"
        );

        for &which in gone {
            forget_group(&engine, &held[which]);
        }

        // Each source that went away really is an ARN this plane answers 404
        // for, and each of the others still resolves: that is the existence
        // answer the health below is about.
        for (position, source) in sources.iter().enumerate() {
            let want = !gone
                .iter()
                .any(|&which| *source == group_views[which].as_str());
            let got = resolves(&router, case, source).await;
            assert_eq!(
                got, want,
                "case {case:?}: expected the source {source} at position {position} to \
                 resolve: {want}, got {got}"
            );
        }

        // The view itself is UNHEALTHY with the one modelled reason for it,
        // however many of its sources went away, and both reads that project a
        // view's health say so.
        let want = (UNHEALTHY.to_string(), vec![SOURCE_VIEW_NOT_FOUND.to_string()]);
        let got = health_of(&router, case, &arn).await;
        assert_eq!(
            got, want,
            "case {case:?}: expected {want:?} once {gone:?} went away, got {got:?}"
        );
        let listed = listed_health_of(&router, case, &arn).await;
        assert_eq!(
            listed, want,
            "case {case:?}: ListBillingViews must report the same health, got {listed:?}"
        );

        // The view's DEFINITION is untouched by any of it: the sources it was
        // minted over are the sources it is reported with, and the count the
        // other read derives agrees with them.
        let (reported, count) = definition_of(&router, case, &arn).await;
        assert_eq!(
            &reported, sources,
            "case {case:?}: expected the persisted sources {sources:?}, got {reported:?}"
        );
        assert_eq!(
            count,
            Some(sources.len() as u64),
            "case {case:?}: sourceViewCount counts the persisted sources, got {count:?}"
        );

        // And the condition clears the moment the ARNs resolve again, because
        // the health is derived from the state as it stands rather than recorded
        // when the group went away.
        for &which in gone {
            record_group(&engine, &held[which]);
        }
        let got = health_of(&router, case, &arn).await;
        assert_eq!(
            got,
            (HEALTHY.to_string(), Vec::new()),
            "case {case:?}: the view is HEALTHY again once its sources resolve, got {got:?}"
        );
    }
}

#[tokio::test]
async fn the_missing_source_reaches_the_views_further_down_the_chain() {
    let held = groups();
    let (router, engine) = world(&held);
    let case = "a view drawing from a view whose own source went away";

    let gone = &held[1];
    let inner = create(
        &router,
        case,
        "chain-inner",
        &[group_view_arn(gone.id), PRIMARY_ARN.to_string()],
    )
    .await;
    let outer = create(
        &router,
        case,
        "chain-outer",
        std::slice::from_ref(&inner),
    )
    .await;

    for arn in [&inner, &outer] {
        let got = health_of(&router, case, arn).await;
        assert_eq!(
            got,
            (HEALTHY.to_string(), Vec::new()),
            "case {case:?}: {arn} starts HEALTHY, got {got:?}"
        );
    }

    forget_group(&engine, gone);

    let got = health_of(&router, case, &inner).await;
    assert_eq!(
        got,
        (UNHEALTHY.to_string(), vec![SOURCE_VIEW_NOT_FOUND.to_string()]),
        "case {case:?}: the view that draws from the group's view reports the missing source, \
         got {got:?}"
    );
    // One step further down the chain the event is a source that is UNHEALTHY —
    // what that view can observe about its own source — not a missing one.
    let got = health_of(&router, case, &outer).await;
    assert_eq!(
        got,
        (UNHEALTHY.to_string(), vec![SOURCE_VIEW_UNHEALTHY.to_string()]),
        "case {case:?}: the view further down the chain inherits the condition, got {got:?}"
    );

    // The writers the model declares `BillingViewHealthStatusException` for
    // refuse the view while it is there, as they do for every other way out of
    // HEALTHY.
    let (status, refused) = call(
        &router,
        "AssociateSourceViews",
        &json!({ "arn": inner, "sourceViews": [PRIMARY_ARN] }),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "BillingViewHealthStatusException"),
        "case {case:?}: expected 400 BillingViewHealthStatusException, got {status} {refused:?}"
    );
    assert!(
        message(&refused).contains(&format!("Billing view {inner} is {UNHEALTHY}")),
        "case {case:?}: the refusal names the view and the status it is in, got {:?}",
        message(&refused)
    );
}

#[tokio::test]
async fn a_view_over_groups_that_are_all_still_held_stays_healthy() {
    let held = groups();
    let (router, _engine) = world(&held);
    let case = "every source is the view of a group the other service still holds";

    let sources: Vec<String> = held.iter().map(|group| group_view_arn(group.id)).collect();
    let arn = create(&router, case, "over-every-group", &sources).await;

    let got = health_of(&router, case, &arn).await;
    assert_eq!(
        got,
        (HEALTHY.to_string(), Vec::new()),
        "case {case:?}: a projected source that resolves is a source like any other, got {got:?}"
    );
    let (reported, count) = definition_of(&router, case, &arn).await;
    assert_eq!(
        (&reported, count),
        (&sources, Some(sources.len() as u64)),
        "case {case:?}: expected {sources:?}, got {reported:?} and {count:?}"
    );
}
