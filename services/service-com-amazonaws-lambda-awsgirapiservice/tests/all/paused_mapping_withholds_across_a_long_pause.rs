// SPDX-License-Identifier: CC0-1.0

//! What an Amazon SQS event source mapping does over the WHOLE LENGTH of a pause, rather than
//! over the instant just after it was paused.
//!
//! The RULE pinned here: **"when true, the event source mapping is active. When false, Lambda
//! pauses polling and invocation" (`CreateEventSourceMapping$Enabled`, which
//! `UpdateEventSourceMapping` carries too) — so a mapping reporting `Disabled` takes nothing out
//! of its source at ANY instant of that pause, however long it lasts and whenever in it a
//! message arrived: no pass made at any instant of the pause hands a record to the function,
//! every message sent meanwhile stays WAITING on the queue with the queue hiding none of them
//! (so no delivery is spent on it and no consumer holds it), and the same mapping enabled again
//! is handed exactly the backlog that accumulated, each message once, and drains it.**
//!
//! Why this reading matters to a client: a pause is held for as long as the work it was taken
//! for lasts — a deploy, an incident, a poison-message investigation — which is minutes or hours
//! and not the moment after the update. A gate that only held at that moment, or a poller that
//! made one more pass later in the pause, would consume messages the pause exists to protect:
//! each such pass is a delivery charged against the queue's own `RedrivePolicy`, so a long pause
//! would quietly move the backlog to a dead-letter queue instead of holding it.
//!
//! What this adds to the suites beside it, named so the delta is checkable:
//! [`crate::event_source_mapping_pause_and_resume_delivery`] pins the withhold and the
//! resumption over HOW the mapping came to be paused;
//! [`crate::paused_mapping_source_is_its_other_consumers`] and
//! [`crate::paused_mapping_backlog_held_in_flight`] over what ANOTHER consumer of the source does
//! meanwhile; and [`crate::event_source_mapping_backlog_across_pause_cycles`] over repeated
//! cycles. In every one of them the pause is a handful of passes made at the instant it began.
//! What is pinned only here is its LENGTH: passes made at instants spread across a pause that
//! outlasts the source queue's own `VisibilityTimeout` several times over, and arrivals spread
//! across it too.
//!
//! Nothing here waits on the clock. The passes are this suite's own
//! ([`crate::event_source_mappings::DrivenPolling`]), so a pause of an hour is an hour of
//! INSTANTS the passes are made at ([`crate::event_source_mappings::DrivenPolling::poll_once_at`])
//! and not an hour of waiting, and the absence leg is the statement "the passes made across the
//! pause took nothing" rather than a span of watching. Each row is measured against a pipeline
//! that delivers AT BOTH KINDS OF INSTANT: it opens with a delivery over a pass made at the wall
//! clock, and it closes with one over a pass made at an instant PAST the pause — so what the quiet
//! legs in between read is the gate itself and not something about the instant a pass is made at.

use std::time::{Duration, SystemTime};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mapping_pause_and_resume_delivery::set_enabled;
use crate::event_source_mappings::{
    create_queue, create_running_function, driven_router_with_queues, given_enabled_mapping,
    held_until, queue_message_counts, send_message, taken_bodies, DrivenPolling,
    FORWARDING_HANDLER, RESULTS_QUEUE_URL,
};

/// The mapped function's own `Timeout`, in seconds: Lambda takes a queue mapping only while the
/// queue hides a message for at least as long as the function may run, so every row's queue
/// outlasts this.
const FUNCTION_TIMEOUT: i64 = 10;

/// How many passes each leg that forbids a delivery makes beyond the arrivals it covers: more
/// than the one that would have taken a batch had the gate leaked at all.
const SPARE_PASSES: usize = 2;

/// How far past the end of the pause the closing positive control's pass is made: any instant past
/// it is the same decision, so one second is enough.
const PAST_THE_PAUSE: Duration = Duration::from_secs(1);

/// One row: how long the pause lasts, at which instants of it the passes are made (each with the
/// message that arrived before it), and how many records one batch may hold.
#[derive(Clone, Copy, Debug)]
struct Row {
    /// What this row's resources are named after, and what its failures name.
    label: &'static str,
    /// The source queue's `VisibilityTimeout` attribute, in seconds.
    queue_visibility: i64,
    /// How long the mapping stays paused, in seconds: the instant of the last pass made while it
    /// reports `Disabled`, counted from the pause.
    pause_seconds: u64,
    /// How far into the pause each backlog message's own pass is made, in seconds. One message is
    /// sent before each, so the arrivals are spread across the pause exactly as the passes are.
    arrivals_at: &'static [u64],
    /// "The maximum number of records in each batch that Lambda pulls from your stream or queue"
    /// (`CreateEventSourceMapping$BatchSize`).
    batch_size: i64,
}

/// The rows: a pause shorter than the queue's own hold, one several times longer than it, and one
/// of an hour over a queue whose hold is a minute — with one, three and three arrivals spread
/// across them, under batches of one, two and ten.
const ROWS: [Row; 3] = [
    Row {
        label: "inside-one-hold",
        queue_visibility: 30,
        pause_seconds: 10,
        arrivals_at: &[0],
        batch_size: 1,
    },
    Row {
        label: "past-six-holds",
        queue_visibility: 30,
        pause_seconds: 180,
        arrivals_at: &[0, 90, 179],
        batch_size: 2,
    },
    Row {
        label: "an-hour-of-holds",
        queue_visibility: 60,
        pause_seconds: 3_600,
        arrivals_at: &[0, 1_800, 3_599],
        batch_size: 10,
    },
];

/// `wanted` sorted, as the comparison both sides of an exactly-once assertion are made in.
fn sorted(bodies: &[String]) -> Vec<String> {
    let mut ordered = bodies.to_vec();
    ordered.sort();
    ordered
}

/// Make `passes` passes at `at` and answer every body the handler forwarded meanwhile, so a leg
/// that forbids a delivery reads the whole of what those passes did.
async fn forwarded_over(
    driven: &mut DrivenPolling,
    router: &MultiServiceRouter,
    case: &str,
    results_url: &str,
    at: SystemTime,
    passes: usize,
) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..passes {
        driven.poll_once_at(at).await;
        seen.extend(taken_bodies(router, case, results_url).await);
    }
    seen
}

/// RULE: a paused mapping takes nothing out of its source at any instant of the pause, however
/// long it lasts and whenever in it a message arrived; the backlog stays waiting on the queue,
/// hidden from nobody; and the mapping enabled again is handed exactly that backlog.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_paused_mapping_withholds_its_source_for_the_whole_length_of_the_pause() {
    for row in ROWS {
        let case = format!(
            "a pause of {}s over a queue hiding for {}s, with {} arrival(s) across it, under \
             batches of {}",
            row.pause_seconds,
            row.queue_visibility,
            row.arrivals_at.len(),
            row.batch_size,
        );
        let case = case.as_str();
        let label = row.label;
        let (router, mut driven) = driven_router_with_queues();

        let (source_url, source_arn) = create_queue(
            &router,
            case,
            &format!("long-pause-{label}-source"),
            &json!({ "VisibilityTimeout": row.queue_visibility.to_string() }),
        )
        .await;
        let (results_url, _results_arn) =
            create_queue(&router, case, &format!("long-pause-{label}-results"), &json!({})).await;
        let function = format!("long-pause-{label}-consumer");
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

        // Paused. Every instant from here to the end of the pause is one the mapping reads
        // nothing at, and the pause is those INSTANTS rather than a span this suite sits out.
        set_enabled(&router, case, &uuid, false).await;
        let paused_at = SystemTime::now();
        let mut backlog: Vec<String> = Vec::new();
        for into_the_pause in row.arrivals_at {
            let body = format!("sent-{into_the_pause}s-into-the-pause-{label}");
            send_message(&router, case, &source_url, &body, None).await;
            backlog.push(body);
            let at = paused_at + Duration::from_secs(*into_the_pause);
            let quiet =
                forwarded_over(&mut driven, &router, case, &results_url, at, SPARE_PASSES).await;
            assert!(
                quiet.is_empty(),
                "case {case:?}: a paused mapping invokes nothing, so the passes made {}s into \
                 the pause can forward nothing, but they forwarded {quiet:?}",
                into_the_pause
            );
            // Every message sent so far is WAITING: nothing took it, so it is neither in flight
            // nor gone, and the queue is hiding none of them — a pass that had taken one and let
            // the hold return it would show here as a message the queue hides.
            let counts = queue_message_counts(&router, case, &source_url).await;
            let all_waiting = (u32::try_from(backlog.len()).unwrap_or(u32::MAX), 0, 0);
            assert_eq!(
                counts, all_waiting,
                "case {case:?}: {}s into the pause the whole backlog must be waiting on the \
                 source queue, got {counts:?} as (visible, in flight, delayed)",
                into_the_pause
            );
            let recorded = held_until(driven.engine(), &source_arn);
            for body in &backlog {
                let hidden = recorded.get(body).copied().flatten();
                assert!(
                    hidden.is_none(),
                    "case {case:?}: a paused mapping takes no delivery of {body:?}, so the queue \
                     must hide it from nobody, but it hides it until {hidden:?}"
                );
            }
        }

        // The END of the pause, however far past the queue's own hold it lies: still nothing.
        let ended_at = paused_at + Duration::from_secs(row.pause_seconds);
        let quiet = forwarded_over(
            &mut driven,
            &router,
            case,
            &results_url,
            ended_at,
            SPARE_PASSES,
        )
        .await;
        assert!(
            quiet.is_empty(),
            "case {case:?}: the passes made at the end of a pause of {}s must forward nothing \
             either, but they forwarded {quiet:?}",
            row.pause_seconds
        );

        // Enabled again: the mapping is handed exactly the backlog that accumulated, each
        // message once, and the source drains behind it.
        set_enabled(&router, case, &uuid, true).await;
        let batches = backlog
            .len()
            .div_ceil(usize::try_from(row.batch_size).unwrap_or(1));
        let mut resumed: Vec<String> = Vec::new();
        for _ in 0..(batches + SPARE_PASSES) {
            if resumed.len() >= backlog.len() {
                break;
            }
            driven.poll_once().await;
            resumed.extend(taken_bodies(&router, case, &results_url).await);
        }
        assert_eq!(
            sorted(&resumed),
            sorted(&backlog),
            "case {case:?}: the mapping enabled again must be handed exactly the backlog that \
             waited through the pause, it forwarded {resumed:?}"
        );
        let more = forwarded_over(
            &mut driven,
            &router,
            case,
            &results_url,
            SystemTime::now(),
            SPARE_PASSES,
        )
        .await;
        assert!(
            more.is_empty(),
            "case {case:?}: a message the handler processed is deleted, so no later pass can \
             hand it over again, but they forwarded {more:?}"
        );

        // The closing positive control, at the same KIND of instant the quiet legs were read at:
        // with the gate open again, a pass made past the END of the pause does deliver. So the
        // absence above is that gate's doing and not an artefact of a pass being made at an
        // instant of the pause rather than at the wall clock.
        let late = format!("delivered-past-the-pause-{label}");
        send_message(&router, case, &source_url, &late, None).await;
        let past_the_pause = ended_at + PAST_THE_PAUSE;
        let mut delivered_late: Vec<String> = Vec::new();
        for _ in 0..(1 + SPARE_PASSES) {
            if !delivered_late.is_empty() {
                break;
            }
            driven.poll_once_at(past_the_pause).await;
            delivered_late.extend(taken_bodies(&router, case, &results_url).await);
        }
        assert_eq!(
            delivered_late,
            vec![late.clone()],
            "case {case:?}: a pass made past the end of the pause, with the mapping polling \
             again, must hand the handler exactly the message sent for it, it forwarded \
             {delivered_late:?}"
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
