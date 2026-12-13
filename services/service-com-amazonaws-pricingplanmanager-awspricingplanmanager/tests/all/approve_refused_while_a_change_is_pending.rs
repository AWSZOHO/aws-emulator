// SPDX-License-Identifier: CC0-1.0

//! An `ApprovePaidSubscription` asked of a subscription that already carries a scheduled
//! change is refused, and the change it carries is left exactly as it stood.
//!
//! RULE: a change is never STACKED on one a subscription already has pending — "You cannot
//! update a subscription while a scheduled change is pending. To make a new change, first
//! cancel the pending change using `CancelSubscriptionChange`"
//! (`smithy_query(query="doc", shape="UpdateSubscription")`), and "The subscription must be
//! in an active state that is not pending other changes"
//! (`smithy_query(query="doc", shape="AssociateResourcesToSubscription")`) — so EVERY
//! operation that changes a subscription answers a record that carries one with the modelled
//! `ConflictException` (HTTP 409) and writes nothing. The approval is one of them: it
//! "activat[es] it and start[s] billing"
//! (`smithy_query(query="doc", shape="ApprovePaidSubscription")`), which is a change to the
//! stored subscription, so a record whose cancellation or downgrade is still pending is one
//! the approval cannot put into service and bill — the pending change is the caller's to
//! drop with `CancelSubscriptionChange` first.
//!
//! No request of this service attaches a change to a subscription that is still waiting for
//! approval, so each row places the pending change where the service keeps it, through the
//! service's OWN constructors for a pending cancellation and a pending downgrade: the rule
//! is about the record's state, and this is that state.
//!
//! The rows differ along what the rule generalises over: WHICH change is pending (a
//! cancellation and downgrades, with and without a target usage level), whether the billing
//! system has confirmed it yet (so both the undated and the dated form of a pending change
//! are covered), the plan family, the tier and how many resources the subscription covers.
//! The record's own status is `PENDING_APPROVAL` in every row — the one status an approval
//! IS admitted in — so nothing but the pending change can account for the refusal.
//!
//! Each row asserts the refusal over the wire (status, class, message and the subscription
//! it names), that it is INERT down to the stored change's own instants, that the sibling
//! mutator whose own status rule admits this record answers it identically, and that the
//! identical approval is admitted once the pending change has been dropped.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_pricingplanmanager_awspricingplanmanager::state::{
    now as state_now, ComAmazonawsPricingplanmanagerAwspricingplanmanagerState as ServiceState,
    ScheduledChangeRecord,
};

// The HTTP harness and the `CreateSubscription` body builder are `subscription_wire_form`'s
// — the ONE harness of this crate's integration tests — and the sentence a stacked change is
// refused with, together with the reader of the stored change, belong to the sibling suite
// that pins this same rule for `CancelSubscription`. This suite adds no second copy of any
// of them.
use super::cancel_refused_while_a_change_is_pending::{
    stored_change, Snapshot, PENDING_CHANGE_MESSAGE,
};
use super::subscription_wire_form::{call, create, create_body, router_on, Answer};

/// The status the model names the approval's one branch for, and the status every row's
/// subject stands in.
const PENDING_APPROVAL: &str = "PENDING_APPROVAL";

/// The status an approved subscription reports.
const ACTIVE: &str = "ACTIVE";

/// How far past the clock the instants of a row's pending change are placed.
///
/// A year, so neither the confirmation the service owes the change nor the instant it
/// applies it at can be reached while the row runs, however long the host takes between two
/// calls — and the change is well outside the window in which it can no longer be cancelled,
/// which the row's positive control needs. WRITTEN rather than waited for, so no row costs
/// wall-clock time.
const WELL_PAST_THE_TEST_SECONDS: i64 = 365 * 24 * 60 * 60;

/// The change a row has pending on its subscription.
#[derive(Debug, Clone, Copy)]
enum Pending {
    /// The pending `CANCELLATION` a cancel attaches to an active subscription.
    Cancellation,
    /// The pending `DOWNGRADE` an update attaches, whose target tier and usage level live
    /// ONLY on the change. `None` is the documented reset of the usage level to the default.
    Downgrade {
        tier: &'static str,
        usage_level: Option<&'static str>,
    },
}

impl Pending {
    /// The modelled `ScheduledChangeType` this change carries.
    fn change_type(self) -> &'static str {
        match self {
            Self::Cancellation => "CANCELLATION",
            Self::Downgrade { .. } => "DOWNGRADE",
        }
    }

    /// This change as the service's own stored form, built by the service's own
    /// constructors so a row places the record in the state a scheduling call leaves.
    fn record(self) -> ScheduledChangeRecord {
        let now = state_now();
        match self {
            Self::Cancellation => ScheduledChangeRecord::pending_cancellation(now),
            Self::Downgrade { tier, usage_level } => ScheduledChangeRecord::pending_downgrade(
                now,
                tier.to_string(),
                usage_level.map(str::to_string),
            ),
        }
    }
}

/// One subscription held for approval that carries a pending change.
struct Case {
    label: &'static str,
    family: &'static str,
    tier: &'static str,
    resources: usize,
    /// The usage level the subscription itself is created with.
    usage_level: Option<&'static str>,
    pending: Pending,
    /// Whether the pending change has been confirmed by the time the approval is asked for,
    /// so the rule is pinned on the dated form of a pending change as well as the undated
    /// one.
    confirmed: bool,
}

/// The rows. Every tier named is on the published ladder — "`FREE`, `PRO`, `BUSINESS`, or
/// `PREMIUM`" (`smithy_query(query="doc", shape="Subscription", member="planTier")`) — and
/// every row buys a PAID tier, because "Free-tier subscriptions are always activated
/// immediately regardless of approval mode" and so are never held for approval at all.
const CASES: &[Case] = &[
    Case {
        label: "an undated cancellation",
        family: "CloudFront",
        tier: "PRO",
        resources: 2,
        usage_level: None,
        pending: Pending::Cancellation,
        confirmed: false,
    },
    Case {
        label: "a confirmed cancellation",
        family: "Route53",
        tier: "PREMIUM",
        resources: 3,
        usage_level: Some("DEFAULT"),
        pending: Pending::Cancellation,
        confirmed: true,
    },
    Case {
        label: "an undated downgrade to the lowest tier",
        family: "CloudFront",
        tier: "PREMIUM",
        resources: 4,
        usage_level: None,
        pending: Pending::Downgrade {
            tier: "FREE",
            usage_level: None,
        },
        confirmed: false,
    },
    Case {
        label: "an undated downgrade carrying a target usage level",
        family: "CloudFront",
        tier: "BUSINESS",
        resources: 5,
        usage_level: Some("DEFAULT"),
        pending: Pending::Downgrade {
            tier: "PRO",
            usage_level: Some("LEVEL_2"),
        },
        confirmed: false,
    },
    Case {
        label: "a confirmed downgrade one step down the ladder",
        family: "Route53",
        tier: "PREMIUM",
        resources: 1,
        usage_level: Some("LEVEL_2"),
        pending: Pending::Downgrade {
            tier: "BUSINESS",
            usage_level: Some("DEFAULT"),
        },
        confirmed: true,
    },
];

/// Place `pending` on the stored subscription `arn`, with every instant it carries pushed
/// well past the end of the test.
///
/// The clock is the service's, and a change whose instants were already in the past would be
/// MATERIALISED by the next call rather than still be pending, so a row that is about a
/// pending change places them out of the clock's reach instead of waiting on them. Nothing
/// else about the record is touched: the revision it publishes as its concurrency token is
/// the one the create left, so the asserted call is weighed against the tag a caller holds.
fn attach_pending_change(
    engine: &Arc<engine::InMemoryEngine>,
    arn: &str,
    case: &Case,
    label: &str,
) {
    let far_future =
        aws_smithy_types::DateTime::from_secs(state_now().secs() + WELL_PAST_THE_TEST_SECONDS);
    let mut change = case.pending.record();
    change.takes_effect_at = far_future;
    change.confirm_at = far_future;
    change.due_at = far_future;
    change.confirmed = case.confirmed;

    let state = engine.state::<ServiceState>();
    let mut store = state.lock();
    let record = store
        .subscriptions
        .get_mut(arn)
        .unwrap_or_else(|| panic!("case {label}: the subscription is stored"));
    record.scheduled_change = Some(change);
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

/// `ApprovePaidSubscription` for `arn` under `etag`.
async fn approve(router: &MultiServiceRouter, arn: &str, etag: &str) -> Answer {
    call(
        router,
        "ApprovePaidSubscription",
        json!({"arn": arn}),
        Some(etag),
    )
    .await
}

/// One refusal reduced to what two mutators of one record must answer identically.
type Refusal = (u16, Option<String>, Value);

/// The refusal `answer` carries.
fn refusal(answer: &Answer) -> Refusal {
    (
        answer.status,
        answer.error_code.clone(),
        answer.body.clone(),
    )
}

/// Assert that `answer` is the conflict every mutator refuses a stacked change with.
fn assert_pending_change_conflict(answer: &Answer, arn: &str, label: &str) {
    assert_eq!(
        (answer.status, answer.error_code.as_deref()),
        (409, Some("ConflictException")),
        "case {label}: expected 409 ConflictException, got {} {:?}",
        answer.status,
        answer.body
    );
    assert_eq!(
        answer.message(label),
        PENDING_CHANGE_MESSAGE,
        "case {label}: expected {PENDING_CHANGE_MESSAGE:?}, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.opt_string("resourceId").as_deref(),
        Some(arn),
        "case {label}: the conflict names the subscription, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.etag, None,
        "case {label}: a refused approval publishes no tag, got {:?}",
        answer.etag
    );
}

/// Assert that nothing about the record or the change it carries moved.
async fn assert_inert(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    arn: &str,
    before: &Answer,
    before_etag: &str,
    before_change: &Snapshot,
    label: &str,
) {
    let after = read(router, arn, label).await;
    assert_eq!(
        after.body, before.body,
        "case {label}: a refused approval must leave the subscription alone, got {:?}",
        after.body
    );
    assert_eq!(
        after.string("status"),
        PENDING_APPROVAL,
        "case {label}: a refused approval must not activate the subscription, got {:?}",
        after.body
    );
    assert_eq!(
        after.require_etag(label),
        before_etag,
        "case {label}: a refused approval must not mint a new tag"
    );
    let still = stored_change(engine, arn, label);
    assert_eq!(
        still, *before_change,
        "case {label}: expected the pending change {before_change:?}, got {still:?}"
    );
}

/// An approval asked of a subscription that already carries a scheduled change is the
/// modelled conflict, inertly — and the identical approval is admitted once that change has
/// been dropped the way the model names.
#[tokio::test]
async fn an_approval_is_refused_while_a_change_is_pending_and_leaves_it_untouched() {
    for case in CASES {
        let label = format!("{} ({}/{})", case.label, case.family, case.tier);
        let case_label = label.as_str();
        // A router of its own per row: a resource is covered by at most one subscription,
        // so two rows over the same resources would be one account rather than two.
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(Arc::clone(&engine));

        let created = create(
            &router,
            create_body(
                case.family,
                case.tier,
                case.resources,
                case.usage_level,
                Some("MANUAL"),
            ),
        )
        .await;
        let arn = created.string("arn");
        assert_eq!(
            created.string("status"),
            PENDING_APPROVAL,
            "case {case_label}: the row's subject must be in the status an approval is \
             admitted in, got {:?}",
            created.body
        );

        attach_pending_change(&engine, &arn, case, case_label);

        let before = read(&router, &arn, case_label).await;
        let before_etag = before.require_etag(case_label);
        let before_change = stored_change(&engine, &arn, case_label);
        assert_eq!(
            before_change.0,
            case.pending.change_type(),
            "case {case_label}: expected a pending {}, got {before_change:?}",
            case.pending.change_type()
        );
        assert_eq!(
            before_change.1, case.confirmed,
            "case {case_label}: expected confirmed={}, got {before_change:?}",
            case.confirmed
        );

        // THE ASSERTED CALL, made twice: the second one is what a client retrying its
        // approval sends, and it must not re-date the change the first one was refused by.
        for attempt in 1..=2 {
            let attempt_label = format!("{case_label}/attempt {attempt}");
            let refused = approve(&router, &arn, &before_etag).await;
            assert_pending_change_conflict(&refused, &arn, &attempt_label);
            assert_inert(
                &router,
                &engine,
                &arn,
                &before,
                &before_etag,
                &before_change,
                &attempt_label,
            )
            .await;
        }

        // ...and the sibling mutator whose own status rule admits a record waiting for
        // approval answers this one state identically, so no two mutators of one record can
        // come to read its pending change differently. (The other three are refused on the
        // record's STATUS first — their own documented branches are about an active
        // subscription — which is a different rule, pinned by the suites that own it.)
        let cancelled = call(
            &router,
            "CancelSubscription",
            json!({"arn": arn.clone()}),
            Some(&before_etag),
        )
        .await;
        let cancel_label = format!("{case_label}/CancelSubscription");
        assert_pending_change_conflict(&cancelled, &arn, &cancel_label);
        let approved = approve(&router, &arn, &before_etag).await;
        assert_eq!(
            refusal(&approved),
            refusal(&cancelled),
            "case {case_label}: ApprovePaidSubscription and CancelSubscription must answer \
             one record state identically, got {:?} and {:?}",
            approved.body,
            cancelled.body
        );
        assert_inert(
            &router,
            &engine,
            &arn,
            &before,
            &before_etag,
            &before_change,
            &format!("{case_label}/after the siblings"),
        )
        .await;

        // The positive control: the identical approval, once the pending change has been
        // dropped the way the model names.
        let dropped = call(
            &router,
            "CancelSubscriptionChange",
            json!({"arn": arn.clone()}),
            Some(&before_etag),
        )
        .await;
        assert_eq!(
            dropped.status, 200,
            "case {case_label}: the pending change must be droppable, got {} {:?}",
            dropped.status, dropped.body
        );
        assert!(
            dropped.body.get("scheduledChange").is_none(),
            "case {case_label}: dropping the change leaves none pending, got {:?}",
            dropped.body
        );
        // "The subscription returns to its state before the change was scheduled": it is
        // still waiting for the approval, on the tier it was created with.
        assert_eq!(
            (dropped.string("status"), dropped.string("planTier")),
            (PENDING_APPROVAL.to_string(), case.tier.to_string()),
            "case {case_label}: expected the record's own state {PENDING_APPROVAL}/{}, got \
             {:?}",
            case.tier,
            dropped.body
        );

        let admitted = approve(&router, &arn, &dropped.require_etag(case_label)).await;
        assert_eq!(
            admitted.status, 200,
            "case {case_label}: the identical approval must be admitted once no change is \
             pending, got {} {:?}",
            admitted.status,
            admitted.body
        );
        assert_eq!(
            admitted.string("status"),
            ACTIVE,
            "case {case_label}: the admitted approval activates the subscription, got {:?}",
            admitted.body
        );
        // ROUND TRIP: the activation is what the service's own reader reports.
        let read_back = read(&router, &arn, case_label).await;
        assert_eq!(
            read_back.string("status"),
            ACTIVE,
            "case {case_label}: the activation must be stored, got {:?}",
            read_back.body
        );
        assert_eq!(
            read_back.require_etag(case_label),
            admitted.require_etag(case_label),
            "case {case_label}: the token a read reports is the one the approval minted"
        );
    }
}
