// SPDX-License-Identifier: CC0-1.0

//! A transition the CLOCK already owed is not a revision of the subscription.
//!
//! RULE: a subscription's record is revised by the calls its CALLERS make to it, so a
//! transition the clock had already made due — materialised by whichever call happens to
//! arrive next, a pure read included — moves neither `updatedAt`, "the date and time when
//! the subscription was last modified"
//! (`smithy_query(query="doc", shape="Subscription", member="updatedAt")`), nor the
//! concurrency token the record publishes, which is the count of those writes rather than a
//! digest over its content. So two reads of a subscription nobody has written answer the
//! same token and the same instants, and the `ETag` the last write published is still the
//! record's current version however much falls due before the caller spends it on an
//! `If-Match`.
//!
//! Without the rule a plain `GetSubscription` or `ListSubscriptions` invalidates a tag the
//! service handed its caller: the next mutator that carries it is refused over a version
//! nobody but the clock ever moved.
//!
//! The rows span every transition this service owes the clock — the completion of a
//! resource change (started by each of the two writers that start one), the application of a
//! scheduled downgrade, and the confirmation that dates a pending change — across both plan
//! families, four tiers, both directions a resource change can take and the kind, number and
//! order of the resources it names. Each row ends by spending the tag on a DIFFERENT mutator,
//! so what is asserted is the record's version and not one operation's reading of it.
//!
//! No row waits: the instant a transition was owed at is WRITTEN into the past, so nothing
//! here depends on how fast the host runs. What the service does with that instant is still
//! the service's — every transition below is materialised by the handler.
//!
//! The HTTP harness, the resource-ARN forms, the `CreateSubscription` body naming them and
//! the writers that place a pending change's instants are the sibling suites' own, so this
//! file adds no second copy of any of them.

use std::sync::Arc;

use serde_json::{json, Value};

use service_com_amazonaws_pricingplanmanager_awspricingplanmanager::state::{
    parse_date_time, ComAmazonawsPricingplanmanagerAwspricingplanmanagerState as ServiceState,
};

use super::scheduled_change_confirmation::{make_confirmation_due, pending_change};
use super::subscription_lifecycle::{
    create_body_naming, distribution, hosted_zone, key_value_store, move_change_instants, web_acl,
};
use super::subscription_wire_form::{call, create, revision_of, router_on, summary_for};

/// An instant well in the past, written where a transition's due instant was, so the clock
/// already owes it by the time the next call runs. All that matters is that it precedes now.
const ALREADY_PASSED_SECONDS: i64 = 1_600_000_000;

/// An instant well past the end of this test, written where a pending change's effective
/// instant was so the change is still the caller's to cancel whenever the row's last call
/// runs (`CancelSubscriptionChange` refuses a change inside its processing window).
const WELL_PAST_THE_TEST: &str = "2099-01-01T00:00:00Z";

/// The status a subscription reports while a change to its resources is being applied:
/// "`SYNC_IN_PROGRESS` — A change is being applied to the subscription"
/// (`smithy_query(query="doc", shape="Subscription", member="status")`).
const SYNC_IN_PROGRESS: &str = "SYNC_IN_PROGRESS";

/// The status it reports once that change has taken effect.
const ACTIVE: &str = "ACTIVE";

/// The caller's write that leaves the clock something to materialise.
enum Starter {
    /// `DisassociateResourcesFromSubscription`, taking these resources off the covered set —
    /// a change applied asynchronously, so the record is left reporting it as being applied.
    Remove(&'static [&'static str]),
    /// `AssociateResourcesToSubscription`, putting these on it; applied the same way.
    Add(&'static [&'static str]),
    /// `UpdateSubscription` to a LOWER tier, which "remains unchanged until the end of the
    /// billing cycle", so the call attaches a pending downgrade instead of applying one.
    ScheduleDowngrade(&'static str),
}

impl Starter {
    /// The operation this write drives.
    fn operation(&self) -> &'static str {
        match self {
            Self::Remove(_) => "DisassociateResourcesFromSubscription",
            Self::Add(_) => "AssociateResourcesToSubscription",
            Self::ScheduleDowngrade(_) => "UpdateSubscription",
        }
    }

    /// The body it sends for the subscription `arn` names.
    fn body(&self, arn: &str) -> Value {
        match self {
            Self::Remove(named) | Self::Add(named) => {
                json!({"arn": arn, "resourceArns": resources(named)})
            }
            Self::ScheduleDowngrade(tier) => json!({"arn": arn, "planTier": tier}),
        }
    }

    /// The status the answer to it reports.
    fn answered_status(&self) -> &'static str {
        match self {
            Self::Remove(_) | Self::Add(_) => SYNC_IN_PROGRESS,
            // A scheduled change leaves the subscription in service until it takes effect.
            Self::ScheduleDowngrade(_) => ACTIVE,
        }
    }
}

/// The transition the clock owes the record once the row has written its due instant into
/// the past, and what materialising it must leave behind.
enum Due {
    /// A resource change has finished being applied: the subscription reports `ACTIVE`
    /// again.
    SyncCompletion,
    /// A pending downgrade has taken effect: the record reports the tier it moved to and
    /// carries no pending change any more.
    Downgrade,
    /// A pending change has been confirmed, which is what DATES it: `effectiveDate` "is
    /// populated after the change is confirmed by the billing system". The change itself is
    /// still pending.
    Confirmation,
}

/// The mutator the row spends the tag the starter published on, once the transition has been
/// materialised by a read.
enum FollowUp {
    /// `UpdateSubscription` to a HIGHER tier, which "takes effect immediately".
    Upgrade(&'static str),
    /// `CancelSubscription`, which schedules the termination.
    Cancel,
    /// `CancelSubscriptionChange`, which drops the change still pending.
    DropPendingChange,
    /// `AssociateResourcesToSubscription`, naming resources that join the covered set.
    AddMore(&'static [&'static str]),
}

impl FollowUp {
    /// The operation it drives.
    fn operation(&self) -> &'static str {
        match self {
            Self::Upgrade(_) => "UpdateSubscription",
            Self::Cancel => "CancelSubscription",
            Self::DropPendingChange => "CancelSubscriptionChange",
            Self::AddMore(_) => "AssociateResourcesToSubscription",
        }
    }

    /// The body it sends for the subscription `arn` names.
    fn body(&self, arn: &str) -> Value {
        match self {
            Self::Upgrade(tier) => json!({"arn": arn, "planTier": tier}),
            Self::Cancel | Self::DropPendingChange => json!({"arn": arn}),
            Self::AddMore(named) => json!({"arn": arn, "resourceArns": resources(named)}),
        }
    }
}

/// One row: the subscription to create, the write that leaves something owed, which
/// transition the clock then owes, and the mutator the published tag is spent on.
struct Row {
    case: &'static str,
    family: &'static str,
    tier: &'static str,
    /// The resources the subscription is created over, by the names [`resource`] gives the
    /// ARNs the owning services mint.
    held: &'static [&'static str],
    starter: Starter,
    due: Due,
    follow_up: FollowUp,
}

/// The ARN a resource name stands for. Every row gets a store of its own and a resource is
/// covered by at most one subscription, so the rows may share these names.
fn resource(name: &str) -> String {
    match name {
        "distribution" => distribution("E1CLOCKOWED"),
        "web-acl" => web_acl("acl-clock-owed"),
        "zone" => hosted_zone("Z1CLOCKOWED"),
        "other-zone" => hosted_zone("Z2CLOCKOWED"),
        "third-zone" => hosted_zone("Z3CLOCKOWED"),
        "joining-zone" => hosted_zone("Z4CLOCKOWED"),
        "kvs" => key_value_store("kvs-clock-owed"),
        other => panic!("the rows name no resource {other:?}"),
    }
}

/// The ARNs `names` names, in the order given.
fn resources(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| resource(name)).collect()
}

/// The rows: every transition this service owes the clock, over both plan families, four
/// tiers, both writers that start a resource change, both directions such a change can take,
/// and resource sets differing in kind, number and the order the change names them in.
const ROWS: &[Row] = &[
    Row {
        case: "a hosted zone removed from a CloudFront subscription has finished applying",
        family: "CloudFront",
        tier: "PRO",
        held: &["distribution", "web-acl", "zone"],
        starter: Starter::Remove(&["zone"]),
        due: Due::SyncCompletion,
        follow_up: FollowUp::Upgrade("BUSINESS"),
    },
    Row {
        case: "two resources added to a CloudFront subscription have finished applying",
        family: "CloudFront",
        tier: "BUSINESS",
        held: &["distribution", "web-acl"],
        starter: Starter::Add(&["kvs", "zone"]),
        due: Due::SyncCompletion,
        follow_up: FollowUp::Cancel,
    },
    Row {
        // Two at once, named in the reverse of their stored order, on the family whose plan
        // documents no required composition.
        case: "two hosted zones removed from a free Route53 subscription have finished \
               applying",
        family: "Route53",
        tier: "FREE",
        held: &["zone", "other-zone", "third-zone"],
        starter: Starter::Remove(&["third-zone", "zone"]),
        due: Due::SyncCompletion,
        follow_up: FollowUp::AddMore(&["joining-zone"]),
    },
    Row {
        case: "a scheduled downgrade to the bottom of the ladder has taken effect",
        family: "CloudFront",
        tier: "PREMIUM",
        held: &["distribution", "web-acl"],
        starter: Starter::ScheduleDowngrade("FREE"),
        due: Due::Downgrade,
        follow_up: FollowUp::Upgrade("PRO"),
    },
    Row {
        case: "a scheduled downgrade of another family has taken effect",
        family: "Route53",
        tier: "BUSINESS",
        held: &["zone", "other-zone"],
        starter: Starter::ScheduleDowngrade("PRO"),
        due: Due::Downgrade,
        follow_up: FollowUp::Upgrade("PREMIUM"),
    },
    Row {
        // The transition that already followed the rule: dating a pending change.
        case: "a pending downgrade has been dated by its confirmation",
        family: "CloudFront",
        tier: "PREMIUM",
        held: &["distribution", "web-acl", "zone"],
        starter: Starter::ScheduleDowngrade("BUSINESS"),
        due: Due::Confirmation,
        follow_up: FollowUp::DropPendingChange,
    },
];

/// Write the instant the change `arn` is applying was due to have taken effect into the
/// past, so the clock owes its completion by the time the next call runs.
///
/// The record must already be applying one — that is what the row's starter left behind —
/// and only the due instant is written: materialising the completion is the handler's.
fn make_sync_completion_due(engine: &Arc<engine::InMemoryEngine>, arn: &str, case: &str) {
    let state = engine.state::<ServiceState>();
    let mut store = state.lock();
    let record = store
        .subscriptions
        .get_mut(arn)
        .unwrap_or_else(|| panic!("case {case:?}: the subscription is stored"));
    assert!(
        record.sync_completes_at.is_some(),
        "case {case:?}: a record applying a change carries the instant it is due, got status \
         {:?}",
        record.status
    );
    record.sync_completes_at = Some(aws_smithy_types::DateTime::from_secs(ALREADY_PASSED_SECONDS));
}

/// The date the pending change in `published` reports, when it carries one.
fn effective_date(published: &Value) -> Option<&Value> {
    pending_change(published)
        .map(|change| &change["effectiveDate"])
        .filter(|value| !value.is_null())
}

/// Whatever the clock owes a subscription, materialising it moves neither the published
/// concurrency token nor `updatedAt`: a read answers what the last write by a caller left,
/// twice over and on both reporting paths, and that write's tag is still the one the next
/// mutator is admitted under.
#[tokio::test]
async fn a_clock_owed_transition_moves_neither_the_entity_tag_nor_the_modification_time() {
    for row in ROWS {
        let case = row.case;
        // A store of its own per row, so rows naming the same resources are independent
        // accounts rather than one.
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(Arc::clone(&engine));

        let created = create(
            &router,
            create_body_naming(row.family, row.tier, &resources(row.held), Some("IMMEDIATE")),
        )
        .await;
        let arn = created.string("arn");

        // The last write a CALLER makes to the record: what it publishes is what every read
        // below must keep reporting.
        let operation = row.starter.operation();
        let started = call(
            &router,
            operation,
            row.starter.body(&arn),
            Some(&created.require_etag(case)),
        )
        .await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: {operation} must succeed, got {} {:?}",
            started.status, started.body
        );
        assert_eq!(
            started.string("status"),
            row.starter.answered_status(),
            "case {case:?}: expected {operation} to answer {}, got {:?}",
            row.starter.answered_status(),
            started.body
        );
        let token = started.require_etag(case);
        let written_at = started.body["updatedAt"].clone();

        // The clock reaches the instant the transition was owed at, with no call of any
        // caller's making it happen.
        match row.due {
            Due::SyncCompletion => make_sync_completion_due(&engine, &arn, case),
            Due::Downgrade => {
                move_change_instants(
                    &engine,
                    &arn,
                    aws_smithy_types::DateTime::from_secs(ALREADY_PASSED_SECONDS),
                    case,
                );
            }
            Due::Confirmation => make_confirmation_due(&engine, &arn, case),
        }

        // A plain read materialises it — and reports the version and the modification time
        // the caller's write left, because no caller wrote the record for it.
        let settled = call(&router, "GetSubscription", json!({"arn": arn.clone()}), None).await;
        assert_eq!(
            settled.status, 200,
            "case {case:?}: GetSubscription must succeed, got {} {:?}",
            settled.status, settled.body
        );
        match row.due {
            Due::SyncCompletion => assert_eq!(
                settled.string("status"),
                ACTIVE,
                "case {case:?}: a resource change that is due must have taken effect, got {:?}",
                settled.body
            ),
            Due::Downgrade => {
                let Starter::ScheduleDowngrade(target) = row.starter else {
                    panic!("case {case:?}: only a scheduled downgrade can fall due");
                };
                assert_eq!(
                    settled.string("planTier"),
                    target,
                    "case {case:?}: a due downgrade must have moved the tier to {target}, got \
                     {:?}",
                    settled.body
                );
                assert!(
                    pending_change(&settled.body).is_none(),
                    "case {case:?}: a change that has taken effect is no longer pending, got \
                     {:?}",
                    settled.body
                );
            }
            Due::Confirmation => assert!(
                effective_date(&settled.body).is_some(),
                "case {case:?}: a confirmed change reports the instant it takes effect, got {:?}",
                settled.body
            ),
        }
        assert_eq!(
            settled.require_etag(case),
            token,
            "case {case:?}: no caller wrote the record, so the tag {operation} published must \
             stand, got {:?}",
            settled.etag
        );
        assert_eq!(
            settled.body["updatedAt"], written_at,
            "case {case:?}: no caller wrote the record, so updatedAt must still name the \
             instant {operation} was dated by ({written_at:?}), got {:?}",
            settled.body["updatedAt"]
        );

        // And a second read answers exactly that again, on both reporting paths: a read
        // never changes what a later caller sees.
        let again = call(&router, "GetSubscription", json!({"arn": arn.clone()}), None).await;
        assert_eq!(
            again.require_etag(case),
            token,
            "case {case:?}: two reads of a record nobody has written answer the same tag, got \
             {:?}",
            again.etag
        );
        assert_eq!(
            again.body, settled.body,
            "case {case:?}: two reads of a record nobody has written answer the same \
             subscription, got {:?} then {:?}",
            settled.body, again.body
        );
        let summary = summary_for(&router, &arn).await;
        assert_eq!(
            summary["eTag"].as_str(),
            Some(token.as_str()),
            "case {case:?}: the summary's eTag is the same token the read reports, got \
             {summary:?}"
        );
        assert_eq!(
            summary["updatedAt"], written_at,
            "case {case:?}: the summary names the instant the read reports, got {summary:?}"
        );

        // Which is what the rule buys the caller: the tag the last write handed it is still
        // the record's current version, so the mutator it is spent on is admitted — and that
        // write, unlike anything the clock did, is the one that moves the token on.
        if matches!(row.follow_up, FollowUp::DropPendingChange) {
            // Well clear of the processing window a change inside which can no longer be
            // cancelled; written rather than waited for, and after every assertion above.
            move_change_instants(
                &engine,
                &arn,
                parse_date_time(WELL_PAST_THE_TEST)
                    .expect("the instant is a representable date-time"),
                case,
            );
        }
        let spender = row.follow_up.operation();
        let accepted = call(&router, spender, row.follow_up.body(&arn), Some(&token)).await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: {spender} under the tag {operation} published must be admitted, \
             got {} {:?}",
            accepted.status, accepted.body
        );
        assert_eq!(
            revision_of(case, &accepted.require_etag(case)),
            revision_of(case, &token) + 1,
            "case {case:?}: {spender} is a caller's write, so it must advance the revision by \
             one from {token:?}"
        );
    }
}
