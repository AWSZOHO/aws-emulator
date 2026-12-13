// SPDX-License-Identifier: CC0-1.0

//! What a RESUMED Amazon SQS event source mapping does with a backlog message that another
//! consumer is still holding IN FLIGHT.
//!
//! The RULE pinned here, one level above the pause itself: **`Enabled` gates Lambda's own
//! polling and nothing else ("when true, the event source mapping is active. When false, Lambda
//! pauses polling and invocation" — `CreateEventSourceMapping$Enabled`, which
//! `UpdateEventSourceMapping` carries too), so the mapping that reports `Enabled` again is just
//! another consumer of its queue and is handed exactly what that queue may hand over: a message
//! another consumer received meanwhile is hidden "from subsequent retrieve requests" for the
//! hold that receive asked for (`ReceiveMessageRequest$VisibilityTimeout`, the queue's own
//! `VisibilityTimeout` attribute when the request asks for none), so no pass made inside that
//! hold hands it to the function while the messages still waiting beside it are handed over
//! normally, and the first pass made past that hold hands it over exactly once and deletes
//! it.**
//!
//! Why this reading matters to a client: pausing a consumer leaves the queue to everything else
//! that reads it — a triage script, a second consumer, a client draining by hand — and those
//! reads take holds of their own. A resumed mapping that ignored them would hand a function a
//! record another consumer was still working on (a double delivery of exactly the message the
//! pause was meant to protect), and one that never looked again would strand it on the queue
//! for good.
//!
//! What this adds to the suites beside it, named so the delta is checkable:
//! [`crate::event_source_mapping_pause_and_resume_delivery`] pins the withhold and the
//! resumption over HOW the mapping came to be paused;
//! [`crate::event_source_mapping_backlog_across_pause_cycles`] drives repeated pause cycles over
//! a backlog larger than one batch; and
//! [`crate::paused_mapping_source_is_its_other_consumers`] has another consumer READ the paused
//! mapping's queue — but only with a receive that asks for no hold at all, or one that deletes
//! what it took, so in none of them is a backlog message IN FLIGHT with somebody else when the
//! gate opens again. That is the one state pinned here.
//!
//! The rows differ along what the rule generalises over: where the hold comes from (the
//! receive's own `VisibilityTimeout` member, and the queue's `VisibilityTimeout` attribute when
//! the receive states none), how much of the backlog is in flight and how much is still waiting
//! beside it (all of it, one of three, two of four), and how many records one batch may hold.
//!
//! Nothing here waits on the clock. The passes are this suite's own
//! ([`crate::event_source_mappings::DrivenPolling`]), so the absence leg is the statement "the
//! passes made inside the hold took nothing of it" rather than a span of waiting, and the pass
//! that finds the message again is made AT an instant past the hold the queue itself recorded
//! ([`crate::event_source_mappings::held_until`]) instead of the suite sitting out a hold.

use std::collections::BTreeMap;
use std::time::{Duration, Instant, SystemTime};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mapping_pause_and_resume_delivery::set_enabled;
use crate::event_source_mappings::{
    call_sqs, create_queue, create_running_function, driven_router_with_queues,
    given_enabled_mapping, held_until, queue_message_counts, send_message, taken_bodies,
    DrivenPolling, FORWARDING_HANDLER, LOOK_AGAIN, RESULTS_QUEUE_URL,
};

/// The mapped function's own `Timeout`: Lambda takes a queue mapping only while the queue hides
/// a message for at least as long as the function may run, so every row's queue outlasts this.
const FUNCTION_TIMEOUT: i64 = 10;

/// How many passes are made while the mapping reports `Disabled`, and how many are made while
/// the other consumer's hold still stands: more than the one that would have taken the message
/// had either gate leaked at all.
const PASSES_PER_LEG: usize = 3;

/// How many passes beyond one per waiting message the resumption leg may make before the
/// messages that are NOT in flight have to have been handed over: a bound in PASSES, not in
/// time, so a row fails only when a pass that should have taken a batch took none.
const SPARE_PASSES: usize = 2;

/// How far past the hold the queue recorded the pass that finds the message again is made: any
/// instant past it is the same decision, so one second is enough.
const PAST_THE_HOLD: Duration = Duration::from_secs(1);

/// How long one queue read of this suite keeps looking for messages that are already on the
/// queue. Generous: the read is the other consumer's own, and a row fails only when the queue
/// never handed over what it holds.
const READ_BUDGET: Duration = Duration::from_secs(60);

/// One row: how long the other consumer's hold is and where that length comes from, how much of
/// the backlog it holds, and how many records one batch may hold.
#[derive(Clone, Copy, Debug)]
struct Row {
    /// What this row's resources are named after, and what its failures name.
    label: &'static str,
    /// The source queue's `VisibilityTimeout` attribute, in seconds.
    queue_visibility: i64,
    /// The `VisibilityTimeout` the other consumer's receive asks for, in seconds, and `None`
    /// for a receive that asks for none and so takes the queue's own.
    look_hold: Option<i64>,
    /// "The maximum number of records in each batch that Lambda pulls from your stream or
    /// queue" (`CreateEventSourceMapping$BatchSize`).
    batch_size: i64,
    /// The bodies sent to the source queue while the mapping reports `Disabled`.
    backlog: &'static [&'static str],
    /// How many of them the other consumer receives — and does not delete — before the gate
    /// opens again.
    held: usize,
}

/// The rows: the whole backlog in flight under a hold the receive asked for, one of three under
/// the queue's own hold, and two of four under a hold the receive asked for.
const ROWS: [Row; 3] = [
    Row {
        label: "all-of-one-under-a-requested-hold",
        queue_visibility: 30,
        look_hold: Some(600),
        batch_size: 1,
        backlog: &["in-flight-only-message"],
        held: 1,
    },
    Row {
        label: "one-of-three-under-the-queues-own-hold",
        queue_visibility: 900,
        look_hold: None,
        batch_size: 10,
        backlog: &[
            "queue-hold-first",
            "queue-hold-second",
            "queue-hold-third",
        ],
        held: 1,
    },
    Row {
        label: "two-of-four-under-a-requested-hold",
        queue_visibility: 30,
        look_hold: Some(300),
        batch_size: 2,
        backlog: &[
            "requested-hold-first",
            "requested-hold-second",
            "requested-hold-third",
            "requested-hold-fourth",
        ],
        held: 2,
    },
];

/// `wanted` sorted, as the comparison both sides of an exactly-once assertion are made in.
fn sorted(wanted: &[String]) -> Vec<String> {
    let mut ordered = wanted.to_vec();
    ordered.sort();
    ordered
}

/// Bodies another consumer RECEIVES off the queue `url` addresses and does not delete: at most
/// `count` of them, asking for the hold `hold` names when it names one and for the queue's own
/// otherwise.
///
/// One read answers with "up to" the messages it asked for
/// (`ReceiveMessageRequest$MaxNumberOfMessages`: "Amazon SQS never returns more messages than
/// this value (however, fewer messages might be returned)"), so the reads are repeated until
/// that many have been handed over or the row's deadline passes.
async fn received_without_deleting(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    count: usize,
    hold: Option<i64>,
) -> Vec<String> {
    let deadline = Instant::now() + READ_BUDGET;
    let mut taken: Vec<String> = Vec::new();
    while taken.len() < count {
        let mut request = json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": count - taken.len(),
        });
        if let Some(hold) = hold {
            request["VisibilityTimeout"] = json!(hold);
        }
        let (status, answered) = call_sqs(router, "ReceiveMessage", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ReceiveMessage on the source queue to answer 200, got \
             {status} {answered}"
        );
        for message in answered["Messages"].as_array().cloned().unwrap_or_default() {
            taken.push(
                message["Body"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a message with no Body in {answered}")
                    })
                    .to_string(),
            );
        }
        assert!(
            taken.len() >= count || Instant::now() < deadline,
            "case {case:?}: expected the paused mapping's source queue to hand another consumer \
             {count} message(s), it handed over {taken:?}"
        );
        if taken.len() < count {
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }
    taken
}

/// Hold the instant the queue recorded for `body` to the receive that asked for it: a hold of
/// `hold` seconds taken by a receive made inside `window` hides the message until `hold` past
/// some instant of that window.
///
/// Read as a DECISION the queue recorded rather than as a span of wall clock, so the assertion
/// says the same thing however long the host then takes.
fn assert_held_for(
    case: &str,
    body: &str,
    recorded: &BTreeMap<String, Option<SystemTime>>,
    window: (SystemTime, SystemTime),
    hold: i64,
) {
    let held = Duration::from_secs(u64::try_from(hold).expect("a row holds for whole seconds"));
    let hidden = recorded
        .get(body)
        .copied()
        .flatten()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: a receive asking for a hold of {hold}s must hide {body:?} from \
                 the consumers after it, the queue hides it until {:?}",
                recorded.get(body)
            )
        });
    assert!(
        hidden >= window.0 + held && hidden <= window.1 + held,
        "case {case:?}: the hold on {body:?} must be the {hold}s the receive asked for, counted \
         from that receive, but the queue hides it until {hidden:?} and the receive was made \
         inside {window:?}"
    );
}

/// Make `passes` passes over the store's mappings and answer every body the handler forwarded
/// meanwhile, so a leg that forbids a delivery reads the whole of what those passes did.
async fn forwarded_over(
    driven: &mut DrivenPolling,
    router: &MultiServiceRouter,
    case: &str,
    results_url: &str,
    passes: usize,
) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..passes {
        driven.poll_once().await;
        seen.extend(taken_bodies(router, case, results_url).await);
    }
    seen
}

/// RULE: a mapping enabled again is handed exactly what its queue may hand over, so a backlog
/// message another consumer is still holding is handed to its function only once that hold has
/// lapsed, and then exactly once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_resumed_mapping_is_handed_a_held_backlog_message_only_once_its_hold_lapses() {
    for row in ROWS {
        let hold = row.look_hold.unwrap_or(row.queue_visibility);
        let case = format!(
            "{} message(s) of {} in flight for {hold}s ({}), under batches of {}",
            row.held,
            row.backlog.len(),
            if row.look_hold.is_some() {
                "the hold the receive asked for"
            } else {
                "the queue's own hold"
            },
            row.batch_size,
        );
        let case = case.as_str();
        let label = row.label;
        let (router, mut driven) = driven_router_with_queues();

        let (source_url, source_arn) = create_queue(
            &router,
            case,
            &format!("held-backlog-{label}-source"),
            &json!({ "VisibilityTimeout": row.queue_visibility.to_string() }),
        )
        .await;
        let (results_url, _results_arn) = create_queue(
            &router,
            case,
            &format!("held-backlog-{label}-results"),
            &json!({}),
        )
        .await;
        let function = format!("held-backlog-{label}-consumer");
        create_running_function(
            &router,
            case,
            &function,
            FORWARDING_HANDLER,
            FUNCTION_TIMEOUT,
            &json!({ RESULTS_QUEUE_URL: results_url }),
        )
        .await;
        let uuid = given_enabled_mapping(
            &router,
            case,
            &json!({
                "FunctionName": function,
                "EventSourceArn": source_arn,
                "BatchSize": row.batch_size,
                "Enabled": true,
            }),
        )
        .await;

        // The calibration, first: an absence measured against a pipeline that delivers nothing
        // proves nothing, so the row begins by seeing this mapping deliver.
        let calibration = format!("delivered-while-enabled-{label}");
        send_message(&router, case, &source_url, &calibration, None).await;
        driven.poll_once().await;
        let delivered = taken_bodies(&router, case, &results_url).await;
        assert_eq!(
            delivered,
            vec![calibration.clone()],
            "case {case:?}: the polling mapping must hand the handler exactly the message its \
             queue was sent, it forwarded {delivered:?}"
        );

        // Paused, and the backlog sent meanwhile is waiting on the queue.
        set_enabled(&router, case, &uuid, false).await;
        let backlog: Vec<String> = row.backlog.iter().map(|body| (*body).to_string()).collect();
        for body in &backlog {
            send_message(&router, case, &source_url, body, None).await;
        }
        let waiting = queue_message_counts(&router, case, &source_url).await;
        let all_waiting = (u32::try_from(backlog.len()).unwrap_or(u32::MAX), 0, 0);
        assert_eq!(
            waiting, all_waiting,
            "case {case:?}: a paused mapping takes nothing out of its queue, so every message \
             sent meanwhile must be waiting on it, got {waiting:?} as (visible, in flight, \
             delayed)"
        );

        // Another consumer receives part of that backlog and keeps it: the queue hides exactly
        // those messages, for exactly the hold that receive asked for.
        let opened = SystemTime::now();
        let in_flight =
            received_without_deleting(&router, case, &source_url, row.held, row.look_hold).await;
        let closed = SystemTime::now();
        assert_eq!(
            in_flight.len(),
            row.held,
            "case {case:?}: expected the other consumer to be handed {} message(s) of the \
             backlog, it was handed {in_flight:?}",
            row.held
        );
        let recorded = held_until(driven.engine(), &source_arn);
        for body in &in_flight {
            assert_held_for(case, body, &recorded, (opened, closed), hold);
        }
        let left: Vec<String> = backlog
            .iter()
            .filter(|body| !in_flight.contains(body))
            .cloned()
            .collect();
        for body in &left {
            let hidden = recorded.get(body).copied().flatten();
            assert!(
                hidden.is_none_or(|until| until <= closed),
                "case {case:?}: a receive hides only the messages it was handed, so {body:?} \
                 must not be hidden, but the queue hides it until {hidden:?}"
            );
        }

        // Still paused: the passes made now take nothing at all, held or waiting.
        let quiet = forwarded_over(&mut driven, &router, case, &results_url, PASSES_PER_LEG).await;
        assert!(
            quiet.is_empty(),
            "case {case:?}: a paused mapping invokes nothing, so the handler can forward \
             nothing, but it forwarded {quiet:?}"
        );

        // Enabled again: the mapping is handed what the queue may hand over — the messages
        // waiting beside the held one — and nothing of what is in flight with somebody else.
        set_enabled(&router, case, &uuid, true).await;
        let mut resumed: Vec<String> = Vec::new();
        for _ in 0..(left.len() + SPARE_PASSES) {
            if resumed.len() >= left.len() {
                break;
            }
            driven.poll_once().await;
            resumed.extend(taken_bodies(&router, case, &results_url).await);
        }
        assert_eq!(
            sorted(&resumed),
            sorted(&left),
            "case {case:?}: the mapping enabled again must be handed exactly the messages its \
             queue may hand over — not the {} in flight with another consumer — it forwarded \
             {resumed:?}",
            in_flight.len()
        );
        let more = forwarded_over(&mut driven, &router, case, &results_url, PASSES_PER_LEG).await;
        assert!(
            more.is_empty(),
            "case {case:?}: a message in flight with another consumer is hidden from the \
             mapping's passes too, but they forwarded {more:?}"
        );
        let held_counts = queue_message_counts(&router, case, &source_url).await;
        let only_in_flight = (0, u32::try_from(in_flight.len()).unwrap_or(u32::MAX), 0);
        assert_eq!(
            held_counts, only_in_flight,
            "case {case:?}: the queue must still report the held message(s) in flight and \
             nothing waiting, got {held_counts:?} as (visible, in flight, delayed)"
        );

        // And once the hold the queue recorded has lapsed, the first pass past it hands those
        // messages over, exactly once each, and the queue drains behind them.
        let lapsed = in_flight
            .iter()
            .filter_map(|body| recorded.get(body).copied().flatten())
            .max()
            .unwrap_or_else(|| panic!("case {case:?}: the held messages carry a recorded hold"))
            + PAST_THE_HOLD;
        let mut taken: Vec<String> = Vec::new();
        for _ in 0..(in_flight.len() + SPARE_PASSES) {
            if taken.len() >= in_flight.len() {
                break;
            }
            driven.poll_once_at(lapsed).await;
            taken.extend(taken_bodies(&router, case, &results_url).await);
        }
        assert_eq!(
            sorted(&taken),
            sorted(&in_flight),
            "case {case:?}: past the hold another consumer took, the mapping must be handed \
             those messages exactly once, it forwarded {taken:?}"
        );
        let drained = queue_message_counts(&router, case, &source_url).await;
        assert_eq!(
            drained,
            (0, 0, 0),
            "case {case:?}: a record the handler processed is deleted from its queue, so the \
             source must drain, got {drained:?} as (visible, in flight, delayed)"
        );
    }
}
