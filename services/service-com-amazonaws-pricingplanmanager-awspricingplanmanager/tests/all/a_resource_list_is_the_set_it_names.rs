// SPDX-License-Identifier: CC0-1.0

//! A `resourceArns` member is the SET of resources it names, wherever a `clientToken` is
//! weighed — on the call that MINTS a subscription and on the calls that CHANGE one.
//!
//! The member is "the ARNs of the resources to include in the subscription. Specify one or
//! more supported resources"
//! (`smithy_query(query="doc",shape="CreateSubscriptionInput",member="resourceArns")`), so a
//! request is told apart from another by the resources it names and not by the wording of
//! its list: a retry that re-words the list — the same resources in another order, or an
//! entry written more than once where the member's own rules admit one — is still the
//! request its token was given to, and is answered with the answer that request already
//! earned.
//!
//! `CreateSubscription` and the changing calls read that one rule out of one place, so this
//! suite drives it through an operation of each: the mint (`CreateSubscription`), a change
//! that takes resources IN (`AssociateResourcesToSubscription`) and a change that takes them
//! OFF (`DisassociateResourcesFromSubscription`). Whatever the rule says, all three have to
//! say it together — a service that read the wording two ways would disagree with itself
//! about which calls are retries.
//!
//! A list naming one resource more than once is a different matter on the two operations
//! that take resources to INCLUDE in a subscription: their own member rule refuses it before
//! any token is weighed (`requested_resource_set_refusals` pins that), so the repeated
//! wording below is driven through the removal, which names resources to take OFF and is not
//! gated by it.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The HTTP harness, the body builder, the resource-ARN forms, the settle poll and the
// read-back are `subscription_wire_form`'s and `subscription_lifecycle`'s — the ONE harness
// of this crate's integration tests — so this suite adds no second copy of any of them.
use super::subscription_lifecycle::{
    create_body_naming, distribution, hosted_zone, poll_until_active, read_back, web_acl,
};
use super::subscription_wire_form::{call, create, pages, router_on};

/// The plan family whose resource composition the model documents, at a tier that covers
/// the optional resources the changes below move.
const FAMILY: &str = "CloudFront";
const TIER: &str = "PRO";

/// How a retry re-words the list the call it retries named.
#[derive(Debug, Clone, Copy)]
enum Wording {
    /// The identical list.
    AsGiven,
    /// The same entries, last to first.
    Reversed,
    /// The same entries, carried round by one.
    Rotated,
    /// The same entries, with the first written again at the end.
    FirstRepeated,
}

impl Wording {
    /// `resources`, as this wording writes them.
    fn of(self, resources: &[String]) -> Vec<String> {
        let mut reworded = resources.to_vec();
        match self {
            Self::AsGiven => {}
            Self::Reversed => reworded.reverse(),
            Self::Rotated => reworded.rotate_left(1),
            Self::FirstRepeated => reworded.push(resources[0].clone()),
        }
        reworded
    }

    /// Whether this wording names a resource more than once, which the rules on the
    /// operations that take resources to INCLUDE refuse ahead of any token.
    fn names_a_resource_twice(self) -> bool {
        matches!(self, Self::FirstRepeated)
    }
}

/// A retry whose `resourceArns` is another wording of the same set is still the request its
/// `clientToken` was given to: `CreateSubscription` answers it with the response the minting
/// call served and mints no second subscription, and the two changing calls that carry the
/// member answer it with the answer their own first call produced, writing nothing.
///
/// The rows differ along how the retry re-words the list — the order of the entries and
/// whether one is written twice — which is what the rule generalises over.
#[tokio::test]
async fn a_retry_that_re_words_its_resource_list_is_the_request_it_retries() {
    let rows = [
        ("the identical list", Wording::AsGiven),
        ("the entries reversed", Wording::Reversed),
        ("the entries carried round by one", Wording::Rotated),
        ("one entry written twice", Wording::FirstRepeated),
    ];

    for (index, (label, wording)) in rows.into_iter().enumerate() {
        // An engine of its own per row: a resource is covered by at most one subscription.
        let router = router_on(Arc::new(engine::InMemoryEngine::new()));
        let covered = vec![
            distribution(&format!("E{index}WORDING")),
            web_acl(&format!("acl-wording-{index}")),
            hosted_zone(&format!("Z{index}WORDING")),
        ];
        let moving = vec![
            hosted_zone(&format!("Z{index}JOINA")),
            hosted_zone(&format!("Z{index}JOINB")),
        ];

        // 1. The mint: the request the token was minted for, then the same request with its
        //    list re-worded.
        let mut minting = create_body_naming(FAMILY, TIER, &covered, Some("IMMEDIATE"));
        minting["clientToken"] = json!(format!("wording-create-{index}"));
        let created = create(&router, minting.clone()).await;
        let arn = created.string("arn");
        if !wording.names_a_resource_twice() {
            let mut replay = minting.clone();
            replay["resourceArns"] = json!(wording.of(&covered));
            let answer = call(&router, "CreateSubscription", replay.clone(), None).await;
            assert_served_as(
                label,
                "CreateSubscription",
                &replay,
                &answer,
                &created.body,
                &created.require_etag(label),
            );
            let stored = stored_arns(&router).await;
            assert_eq!(
                stored,
                vec![arn.clone()],
                "case {label:?}: a retry that re-words its resource list mints no second \
                 subscription, got {stored:?}"
            );
        }

        // 2. A change that takes resources IN, retried with its list re-worded. Repetition
        //    is this operation's own refusal, ahead of the token, so that wording is left to
        //    the removal below.
        poll_until_active(&router, &arn, label).await;
        let (_, if_match) = read_back(&router, &arn, label).await;
        let mut joining = json!({"arn": arn, "resourceArns": moving});
        joining["clientToken"] = json!(format!("wording-associate-{index}"));
        let associated = call(
            &router,
            "AssociateResourcesToSubscription",
            joining.clone(),
            Some(&if_match),
        )
        .await;
        assert_eq!(
            associated.status, 200,
            "case {label:?}: AssociateResourcesToSubscription {joining:?} must be served, \
             got {} {:?}",
            associated.status, associated.body
        );
        let associated_etag = associated.require_etag(label);
        if !wording.names_a_resource_twice() {
            let mut replay = joining.clone();
            replay["resourceArns"] = json!(wording.of(&moving));
            let answer = call(
                &router,
                "AssociateResourcesToSubscription",
                replay.clone(),
                Some(&if_match),
            )
            .await;
            assert_served_as(
                label,
                "AssociateResourcesToSubscription",
                &replay,
                &answer,
                &associated.body,
                &associated_etag,
            );
        }

        // 3. A change that takes resources OFF, retried with its list re-worded — including
        //    the wording that names one resource twice.
        poll_until_active(&router, &arn, label).await;
        let (before, removal_if_match) = read_back(&router, &arn, label).await;
        let mut leaving = json!({"arn": arn, "resourceArns": moving});
        leaving["clientToken"] = json!(format!("wording-disassociate-{index}"));
        let removed = call(
            &router,
            "DisassociateResourcesFromSubscription",
            leaving.clone(),
            Some(&removal_if_match),
        )
        .await;
        assert_eq!(
            removed.status, 200,
            "case {label:?}: DisassociateResourcesFromSubscription {leaving:?} must be \
             served, got {} {:?}",
            removed.status, removed.body
        );
        let removed_etag = removed.require_etag(label);
        let mut replay = leaving.clone();
        replay["resourceArns"] = json!(wording.of(&moving));
        let answer = call(
            &router,
            "DisassociateResourcesFromSubscription",
            replay.clone(),
            Some(&removal_if_match),
        )
        .await;
        assert_served_as(
            label,
            "DisassociateResourcesFromSubscription",
            &replay,
            &answer,
            &removed.body,
            &removed_etag,
        );

        // The retries wrote nothing: the resources left the subscription once, and the
        // record is the one the change left behind.
        poll_until_active(&router, &arn, label).await;
        let (after, _) = read_back(&router, &arn, label).await;
        assert_eq!(
            resource_arns(&after),
            resource_arns(&before)
                .into_iter()
                .filter(|held| !moving.contains(held))
                .collect::<Vec<String>>(),
            "case {label:?}: the retried removal must take its resources off exactly once, \
             got {after:?}"
        );
    }
}

/// Assert that `answer` is the retry answer `expected_body` and `expected_etag` record: a
/// served call carrying the answer the call it retries produced.
fn assert_served_as(
    case: &str,
    operation: &str,
    asked: &Value,
    answer: &super::subscription_wire_form::Answer,
    expected_body: &Value,
    expected_etag: &str,
) {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: {operation} {asked:?} re-words the list of the request its token was \
         given to, so it must be served, got {} {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        &answer.body, expected_body,
        "case {case:?}: {operation} must answer a retry with the answer the first call \
         produced, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.require_etag(case),
        expected_etag,
        "case {case:?}: {operation} must answer a retry with the entity tag the first call \
         served"
    );
}

/// The resources a reported subscription covers.
fn resource_arns(subscription: &Value) -> Vec<String> {
    subscription
        .get("resourceArns")
        .and_then(Value::as_array)
        .expect("a subscription reports the resources it covers")
        .iter()
        .map(|entry| {
            entry
                .as_str()
                .expect("every covered resource is named by its ARN")
                .to_string()
        })
        .collect()
}

/// Every subscription ARN the store holds, read through `ListSubscriptions`' own paging.
async fn stored_arns(router: &MultiServiceRouter) -> Vec<String> {
    pages(router)
        .await
        .into_iter()
        .flatten()
        .map(|summary| {
            summary["arn"]
                .as_str()
                .expect("every summary names its subscription")
                .to_string()
        })
        .collect()
}
