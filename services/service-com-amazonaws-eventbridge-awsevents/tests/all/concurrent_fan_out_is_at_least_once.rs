// SPDX-License-Identifier: CC0-1.0

//! One custom bus fanned out to four matcher families while several publishers
//! are in flight AT ONCE: every rule's queue target is handed every event its own
//! `EventPattern` selects, however the requests that carried them interleaved.
//!
//! The RULE asserted here: **a published event is delivered to the queue target of
//! every ENABLED rule of its bus whose `EventPattern` selects it, at least once and
//! in no guaranteed order, by the `PutEvents` request that accepted that entry — so
//! over one workload carried by several CONCURRENT requests on one bus each matcher
//! family's queue holds every id its own predicate selects (a duplicate is legal, a
//! drop is not), nothing its predicate rejects, and the complementary
//! `prefix`/`anything-but` pair partitions the match-everything rule's slice
//! exactly; every entry of every request in flight is answered with an `EventId` of
//! its own.**
//!
//! Why this axis is worth its own suite. The sibling suites of this crate publish
//! one request at a time: `tests/all/bulk_fan_out.rs` reads the SETS the four
//! families receive over a thousand-event workload published in sequence,
//! `tests/all/fan_out_warm_up_barrier.rs` reads what ONE two-entry request confirms,
//! and `tests/all/bulk_profile.rs` is about what one queue receives when a single
//! request hands it more messages than one batched send carries. None of them can
//! see a fan-out whose requests OVERLAP — the shape a client publishing from a pool
//! of workers onto a shared bus has — where one request's routing, its per-queue
//! grouping and its batched sends run interleaved with another's. An emulator that
//! grouped a queue's messages per PROCESS rather than per request, or that let one
//! in-flight request's fan-out decide another's, satisfies every sibling above and
//! fails here.
//!
//! The rows are the four matcher families the workload is partitioned by — `prefix`
//! on a detail string, a `numeric` range on a detail number, a plain value list over
//! `detail-type`, and `anything-but` on that same detail string — which differ in
//! the FORM of the matcher and in the share of the workload each selects (one tenant
//! in [`TENANTS`], the upper half, all of it, and the complement of the first). The
//! verdict of every row is read off the SET of ids its queue handed over and the
//! COUNT of messages it handed over, which no permutation of the deliveries changes:
//! nothing here asserts an order, and nothing asserts how long anything took.
//!
//! How many publishers are in flight is not the rule — it is what makes the
//! interleaving observable — so the count below is the smallest that puts several
//! requests of each matcher family in flight together.
//!
//! The harness is the crate's shared one (`tests/all/target_dispatch.rs`); the queue
//! policy, the rule wiring and the drain are `tests/all/bulk_fan_out.rs`'s, so this
//! suite and that one cannot disagree about the topology they drive.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::bulk_fan_out::{given_rule, granting_the_rules_of, handed_over};
use crate::target_dispatch::{
    emulator, events, given_queue_with_policy, Emulator, DETAIL_TYPE, SOURCE,
};

/// How many events the workload publishes, and how many entries one request carries:
/// `Entries` is modelled `@length` max 10 ("you can batch multiple event entries into
/// one request"), so the workload is [`EVENTS`] / [`BATCH`] requests.
const EVENTS: usize = 240;
const BATCH: usize = 10;

/// How many publishers carry the workload at once. Each takes every
/// [`PUBLISHERS`]-th request, so the requests of different publishers are in flight
/// together and each matcher family is reached by several of them.
const PUBLISHERS: usize = 6;

/// How many distinct tenants the workload cycles through, so the `prefix` rule
/// selects one in [`TENANTS`] of the events and the complementary `anything-but`
/// rule the rest.
const TENANTS: usize = 20;

/// The entry at `index` of the workload: the tenant the affix matchers compare, the
/// number the `numeric` range compares, and the id a drained message is recognised
/// by.
fn entry(bus: &str, index: usize) -> Value {
    json!({
        "Source": SOURCE,
        "DetailType": DETAIL_TYPE,
        "EventBusName": bus,
        "Detail": json!({
            "tenant": format!("t-{:03}", index % TENANTS),
            "n": index,
            "id": index,
        })
        .to_string(),
    })
}

/// The requests of ONE publisher: every [`PUBLISHERS`]-th request of the workload,
/// each answered `FailedEntryCount` 0 with one `EventId` per entry. Answers the ids
/// it was given, so the caller can read whether any two entries of the whole workload
/// were given the same one.
async fn published(emulator: &Emulator, bus: &str, worker: usize) -> Vec<String> {
    let mut minted = Vec::new();
    for chunk in (0..EVENTS / BATCH).filter(|chunk| chunk % PUBLISHERS == worker) {
        let entries: Vec<Value> = (0..BATCH)
            .map(|offset| entry(bus, chunk * BATCH + offset))
            .collect();
        let (status, body) = events(emulator, "PutEvents", &json!({ "Entries": entries })).await;
        assert_eq!(
            status, 200,
            "case request {chunk}: PutEvents answered {status}, expected 200: {body}"
        );
        assert_eq!(
            body["FailedEntryCount"],
            json!(0),
            "case request {chunk}: expected no failed entry, got {body}"
        );
        let accepted = body["Entries"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            accepted.len(),
            BATCH,
            "case request {chunk}: expected one answered entry per published entry, got {body}"
        );
        for answered in accepted {
            let id = answered["EventId"]
                .as_str()
                .filter(|id| !id.is_empty())
                .unwrap_or_else(|| {
                    panic!("case request {chunk}: an accepted entry carries no EventId: {answered}")
                })
                .to_string();
            minted.push(id);
        }
    }
    minted
}

/// RULE: concurrent publications onto one bus each reach the queue target of every
/// rule whose pattern selects them, at least once and with nothing foreign, and the
/// complementary pair still partitions the match-everything rule's slice.
#[tokio::test]
async fn concurrent_publications_reach_every_matching_rules_queue_at_least_once() {
    let emulator = emulator();
    let bus = "concurrent-fan-out-bus";
    let (status, body) = events(&emulator, "CreateEventBus", &json!({ "Name": bus })).await;
    assert_eq!(
        status, 200,
        "case \"the bus\": CreateEventBus answered {status}, expected 200: {body}"
    );

    // Each row: the rule, the pattern it selects events with, and which published
    // index that pattern selects. Sources: the EventBridge event-pattern reference
    // for `prefix`, `numeric` and `anything-but`, and a member's plain value list for
    // `detail-type`.
    type Row = (&'static str, Value, fn(usize) -> bool);
    /// One rule's subscriber: its queue, and the predicate deciding what must be on
    /// it.
    type Subscriber = (&'static str, String, fn(usize) -> bool);
    let rows: [Row; 4] = [
        (
            "prefix",
            json!({"source": [SOURCE], "detail": {"tenant": [{"prefix": "t-000"}]}}),
            |index| index % TENANTS == 0,
        ),
        (
            "numeric",
            json!({"source": [SOURCE], "detail": {"n": [{"numeric": [">=", EVENTS / 2]}]}}),
            |index| index >= EVENTS / 2,
        ),
        (
            "everything",
            json!({"source": [SOURCE], "detail-type": [DETAIL_TYPE]}),
            |_| true,
        ),
        (
            "anything-but",
            json!({"source": [SOURCE], "detail": {"tenant": [{"anything-but": ["t-000"]}]}}),
            |index| index % TENANTS != 0,
        ),
    ];

    let granting = granting_the_rules_of(bus);
    let mut subscribers: Vec<Subscriber> = Vec::new();
    for (rule, pattern, selects) in &rows {
        let (url, arn) =
            given_queue_with_policy(&emulator, &format!("concurrent-{rule}"), Some(&granting))
                .await;
        given_rule(&emulator, bus, rule, pattern, &arn).await;
        subscribers.push((rule, url, *selects));
    }

    // The workload, carried by [`PUBLISHERS`] publishers whose requests are in flight
    // together: each awaits the emulator, so one publisher's fan-out runs while the
    // others' do.
    let (first, second, third, fourth, fifth, sixth) = tokio::join!(
        published(&emulator, bus, 0),
        published(&emulator, bus, 1),
        published(&emulator, bus, 2),
        published(&emulator, bus, 3),
        published(&emulator, bus, 4),
        published(&emulator, bus, 5),
    );
    let mut minted: BTreeSet<String> = BTreeSet::new();
    let mut answered = 0usize;
    for ids in [first, second, third, fourth, fifth, sixth] {
        answered += ids.len();
        for id in ids {
            assert!(
                minted.insert(id.clone()),
                "case \"the workload\": the EventId {id} was minted for another entry too"
            );
        }
    }
    assert_eq!(
        answered, EVENTS,
        "case \"the workload\": expected one answered entry per published entry, got {answered}"
    );

    // What each subscriber's queue was handed, read off the queue itself. The drain
    // counts the MESSAGES as well as the ids, so a dropped delivery is told from a
    // delivery made more than once.
    let mut received: BTreeMap<&str, BTreeSet<i64>> = BTreeMap::new();
    for (rule, url, selects) in &subscribers {
        let (ids, messages) = handed_over(&emulator, rule, url).await;
        let expected: BTreeSet<i64> = (0..EVENTS)
            .filter(|index| selects(*index))
            .map(|index| i64::try_from(index).unwrap_or_default())
            .collect();
        let missing: Vec<i64> = expected.difference(&ids).copied().collect();
        let foreign: Vec<i64> = ids.difference(&expected).copied().collect();
        assert!(
            missing.is_empty(),
            "case {rule:?}: expected every one of the {} ids this pattern selects to have been \
             delivered, {} are missing: {missing:?}",
            expected.len(),
            missing.len()
        );
        assert!(
            foreign.is_empty(),
            "case {rule:?}: expected no event this pattern rejects on this queue, got {foreign:?}"
        );
        // At-least-once: a duplicate is legal, a drop is not — so the queue hands
        // over no fewer messages than the events its pattern selects.
        assert!(
            messages >= expected.len(),
            "case {rule:?}: expected at least the {} events this pattern selects to have been \
             handed over, got {messages} messages",
            expected.len()
        );
        received.insert(rule, ids);
    }

    // The complementary pair: over the same interleaved workload the `prefix` and
    // `anything-but` slices share no event and together are exactly what the
    // match-everything rule received.
    let slice = |name: &str| -> BTreeSet<i64> {
        received
            .get(name)
            .cloned()
            .unwrap_or_else(|| panic!("case {name:?}: the suite drained a queue for this rule"))
    };
    let (prefix, anything_but, everything) =
        (slice("prefix"), slice("anything-but"), slice("everything"));
    assert!(
        prefix.is_disjoint(&anything_but),
        "case \"the complementary pair\": expected the two slices to share no event, they share \
         {:?}",
        prefix.intersection(&anything_but).collect::<Vec<_>>()
    );
    let together: BTreeSet<i64> = prefix.union(&anything_but).copied().collect();
    assert_eq!(
        together, everything,
        "case \"the complementary pair\": expected the two slices together to cover exactly the \
         {} ids the match-everything rule received, got {}",
        everything.len(),
        together.len()
    );
}
