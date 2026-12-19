// SPDX-License-Identifier: CC0-1.0

//! The whole ENABLED / DISABLED / ENABLED-again cycle of an Amazon SQS event source mapping,
//! driven with NO READ OF THE MAPPING anywhere between the call that sets the gate and the
//! delivery that setting decides.
//!
//! The RULE pinned here: **"Lambda reads items from the event source and invokes the function",
//! and "when true, the event source mapping is active. When false, Lambda pauses polling and
//! invocation" (`CreateEventSourceMapping$Enabled`, which `UpdateEventSourceMapping` carries
//! too) — so the reading a mapping does follows from the mapping's own setting and from the
//! clock, and from no later call about it: a mapping created `Enabled` consumes its queue and
//! its function's own effects happen without the client ever reading the mapping back, the same
//! mapping updated to `Enabled=false` takes nothing out of the queue from that call onwards, and
//! updated to `Enabled=true` again it hands over exactly what it withheld — each of those three
//! legs observed without a single `GetEventSourceMapping` or `ListEventSourceMappings` in
//! between.**
//!
//! What this adds to the suites beside it, named so the delta is checkable:
//! [`crate::queue_mapping_gate_over_its_reported_objects`] drives the same gate over the same
//! reports, [`crate::event_source_mapping_pause_and_resume_delivery`] drives it over a sink
//! queue, [`crate::paused_mapping_withholds_across_a_long_pause`] varies how long the pause
//! lasts and [`crate::paused_mapping_source_is_its_other_consumers`] reads what the paused
//! source hands another consumer — and every one of them waits for the mapping's `State` to
//! settle (a read of the mapping) before it sends anything. A client that wires a queue to a
//! function and then watches the EFFECT makes no such call: it sends and looks at the bucket. So
//! the dimension reached only here is WHO ARMED THE POLLER — the create and the update alone,
//! with no reporting call that could have armed it — which is what tells a mapping that really
//! reads its source from one that only reads it while a client keeps asking about it.
//!
//! The rows differ along what the rule generalises over: how many records one batch may hold
//! (`BatchSize`), how many messages the calibration leg sends, and how many are withheld through
//! the pause.
//!
//! Every wait is on a CONDITION with a generous deadline, and the absence leg keeps LOOKING over
//! a window of many poll intervals rather than trusting one look, so a loaded host delays a row
//! instead of weakening it.
//!
//! The suite RUNS a handler, so it takes this target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mapping_role_access::given_role;
use crate::event_source_mappings::{
    call, create_mapping, create_queue, get_mapping, send_message, MAPPINGS_URI, STATE_ENABLED,
};
use crate::queue_mapping_gate_over_its_reported_objects::{
    awaited_drain, awaited_reports, awaited_waiting, consumer_statements, emulator,
    given_reporting_function, no_reports_for, reported_bodies,
};
use crate::s3_package_source::s3_ok;

/// One row: the batch the mapping asks for, what is sent while it polls and what is sent while
/// it is paused.
struct Row {
    case: &'static str,
    /// "The maximum number of records in each batch that Lambda pulls from your stream or
    /// queue" (`CreateEventSourceMapping$BatchSize`).
    batch_size: i64,
    /// The bodies sent while the mapping is `Enabled` — the calibration of the row: an absence
    /// measured against a pipeline that delivers nothing would prove nothing.
    while_enabled: &'static [&'static str],
    /// The bodies sent while it is paused.
    while_paused: &'static [&'static str],
}

/// Every row this suite drives.
const ROWS: [Row; 2] = [
    Row {
        case: "one record per batch, one message withheld",
        batch_size: 1,
        while_enabled: &["calibration-alone"],
        while_paused: &["withheld-alone"],
    },
    Row {
        case: "five records per batch, three messages withheld",
        batch_size: 5,
        while_enabled: &["calibration-first", "calibration-second"],
        while_paused: &["withheld-a", "withheld-b", "withheld-c"],
    },
];

/// `UpdateEventSourceMapping` setting `Enabled`, and NOTHING else: the update is accepted and
/// the mapping is left alone.
///
/// This is where the suite parts company with
/// [`crate::event_source_mapping_pause_and_resume_delivery::set_enabled`], which waits for the
/// `State` the setting asks for: that wait is a read of the mapping, and a read is what this
/// suite must not make. The state the clock owes is reached whether or not anybody asks, so
/// what follows the call is observed on the queue and in the bucket instead.
async fn toggled(router: &MultiServiceRouter, case: &str, uuid: &str, enabled: bool) {
    let answered = call(
        router,
        "PUT",
        &format!("{MAPPINGS_URI}/{uuid}"),
        &json!({ "Enabled": enabled }),
    )
    .await;
    assert_eq!(
        answered.status,
        202,
        "case {case:?}: expected UpdateEventSourceMapping(Enabled={enabled}) to answer 202, got \
         {} {}",
        answered.status,
        answered.text()
    );
}

/// The bodies a reading of the reports accounts for.
fn bodies_of(reported: &BTreeMap<String, usize>) -> BTreeSet<String> {
    reported.keys().cloned().collect()
}

/// The bodies a row sent, as a set to compare a reading against.
fn expected_set(bodies: &[&str]) -> BTreeSet<String> {
    bodies.iter().map(|body| (*body).to_string()).collect()
}

/// RULE: the create and the update are the whole of what arms a queue mapping's poller — the
/// mapping delivers, pauses and resumes under them alone, with no read of the mapping between
/// the call and the delivery it decides.
#[tokio::test]
async fn a_queue_mapping_delivers_pauses_and_resumes_with_no_read_of_it() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let router = emulator();
        let bucket = format!("unread-mapping-reports-{index}");
        s3_ok(&router, case, "PUT", &format!("/{bucket}"), &[]).await;
        let (source_url, source_arn) = create_queue(
            &router,
            case,
            &format!("unread-mapping-source-{index}"),
            &json!({}),
        )
        .await;
        let role = given_role(
            &router,
            case,
            &format!("unread-mapping-role-{index}"),
            Some(consumer_statements(&source_arn, &bucket)),
        )
        .await;
        let function = format!("unread-mapping-reporter-{index}");
        given_reporting_function(&router, case, &function, &role, &bucket).await;

        // The ONE call about this mapping on the leg below: the create. Nothing reads it back,
        // so the reading of the queue that follows is the mapping's own.
        let created = create_mapping(
            &router,
            &json!({
                "FunctionName": function,
                "EventSourceArn": source_arn,
                "BatchSize": row.batch_size,
                "Enabled": true,
            }),
        )
        .await;
        assert_eq!(
            created.status,
            202,
            "case {case:?}: expected CreateEventSourceMapping to answer 202, got {} {}",
            created.status,
            created.text()
        );
        let uuid = created.string("UUID").unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the create to report the mapping's UUID, got {}",
                created.text()
            )
        });

        // Created polling: the messages sent now reach the running handler, whose own write into
        // Amazon S3 is what a client reads, and the mapping deletes what it processed.
        for body in row.while_enabled {
            send_message(&router, case, &source_url, body, None).await;
        }
        let delivered = awaited_reports(&router, case, &bucket, row.while_enabled).await;
        assert_eq!(
            bodies_of(&delivered),
            expected_set(row.while_enabled),
            "case {case:?}: expected the created mapping to have its handler report every \
             message it was sent and nothing else, with nothing having read the mapping back; \
             the bucket holds reports for {delivered:?}"
        );
        awaited_drain(&router, case, &source_url).await;

        // Paused by the update alone: the messages sent now stay WAITING on the queue — no
        // consumer took them — and nothing is reported for them.
        toggled(&router, case, &uuid, false).await;
        for body in row.while_paused {
            send_message(&router, case, &source_url, body, None).await;
        }
        let waiting = u32::try_from(row.while_paused.len()).expect("a row sends few messages");
        awaited_waiting(&router, case, &source_url, waiting).await;
        no_reports_for(&router, case, &bucket, row.while_paused).await;

        // Enabled again by the update alone: exactly the withheld messages are handed over.
        toggled(&router, case, &uuid, true).await;
        let resumed = awaited_reports(&router, case, &bucket, row.while_paused).await;
        let expected: BTreeSet<String> = expected_set(row.while_enabled)
            .union(&expected_set(row.while_paused))
            .cloned()
            .collect();
        assert_eq!(
            bodies_of(&resumed),
            expected,
            "case {case:?}: expected the resumed mapping to have its handler report the withheld \
             messages and nothing outside what was sent, with nothing having read the mapping \
             back; the bucket holds reports for {resumed:?}"
        );
        awaited_drain(&router, case, &source_url).await;

        // Only now is the mapping read at all, and what it reports is the state the cycle left
        // it in: every delivery above was made before any call could have armed its poller.
        let read = get_mapping(&router, &uuid).await;
        assert_eq!(
            read.string("State").as_deref(),
            Some(STATE_ENABLED),
            "case {case:?}: expected the first read of the mapping to report the state its last \
             update asked for, got {}",
            read.text()
        );
        let still_reported = reported_bodies(&router, case, &bucket).await;
        assert_eq!(
            bodies_of(&still_reported),
            expected,
            "case {case:?}: expected the read of the mapping to deliver nothing of its own, so \
             the reports must be the ones the cycle left; the bucket holds {still_reported:?}"
        );
    }
}
