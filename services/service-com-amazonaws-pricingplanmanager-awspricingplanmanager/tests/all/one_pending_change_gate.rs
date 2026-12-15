// SPDX-License-Identifier: CC0-1.0

//! Every operation that changes a subscription asks ONE pending-change gate, so all of them
//! answer a record that already carries a scheduled change identically.
//!
//! RULE: a change is never STACKED on one a subscription already has pending — "You cannot
//! update a subscription while a scheduled change is pending. To make a new change, first
//! cancel the pending change using `CancelSubscriptionChange`"
//! (`smithy_query(query="doc", shape="UpdateSubscription")`), and "The subscription must be
//! in an active state that is not pending other changes"
//! (`smithy_query(query="doc", shape="AssociateResourcesToSubscription")`) — so every
//! operation that changes a subscription answers a record that carries one with the modelled
//! `ConflictException` (HTTP 409) and writes nothing.
//!
//! The sibling suites pin that answer per operation. This one pins that there is a single
//! gate behind them: it drives the rule through one operation of EACH kind that asks it — the
//! plan-tier change, the cancellation, the approval, and both directions of a resource change
//! — and compares the answers, so the refusal cannot be stated differently for one of them
//! than for the others. Every row's request is one its operation admits apart from the
//! record's pending change, and every row's subject stands in the status that operation's own
//! status rule admits, so nothing but the pending change can account for the refusal.
//!
//! The rows differ along what the rule generalises over: which operation asks, which change is
//! pending (a cancellation and downgrades, with and without a target usage level), whether the
//! billing system has confirmed it yet (so the undated and the dated form of a pending change
//! are both covered), the plan family, the tier and how many resources the subscription
//! covers. Each row also pins that the refusal is INERT down to the stored change's own
//! instants, and that the identical request is admitted once the pending change has been
//! dropped the way the model names.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_pricingplanmanager_awspricingplanmanager::state::{
    now as state_now, ComAmazonawsPricingplanmanagerAwspricingplanmanagerState as ServiceState,
    ScheduledChangeRecord,
};

// The HTTP harness and the `CreateSubscription` body builder are `subscription_wire_form`'s —
// the ONE harness of this crate's integration tests — the sentence a stacked change is refused
// with and the reader of the stored change belong to the suite that pins this rule for
// `CancelSubscription`, and the resource ARN forms are the lifecycle suite's. This suite adds
// no second copy of any of them.
use super::cancel_refused_while_a_change_is_pending::{
    stored_change, Snapshot, PENDING_CHANGE_MESSAGE,
};
use super::subscription_lifecycle::hosted_zone;
use super::subscription_wire_form::{call, create, create_body, router_on, Answer};

/// How far past the clock the instants of a row's pending change are placed.
///
/// A year, so neither the confirmation the service owes the change nor the instant it applies
/// it at can be reached while the row runs, however long the host takes between two calls —
/// and the change stays well outside the window in which it can no longer be cancelled, which
/// the row's positive control needs. WRITTEN rather than waited for, so no row costs
/// wall-clock time.
const WELL_PAST_THE_TEST_SECONDS: i64 = 365 * 24 * 60 * 60;

/// The tier an `UpdateSubscription` row asks for. On the published ladder — "`FREE`, `PRO`,
/// `BUSINESS`, or `PREMIUM`"
/// (`smithy_query(query="doc", shape="Subscription", member="planTier")`) — so the move is one
/// the operation admits once no change is pending.
const UPDATE_TARGET_TIER: &str = "PRO";

/// The status a subscription created with the immediate approval mode stands in.
const ACTIVE: &str = "ACTIVE";

/// The status a paid subscription created with the manual approval mode stands in, and the
/// one status an approval is admitted in.
const PENDING_APPROVAL: &str = "PENDING_APPROVAL";

/// One operation that changes a subscription — one from each kind that asks the gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mutator {
    /// `UpdateSubscription`, moving the subscription to another tier of its plan.
    ChangeTier,
    /// `CancelSubscription`, ending the subscription.
    Cancel,
    /// `ApprovePaidSubscription`, putting a subscription held for approval into service.
    Approve,
    /// `AssociateResourcesToSubscription`, growing the covered set.
    AddResource,
    /// `DisassociateResourcesFromSubscription`, shrinking it.
    RemoveResource,
}

impl Mutator {
    /// The operation's name on the wire.
    fn operation(self) -> &'static str {
        match self {
            Self::ChangeTier => "UpdateSubscription",
            Self::Cancel => "CancelSubscription",
            Self::Approve => "ApprovePaidSubscription",
            Self::AddResource => "AssociateResourcesToSubscription",
            Self::RemoveResource => "DisassociateResourcesFromSubscription",
        }
    }

    /// The `approvalMode` a row's `CreateSubscription` asks for, so the record stands in a
    /// status this operation's own status rule admits: the approval is the one operation whose
    /// documented branch is about a subscription still waiting for one.
    fn approval_mode(self) -> &'static str {
        match self {
            Self::Approve => "MANUAL",
            _ => "IMMEDIATE",
        }
    }

    /// The status the row's subject stands in before the asserted call.
    fn subject_status(self) -> &'static str {
        match self {
            Self::Approve => PENDING_APPROVAL,
            _ => ACTIVE,
        }
    }

    /// The request this operation is asked with: admitted by every rule of the operation
    /// apart from the record's pending change. `held` is what the subscription covers and
    /// `joining` a resource no subscription covers.
    fn request(self, arn: &str, held: &[String], joining: &str) -> Value {
        match self {
            Self::ChangeTier => json!({"arn": arn, "planTier": UPDATE_TARGET_TIER}),
            Self::Cancel | Self::Approve => json!({"arn": arn}),
            Self::AddResource => json!({"arn": arn, "resourceArns": [joining]}),
            Self::RemoveResource => {
                let leaving = held
                    .last()
                    .unwrap_or_else(|| panic!("{arn}: the subscription covers a resource"));
                json!({"arn": arn, "resourceArns": [leaving]})
            }
        }
    }
}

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

    /// This change as the service's own stored form, built by the service's own constructors
    /// so a row places the record in the state a scheduling call leaves.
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

/// One operation asked of one subscription that already carries a pending change.
struct Case {
    mutator: Mutator,
    family: &'static str,
    tier: &'static str,
    resources: usize,
    /// The usage level the subscription itself is created with.
    usage_level: Option<&'static str>,
    pending: Pending,
    /// Whether the pending change has been confirmed by the time the call is made, so the
    /// rule is pinned on the dated form of a pending change as well as the undated one.
    confirmed: bool,
}

/// The rows: one operation of every kind that asks the gate, over both forms of pending
/// change. Every tier named is on the published ladder, and every row that is held for
/// approval buys a PAID tier, because "Free-tier subscriptions are always activated
/// immediately regardless of approval mode" and so are never held for approval at all.
const CASES: &[Case] = &[
    Case {
        mutator: Mutator::ChangeTier,
        family: "CloudFront",
        tier: "PREMIUM",
        resources: 2,
        usage_level: None,
        pending: Pending::Cancellation,
        confirmed: false,
    },
    Case {
        mutator: Mutator::Cancel,
        family: "Route53",
        tier: "BUSINESS",
        resources: 2,
        usage_level: Some("DEFAULT"),
        pending: Pending::Downgrade {
            tier: "PRO",
            usage_level: None,
        },
        confirmed: true,
    },
    Case {
        mutator: Mutator::Approve,
        family: "CloudFront",
        tier: "PRO",
        resources: 3,
        usage_level: None,
        pending: Pending::Cancellation,
        confirmed: false,
    },
    Case {
        mutator: Mutator::Approve,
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
    Case {
        mutator: Mutator::AddResource,
        family: "CloudFront",
        tier: "BUSINESS",
        resources: 3,
        usage_level: Some("DEFAULT"),
        pending: Pending::Downgrade {
            tier: "FREE",
            usage_level: None,
        },
        confirmed: false,
    },
    Case {
        mutator: Mutator::RemoveResource,
        family: "Route53",
        tier: "PREMIUM",
        resources: 2,
        usage_level: None,
        pending: Pending::Cancellation,
        confirmed: true,
    },
];

/// Place `pending` on the stored subscription `arn`, with every instant it carries pushed well
/// past the end of the test.
///
/// No request of this service attaches a change to a subscription that is still waiting for
/// approval, and a change whose instants were already in the past would be MATERIALISED by the
/// next call rather than still be pending, so a row places the change where the service keeps
/// it, through the service's own constructors. Nothing else about the record is touched: the
/// revision it publishes as its concurrency token is the one the create left, so the asserted
/// call is weighed against the tag a caller holds.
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

/// A refusal reduced to what every operation that asks the gate must answer identically: the
/// subscription each row names is its own, so the ARN the conflict carries is asserted beside
/// this rather than compared across rows.
type SharedRefusal = (u16, Option<String>, String);

/// The resources `body` names, in the order it names them.
fn named_resources(body: &Value, label: &str) -> Vec<String> {
    body["resourceArns"]
        .as_array()
        .unwrap_or_else(|| panic!("case {label}: the body names resources"))
        .iter()
        .map(|value| {
            value
                .as_str()
                .unwrap_or_else(|| panic!("case {label}: {value:?} is a resource ARN"))
                .to_string()
        })
        .collect()
}

/// Assert `answer` is the conflict a stacked change is refused with, and hand back the part of
/// it every operation must state identically.
fn pending_change_conflict(answer: &Answer, arn: &str, label: &str) -> SharedRefusal {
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
        "case {label}: a refused change publishes no tag, got {:?}",
        answer.etag
    );
    (
        answer.status,
        answer.error_code.clone(),
        answer.message(label),
    )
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
        "case {label}: a refused change must leave the subscription alone, got {:?}",
        after.body
    );
    assert_eq!(
        after.require_etag(label),
        before_etag,
        "case {label}: a refused change must not mint a new tag"
    );
    let still = stored_change(engine, arn, label);
    assert_eq!(
        still, *before_change,
        "case {label}: expected the pending change {before_change:?}, got {still:?}"
    );
}

/// Every operation that changes a subscription refuses a record that already carries a
/// scheduled change with the SAME conflict, inertly — and admits the identical request once
/// that change has been dropped.
#[tokio::test]
async fn every_mutator_asks_one_pending_change_gate() {
    let mut answered: Vec<(&'static str, SharedRefusal)> = Vec::new();

    for case in CASES {
        let operation = case.mutator.operation();
        let label = format!("{operation} on {}/{}", case.family, case.tier);
        let case_label = label.as_str();
        // A router of its own per row: a resource is covered by at most one subscription, so
        // two rows over the same resources would be one account rather than two.
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(Arc::clone(&engine));

        let body = create_body(
            case.family,
            case.tier,
            case.resources,
            case.usage_level,
            Some(case.mutator.approval_mode()),
        );
        let held = named_resources(&body, case_label);
        let created = create(&router, body).await;
        let arn = created.string("arn");
        assert_eq!(
            created.string("status"),
            case.mutator.subject_status(),
            "case {case_label}: the row's subject must stand in the status {operation} is \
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

        // A Route 53 hosted zone is required by no plan family's composition and is covered by
        // no subscription of this row's own router, so it is a resource an addition could name
        // were the record's pending change not what refuses it.
        let joining = hosted_zone("ZJOINING");
        let request = case.mutator.request(&arn, &held, &joining);

        // THE ASSERTED CALL, made twice: the second one is what a client retrying its change
        // sends, and it must not re-date the change the first one was refused by.
        for attempt in 1..=2 {
            let attempt_label = format!("{case_label}/attempt {attempt}");
            let refused = call(&router, operation, request.clone(), Some(&before_etag)).await;
            let refusal = pending_change_conflict(&refused, &arn, &attempt_label);
            if attempt == 1 {
                answered.push((operation, refusal));
            }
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

        // The positive control: the identical request, once the pending change has been
        // dropped the way the model names. Only the gate under test stood between the request
        // and its answer, so with the change gone the call is admitted.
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
        // "The subscription returns to its state before the change was scheduled": the record
        // still reports the tier and the status it held all along, because a scheduled change
        // never moved either.
        assert_eq!(
            (dropped.string("status"), dropped.string("planTier")),
            (
                case.mutator.subject_status().to_string(),
                case.tier.to_string()
            ),
            "case {case_label}: expected the record's own state {}/{}, got {:?}",
            case.mutator.subject_status(),
            case.tier,
            dropped.body
        );

        let admitted = call(
            &router,
            operation,
            request.clone(),
            Some(&dropped.require_etag(case_label)),
        )
        .await;
        assert_eq!(
            admitted.status, 200,
            "case {case_label}: the identical request must be admitted once no change is \
             pending, got {} {:?}",
            admitted.status,
            admitted.body
        );
        assert_eq!(
            admitted.string("arn"),
            arn,
            "case {case_label}: the admitted call answers for the subscription it named, got \
             {:?}",
            admitted.body
        );
        assert!(
            admitted.etag.is_some(),
            "case {case_label}: an admitted change publishes the tag it minted, got {:?}",
            admitted.body
        );
    }

    // THE SHARED GATE: every operation refused one record's pending change with the same
    // status, the same class and the same sentence, so none of them can come to state the
    // refusal differently from the others.
    let (first_operation, expected) = answered
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("the rows drove every mutator"));
    for (operation, refusal) in &answered {
        assert_eq!(
            *refusal, expected,
            "case {operation}: {operation} and {first_operation} must refuse a pending change \
             identically, got {refusal:?} and {expected:?}"
        );
    }
    assert_eq!(
        answered.len(),
        CASES.len(),
        "every row must have answered, got {answered:?}"
    );
}
