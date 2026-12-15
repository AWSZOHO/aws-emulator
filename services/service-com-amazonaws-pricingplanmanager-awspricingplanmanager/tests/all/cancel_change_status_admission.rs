// SPDX-License-Identifier: CC0-1.0

//! Which statuses `CancelSubscriptionChange` drops a pending change from, and what it
//! answers a record in any other.
//!
//! RULE: a request that changes a stored subscription is weighed against the record's own
//! STATUS before anything is written, and the statuses it is admitted in are the ones the
//! model names a branch for that kind of change. The drop of a pending change is documented
//! by the state it returns the record to rather than by a status of its own — "The
//! subscription returns to its state before the change was scheduled"
//! (`smithy_query(query="doc", shape="CancelSubscriptionChange")`) — so it is admitted in
//! the statuses a subscription stands in while it holds a change to drop and its own state
//! is still intact: the active status a change is scheduled from, and the status a
//! subscription held for approval stands in. A record that is applying a change is one the
//! model tells the caller to wait out — "`SYNC_IN_PROGRESS` — A change is being applied to
//! the subscription. Wait for the operation to complete before making additional changes."
//! (`smithy_query(query="doc", shape="Status")`) — and one in the error status, "`FAILED` —
//! The subscription encountered an error", is not a record whose earlier state this call
//! returns it to, so both answer the modelled business-rule refusal (`ValidationException`,
//! HTTP 400) naming that status, write nothing, and admit the identical call once the record
//! admits a change again.
//!
//! The rows differ along what the rule generalises over: which status the record stands in
//! (both the model names a branch for, and both it does not), which change is pending (a
//! cancellation and downgrades), the plan family, the tier and how many resources the
//! subscription covers.
//!
//! No caller path leaves a record carrying a pending change in a status other than the one
//! it was scheduled from, so the row's status is WRITTEN into the store the handlers read —
//! as the sibling suites write a pending change itself and its instants — rather than
//! waited or manoeuvred for. Nothing here waits on wall-clock time: the pending change's
//! confirmation and due instant are held well past the end of the test, so what every
//! asserted call finds is the same however long the host takes between two of them.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_pricingplanmanager_awspricingplanmanager::state::{
    now as state_now, ComAmazonawsPricingplanmanagerAwspricingplanmanagerState as ServiceState,
    Status,
};

// The HTTP harness and the `CreateSubscription` body builder are `subscription_wire_form`'s
// — the ONE harness of this crate's integration tests — and holding a pending change's
// confirmation off belongs to the suite that owns that rule. This suite adds no second copy
// of either.
use super::scheduled_change_confirmation::hold_confirmation_off;
use super::subscription_wire_form::{call, create, create_body, router_on, Answer};

/// The status a pending change is scheduled from, the one in which "the subscription is
/// active and resources are covered by flat-rate pricing"
/// (`smithy_query(query="doc", shape="Status")`).
const ACTIVE: &str = "ACTIVE";

/// The status a subscription waiting for `ApprovePaidSubscription` stands in, the other one
/// in which the record's own state is intact.
const PENDING_APPROVAL: &str = "PENDING_APPROVAL";

/// How far past the clock an instant a row must not reach is placed, so a status written
/// for the length of a row is not taken back by the clock.
const WELL_PAST_THE_TEST_SECONDS: i64 = 365 * 24 * 60 * 60;

/// The refusal a subscription in `status` answers a cancel of its pending change with: the
/// status the record stands in and the statuses the change asked for is admitted in, so a
/// caller reads the rule it broke.
fn expected_refusal(arn: &str, status: &str) -> String {
    format!(
        "Cannot cancel the pending change on subscription {arn}: the subscription is \
         {status}; its pending change can be cancelled only while it is {ACTIVE} or \
         {PENDING_APPROVAL}."
    )
}

/// The change a row has pending on its subscription, and the request that attaches it.
#[derive(Debug, Clone, Copy)]
enum Pending {
    /// `CancelSubscription` on an active subscription: a pending `CANCELLATION`.
    Cancellation,
    /// `UpdateSubscription` to a lower tier: a pending `DOWNGRADE`.
    Downgrade(&'static str),
}

impl Pending {
    /// The operation and body that attach this change to `arn`.
    fn request(self, arn: &str) -> (&'static str, Value) {
        match self {
            Self::Cancellation => ("CancelSubscription", json!({"arn": arn})),
            Self::Downgrade(tier) => (
                "UpdateSubscription",
                json!({"arn": arn, "planTier": tier}),
            ),
        }
    }
}

/// One row: a subscription carrying a pending change, standing in a named status.
struct Case {
    label: &'static str,
    family: &'static str,
    tier: &'static str,
    resources: usize,
    pending: Pending,
    /// The status the record stands in when the cancel of its pending change is asked for.
    standing: Status,
    /// Whether that status admits the drop.
    admitted: bool,
}

/// The rows: both statuses the model names a branch for and both it does not, across both
/// kinds of pending change, both plan families, tiers on the published ladder — "`FREE`,
/// `PRO`, `BUSINESS`, or `PREMIUM`"
/// (`smithy_query(query="doc", shape="Subscription", member="planTier")`) — and resource
/// counts within the modelled bound.
const CASES: &[Case] = &[
    Case {
        label: "an active subscription carrying a downgrade",
        family: "CloudFront",
        tier: "PREMIUM",
        resources: 2,
        pending: Pending::Downgrade("PRO"),
        standing: Status::Active,
        admitted: true,
    },
    Case {
        label: "an active subscription carrying a cancellation",
        family: "Route53",
        tier: "FREE",
        resources: 3,
        pending: Pending::Cancellation,
        standing: Status::Active,
        admitted: true,
    },
    Case {
        label: "a subscription waiting for approval, carrying a cancellation",
        family: "Route53",
        tier: "PRO",
        resources: 1,
        pending: Pending::Cancellation,
        standing: Status::PendingApproval,
        admitted: true,
    },
    Case {
        label: "a subscription applying a change, carrying a downgrade",
        family: "CloudFront",
        tier: "BUSINESS",
        resources: 4,
        pending: Pending::Downgrade("FREE"),
        standing: Status::SyncInProgress,
        admitted: false,
    },
    Case {
        label: "a subscription applying a change, carrying a cancellation",
        family: "Route53",
        tier: "BUSINESS",
        resources: 2,
        pending: Pending::Cancellation,
        standing: Status::SyncInProgress,
        admitted: false,
    },
    Case {
        label: "a failed subscription carrying a downgrade",
        family: "Route53",
        tier: "PREMIUM",
        resources: 2,
        pending: Pending::Downgrade("BUSINESS"),
        standing: Status::Failed,
        admitted: false,
    },
    Case {
        label: "a failed subscription carrying a cancellation",
        family: "CloudFront",
        tier: "PRO",
        resources: 2,
        pending: Pending::Cancellation,
        standing: Status::Failed,
        admitted: false,
    },
];

/// Stand the stored subscription `arn` in `status`.
///
/// A record that reports a change is being applied carries the instant that application is
/// owed at, so it is written well past the end of the test: the status a row is about is
/// the one every call in that row finds, rather than one the clock takes back between two
/// of them. A record in any other status is applying nothing, so it carries no such instant.
fn stand_in_status(engine: &Arc<engine::InMemoryEngine>, arn: &str, status: Status, case: &str) {
    let state = engine.state::<ServiceState>();
    let mut store = state.lock();
    let record = store
        .subscriptions
        .get_mut(arn)
        .unwrap_or_else(|| panic!("case {case}: the subscription is stored"));
    record.status = status;
    record.sync_completes_at = match status {
        Status::SyncInProgress => Some(aws_smithy_types::DateTime::from_secs(
            state_now().secs() + WELL_PAST_THE_TEST_SECONDS,
        )),
        _ => None,
    };
}

/// `GetSubscription` for `arn`, asserting only that it answered.
async fn read(router: &MultiServiceRouter, arn: &str, case: &str) -> Answer {
    let fetched = call(router, "GetSubscription", json!({"arn": arn}), None).await;
    assert_eq!(
        fetched.status, 200,
        "case {case}: the subscription must stay readable, got {} {:?}",
        fetched.status, fetched.body
    );
    fetched
}

/// `CancelSubscriptionChange` for `arn` under `if_match`.
async fn cancel_change(router: &MultiServiceRouter, arn: &str, if_match: &str) -> Answer {
    call(
        router,
        "CancelSubscriptionChange",
        json!({"arn": arn}),
        Some(if_match),
    )
    .await
}

/// A cancel of a pending change is admitted only in the statuses in which the record's own
/// state is the one the call returns it to: a record standing anywhere else answers the
/// modelled business-rule refusal naming that status, writes nothing — the change it carries
/// is still there, under the token it was carrying — and admits the identical call once it
/// admits a change again.
#[tokio::test]
async fn a_pending_change_is_dropped_only_from_a_status_that_admits_a_change() {
    for case in CASES {
        let label = format!("{} ({}/{})", case.label, case.family, case.tier);
        let case_label = label.as_str();
        // A router of its own per row: a resource is covered by at most one subscription,
        // so two rows over the same resources would be one account rather than two.
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(Arc::clone(&engine));

        let created = create(
            &router,
            create_body(case.family, case.tier, case.resources, None, Some("IMMEDIATE")),
        )
        .await;
        let arn = created.string("arn");
        assert_eq!(
            created.string("status"),
            ACTIVE,
            "case {case_label}: a change is scheduled from the active status, got {:?}",
            created.body
        );

        // The pending change this row is about...
        let (scheduler, scheduling_body) = case.pending.request(&arn);
        let scheduled = call(
            &router,
            scheduler,
            scheduling_body,
            Some(&created.require_etag(case_label)),
        )
        .await;
        assert_eq!(
            scheduled.status, 200,
            "case {case_label}: {scheduler} must attach the pending change, got {} {:?}",
            scheduled.status, scheduled.body
        );
        // ...held exactly as it was attached for the length of the row, so neither the
        // clock confirming it nor the change falling due can account for what the asserted
        // calls below find.
        hold_confirmation_off(&engine, &arn, case_label);
        // ...and the status the row is about.
        stand_in_status(&engine, &arn, case.standing, case_label);

        let before = read(&router, &arn, case_label).await;
        assert_eq!(
            before.string("status"),
            case.standing.wire(),
            "case {case_label}: the subject must stand in the status the row is about, got \
             {:?}",
            before.body
        );
        assert!(
            before.body.get("scheduledChange").is_some(),
            "case {case_label}: the subject must carry the change the call would drop, got \
             {:?}",
            before.body
        );
        let before_etag = before.require_etag(case_label);

        let answered = cancel_change(&router, &arn, &before_etag).await;

        if case.admitted {
            assert_eq!(
                answered.status, 200,
                "case {case_label}: the pending change must be cancellable, got {} {:?}",
                answered.status, answered.body
            );
            assert!(
                answered.body.get("scheduledChange").is_none(),
                "case {case_label}: the cancelled change must be gone, got {:?}",
                answered.body
            );
            // "The subscription returns to its state before the change was scheduled": the
            // tier and the status the record held all along, because a scheduled change
            // moved neither.
            assert_eq!(
                (answered.string("planTier"), answered.string("status")),
                (case.tier.to_string(), case.standing.wire().to_string()),
                "case {case_label}: expected the record's own state {}/{}, got {:?}",
                case.tier,
                case.standing.wire(),
                answered.body
            );
            let read_back = read(&router, &arn, case_label).await;
            assert_eq!(
                read_back.body, answered.body,
                "case {case_label}: GetSubscription must agree with CancelSubscriptionChange, \
                 got {:?}",
                read_back.body
            );
            continue;
        }

        let expected = expected_refusal(&arn, case.standing.wire());
        assert_eq!(
            (answered.status, answered.error_code.as_deref()),
            (400, Some("ValidationException")),
            "case {case_label}: expected 400 ValidationException, got {} {:?}",
            answered.status,
            answered.body
        );
        let message = answered.message(case_label);
        assert_eq!(
            message, expected,
            "case {case_label}: expected {expected:?}, got {message:?}"
        );
        assert_eq!(
            answered.opt_string("resourceId").as_deref(),
            Some(arn.as_str()),
            "case {case_label}: the refusal is about the subscription's own state, so it \
             identifies the subscription, got {:?}",
            answered.body
        );
        assert_eq!(
            answered.etag, None,
            "case {case_label}: a refused cancel publishes no token, got {:?}",
            answered.etag
        );

        // INERT: the refusal wrote nothing — the record still carries its pending change,
        // and not even a new concurrency token was minted.
        let after = read(&router, &arn, case_label).await;
        assert_eq!(
            after.body, before.body,
            "case {case_label}: a refused cancel must leave the record alone, got {:?}",
            after.body
        );
        assert_eq!(
            after.require_etag(case_label),
            before_etag,
            "case {case_label}: a refused cancel must not mint a new token"
        );

        // The positive control: the identical call, under the same token, once the record
        // stands in a status that admits a change again — so nothing but the status
        // accounted for the refusal.
        stand_in_status(&engine, &arn, Status::Active, case_label);
        let admitted = cancel_change(&router, &arn, &before_etag).await;
        assert_eq!(
            admitted.status, 200,
            "case {case_label}: the identical call must be admitted once the record admits a \
             change, got {} {:?}",
            admitted.status,
            admitted.body
        );
        assert!(
            admitted.body.get("scheduledChange").is_none(),
            "case {case_label}: the admitted call must drop the pending change, got {:?}",
            admitted.body
        );
    }
}
