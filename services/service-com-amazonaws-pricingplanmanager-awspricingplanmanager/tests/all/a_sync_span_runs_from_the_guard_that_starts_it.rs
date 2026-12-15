// SPDX-License-Identifier: CC0-1.0

//! The span a resource change is applied over runs from the instant INSIDE the guard that
//! started it.
//!
//! RULE: a write that starts a change to a subscription's resources derives both the instant
//! it stamps on the record and the instant that change is due to have taken effect from ONE
//! clock read, taken inside the store guard the write lands in — so the change is owed its
//! whole span from the state the write landed in, and the transient status the answer
//! publishes is still ahead of the clock when the call returns, however long the call waited
//! for that store. A span measured from an instant read before the guard is shorter than the
//! span by however long the wait was, and once the wait is as long as the span the status the
//! answer reports is already over before it is published.
//!
//! The sibling suites `a_write_is_dated_inside_its_own_guard` and
//! `every_mutator_is_dated_inside_its_own_guard` pin the instant a write is DATED by. This
//! suite pins what that instant is also measured FROM: the completion the record carries
//! while it reports the change being applied.
//!
//! Observable without a wall-clock assertion: a writer cannot store anything until it holds
//! the store guard, so a caller that HOLDS that guard while the call runs — and lets the
//! clock move on before releasing it — fixes an instant that precedes every instant the write
//! may read. A completion stored less than a whole span past that instant was measured from a
//! clock read the call had already left behind.
//!
//! The rows differ along what the rule generalises over: which of the two writers that start
//! such a change runs, whether the change takes resources off the set or puts them on, the
//! plan family, the plan tier, the approval mode, and the number, kinds and order of the
//! resources the change names.

use std::sync::Arc;

use serde_json::{json, Value};

use service_com_amazonaws_pricingplanmanager_awspricingplanmanager::state::{
    ComAmazonawsPricingplanmanagerAwspricingplanmanagerState as ServiceState, SYNC_SPAN_MILLIS,
};

// The held-guard driver is the suite that states the dating rule, the resource-ARN forms the
// owning services mint and the `CreateSubscription` body naming them exactly are
// `subscription_lifecycle`'s, and the HTTP harness and the reader of a published instant are
// `subscription_wire_form`'s — the ONE harness of this crate's integration tests — so this
// suite adds no second copy of any of them.
use super::a_write_is_dated_inside_its_own_guard::write_while_the_store_is_held;
use super::subscription_lifecycle::{
    create_body_naming, distribution, hosted_zone, key_value_store, web_acl,
};
use super::subscription_wire_form::{call, create, date_time_millis, router_on};

/// The two plan families this service offers plans for.
const CLOUDFRONT: &str = "CloudFront";
const ROUTE_53: &str = "Route53";

/// The status a subscription reports while a change to its resources is being applied:
/// "`SYNC_IN_PROGRESS` — A change is being applied to the subscription"
/// (`smithy_query(query="doc",shape="Subscription",member="status")`).
const SYNC_IN_PROGRESS: &str = "SYNC_IN_PROGRESS";

/// The change a row's guarded call starts: the two operations of this service that move a
/// subscription's resource set and so start a change the clock has to apply.
enum Change {
    /// `DisassociateResourcesFromSubscription`, taking these resources off the stored set.
    Remove(Vec<String>),
    /// `AssociateResourcesToSubscription`, putting these resources on it.
    Add(Vec<String>),
}

impl Change {
    /// The operation the guarded call drives.
    fn operation(&self) -> &'static str {
        match self {
            Self::Remove(_) => "DisassociateResourcesFromSubscription",
            Self::Add(_) => "AssociateResourcesToSubscription",
        }
    }

    /// The body that call sends for the subscription `arn` names.
    fn body(&self, arn: &str) -> Value {
        let named = match self {
            Self::Remove(named) => named,
            Self::Add(named) => named,
        };
        json!({"arn": arn, "resourceArns": named})
    }

    /// The resources the subscription covers once this change has been applied, in stored
    /// order: a removal drops the named ones, an addition appends them.
    fn covered_after(&self, held: &[String]) -> Vec<String> {
        match self {
            Self::Remove(named) => held
                .iter()
                .filter(|resource| !named.contains(resource))
                .cloned()
                .collect(),
            Self::Add(named) => held.iter().chain(named.iter()).cloned().collect(),
        }
    }
}

/// One row: the subject the change is addressed at, and the change.
struct Row {
    case: &'static str,
    family: &'static str,
    tier: &'static str,
    /// The approval mode the subject is created under; `None` leaves the member off the
    /// request entirely.
    approval: Option<&'static str>,
    /// The resources the subject covers when the guarded call runs.
    resources: Vec<String>,
    change: Change,
}

/// The rows: both writers that start a change to a subscription's resources, over both plan
/// families, across tiers, approval modes and resource sets.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a hosted zone taken off a premium CloudFront subscription",
            family: CLOUDFRONT,
            tier: "PREMIUM",
            approval: Some("IMMEDIATE"),
            resources: vec![
                distribution("E1SYNCSPAN"),
                web_acl("acl-sync-span-1"),
                hosted_zone("Z1SYNCSPAN"),
            ],
            change: Change::Remove(vec![hosted_zone("Z1SYNCSPAN")]),
        },
        Row {
            // Two at once, named in the reverse of their stored order, on the family whose
            // plan documents no required composition.
            case: "two hosted zones taken off a free Route53 subscription in reverse order",
            family: ROUTE_53,
            tier: "FREE",
            approval: None,
            resources: vec![
                hosted_zone("Z2SYNCSPAN"),
                hosted_zone("Z3SYNCSPAN"),
                hosted_zone("Z4SYNCSPAN"),
            ],
            change: Change::Remove(vec![hosted_zone("Z4SYNCSPAN"), hosted_zone("Z2SYNCSPAN")]),
        },
        Row {
            // A KeyValueStore among them: a resource only a paid tier covers, so the row is
            // on one.
            case: "a key-value store taken off a business CloudFront subscription",
            family: CLOUDFRONT,
            tier: "BUSINESS",
            approval: Some("IMMEDIATE"),
            resources: vec![
                distribution("E5SYNCSPAN"),
                web_acl("acl-sync-span-5"),
                key_value_store("kvs-sync-span-5"),
            ],
            change: Change::Remove(vec![key_value_store("kvs-sync-span-5")]),
        },
        Row {
            case: "a hosted zone added to a CloudFront subscription",
            family: CLOUDFRONT,
            tier: "PRO",
            approval: Some("IMMEDIATE"),
            resources: vec![distribution("E6SYNCSPAN"), web_acl("acl-sync-span-6")],
            change: Change::Add(vec![hosted_zone("Z6SYNCSPAN")]),
        },
        Row {
            case: "two hosted zones added to a free Route53 subscription",
            family: ROUTE_53,
            tier: "FREE",
            approval: None,
            resources: vec![hosted_zone("Z7SYNCSPAN")],
            change: Change::Add(vec![hosted_zone("Z8SYNCSPAN"), hosted_zone("Z9SYNCSPAN")]),
        },
    ]
}

/// The resources `body` reports as covered.
fn covered_in(case: &str, body: &Value) -> Vec<String> {
    body["resourceArns"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: resourceArns is a required list, got {body:?}"))
        .iter()
        .map(|value| {
            value
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a resource ARN is a string, got {value}"))
                .to_string()
        })
        .collect()
}

/// The instant the store says the change pending on `arn` is due to have taken effect, in
/// epoch milliseconds — read from the state directly, because the status is what a caller
/// reads and the instant behind it is not on the wire.
///
/// Read without calling the service, so nothing between the write and this read can
/// materialise the transition the instant is owed at.
fn sync_completion_millis(engine: &Arc<engine::InMemoryEngine>, arn: &str, case: &str) -> i64 {
    let state = engine.state::<ServiceState>();
    let store = state.lock();
    let record = store
        .subscriptions
        .get(arn)
        .unwrap_or_else(|| panic!("case {case:?}: the subscription is stored"));
    record
        .sync_completes_at
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: a record applying a change carries the instant it is due, got \
                 status {:?}",
                record.status
            )
        })
        .to_millis()
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the completion instant must be representable: {error}")
        })
}

/// Whichever writer starts the change, the completion it stores is a whole span past the
/// instant it dated the record by, and that instant was read inside the guard the write
/// landed in — so the completion is at least a whole span past the last instant observed
/// while the store was still somebody else's, and the change is still being applied when the
/// call answers.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_change_is_owed_its_whole_span_from_the_guard_that_started_it() {
    for row in rows() {
        let case = row.case;
        // An account of its own per row: a resource is covered by at most one subscription.
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let router = Arc::new(router_on(Arc::clone(&engine)));

        // The subscription the change is addressed at, created the ordinary way: what this
        // row is about is the change the guarded call below starts.
        let created = create(
            &router,
            create_body_naming(row.family, row.tier, &row.resources, row.approval),
        )
        .await;
        let arn = created.string("arn");
        let if_match = created.require_etag(case);

        let operation = row.change.operation();
        let (answer, released_at) = write_while_the_store_is_held(
            &engine,
            &router,
            operation,
            row.change.body(&arn),
            Some(if_match),
            case,
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: {operation} must succeed, got {} {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.string("status"),
            SYNC_IN_PROGRESS,
            "case {case:?}: expected the answer to report the change being applied, got {:?}",
            answer.body
        );
        let expected_resources = row.change.covered_after(&row.resources);
        assert_eq!(
            covered_in(case, &answer.body),
            expected_resources,
            "case {case:?}: expected the subscription to cover {expected_resources:?}, got {:?}",
            answer.body["resourceArns"]
        );

        // The instant the write was dated by: inside the guard, so at or after the last
        // instant observed while the store was still held by this test.
        let updated_at = date_time_millis(case, "updatedAt", &answer.body["updatedAt"]);
        assert!(
            updated_at >= released_at,
            "case {case:?}: expected {operation} to be dated at or after {released_at} ms — the \
             last instant observed while the store was still held — got updatedAt {updated_at} ms"
        );

        // ...and the SAME instant is the one the change's span is measured from.
        let completes_at = sync_completion_millis(&engine, &arn, case);
        assert_eq!(
            completes_at - updated_at,
            SYNC_SPAN_MILLIS,
            "case {case:?}: expected the change to be due a whole span ({SYNC_SPAN_MILLIS} ms) \
             after the instant the write was dated by ({updated_at} ms), got {completes_at} ms"
        );
        // Which is what the rule buys the caller: the status the answer published is still
        // ahead of the clock the guard was given up at, by the whole span, however long the
        // call waited for that guard.
        assert!(
            completes_at >= released_at.saturating_add(SYNC_SPAN_MILLIS),
            "case {case:?}: expected the change to still be ahead of {released_at} ms by a whole \
             span ({SYNC_SPAN_MILLIS} ms) — so at or after \
             {} ms — got {completes_at} ms",
            released_at.saturating_add(SYNC_SPAN_MILLIS)
        );

        // The ROUND TRIP: a read reports the set the write stored, and the instants it
        // published. Applying the change is no caller's write, so the read's `updatedAt` is
        // the one the write published — what this asserts is that it is never earlier.
        let read = call(&router, "GetSubscription", json!({"arn": arn.clone()}), None).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetSubscription must answer the stored subscription, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            covered_in(case, &read.body),
            expected_resources,
            "case {case:?}: expected the stored subscription to cover {expected_resources:?}, \
             got {:?}",
            read.body["resourceArns"]
        );
        let read_updated = date_time_millis(case, "updatedAt", &read.body["updatedAt"]);
        assert!(
            read_updated >= updated_at,
            "case {case:?}: the stored updatedAt must be at or after the one the write published \
             ({updated_at} ms), got {read_updated} ms"
        );
    }
}
