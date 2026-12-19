// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of the CloudWatch Logs log STREAM a worker's own agent writes to.
//!
//! The rule under test: this service OWNS every log destination it advertises, so the stream
//! it names as a worker's `log` — the one named for the worker, in the log group of its fleet
//! — is created in CloudWatch Logs the moment the worker is registered, and re-opened
//! idempotently whenever the service hands that destination to a starting agent. A
//! destination a service reports and the owning service does not hold is two answers
//! contradicting each other: the agent writing with the credentials this service vends it
//! (`AssumeFleetRoleForWorker`), and the client reading those logs, both meet
//! `ResourceNotFoundException` at the first step of the documented path. Because the open is
//! idempotent, a worker that stops and starts again keeps the ONE stream it was given and
//! every event already in it.
//!
//! The tables below drive that rule over a SET of inputs rather than one request: the number
//! of workers a fleet holds and the number of fleets holding them, a worker registered twice
//! under one `clientToken` (one worker, so one stream), the number of stop/restart cycles a
//! worker goes through, and the batches written across those cycles. Every stream is read
//! back through CloudWatch Logs' OWN API — this suite mounts that service beside this one on
//! the shared engine and writes nothing into its store by hand — and nothing in it creates a
//! stream by hand either: a `CreateLogStream` call would hide the very rule under test.

use serde_json::{json, Value};

use service_com_amazonaws_deadline_deadline::state as deadline_state;

use crate::farm_queue_job::{string_at, Emulator};
use crate::fleet::create_fleet;
use crate::queue_session_log_group::{logs_ok, now_ms, stream_names};
use crate::worker::{create_worker, expected_worker_log, get_worker_path, worker_capabilities};

/// Register a worker with `fleet_id` and report the `workerId` the service answers with.
async fn register_worker(emulator: &Emulator, case: &str, farm_id: &str, fleet_id: &str) -> String {
    let (status, created) = create_worker(emulator, farm_id, fleet_id, json!({}), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateWorker expected 200, got {status} with {created}"
    );
    string_at(&created, "workerId")
}

/// The group the workers of the fleet `fleet_id` of the farm `farm_id` publish to, as the one
/// derivation every reporting path of this service uses.
fn fleet_group(farm_id: &str, fleet_id: &str) -> String {
    deadline_state::worker_log_group_name(farm_id, fleet_id)
}

/// Write `messages` into the stream `stream` of the group `group` with no `CreateLogStream`
/// first — the way a worker's agent writes, to the destination the service handed it.
async fn put_events(emulator: &Emulator, case: &str, group: &str, stream: &str, messages: &[&str]) {
    let base = now_ms();
    let events: Vec<Value> = messages
        .iter()
        .enumerate()
        .map(|(index, message)| {
            json!({
                "timestamp": base + i64::try_from(index).unwrap_or_default(),
                "message": message,
            })
        })
        .collect();
    logs_ok(
        emulator,
        case,
        "PutLogEvents",
        &json!({
            "logGroupName": group,
            "logStreamName": stream,
            "logEvents": events,
        }),
    )
    .await;
}

/// The messages CloudWatch Logs holds in the stream `stream` of the group `group`, oldest
/// first.
async fn read_events(emulator: &Emulator, case: &str, group: &str, stream: &str) -> Vec<String> {
    let page = logs_ok(
        emulator,
        case,
        "GetLogEvents",
        &json!({
            "logGroupName": group,
            "logStreamName": stream,
            "startFromHead": true,
        }),
    )
    .await;
    page["events"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected an events list, got {page}"))
        .iter()
        .map(|event| event["message"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The one stream record CloudWatch Logs holds under `stream` in `group`.
async fn stream_record(emulator: &Emulator, case: &str, group: &str, stream: &str) -> Value {
    let answer = logs_ok(
        emulator,
        case,
        "DescribeLogStreams",
        &json!({"logGroupName": group, "logStreamNamePrefix": stream}),
    )
    .await;
    let streams = answer["logStreams"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a logStreams list, got {answer}"));
    assert_eq!(
        streams.len(),
        1,
        "case {case:?}: expected exactly the worker's own stream in {group}, got {answer}"
    );
    streams[0].clone()
}

/// Registering a worker opens the stream its agent writes to, whatever shape the fleet tree
/// it was registered in has — one stream per worker, named for the worker, and no other.
#[tokio::test]
async fn registering_a_worker_opens_its_log_stream() {
    // Rows differ along how many fleets hold workers and how many workers each fleet holds,
    // which is what the destination is keyed by (one group per fleet, one stream per worker).
    let cases: [(&str, &[usize]); 4] = [
        ("one fleet, one worker", &[1]),
        ("one fleet, three workers", &[3]),
        ("two fleets, one worker each", &[1, 1]),
        ("three fleets, uneven worker counts", &[2, 1, 3]),
    ];

    for (case, workers_per_fleet) in cases {
        let emulator = Emulator::with_cloud_watch_logs();
        let farm_id = emulator.farm("worker-stream-farm").await;

        for (fleet_index, count) in workers_per_fleet.iter().enumerate() {
            let fleet_id = create_fleet(&emulator, &farm_id, &format!("fleet-{fleet_index}")).await;
            let group = fleet_group(&farm_id, &fleet_id);
            assert!(
                stream_names(&emulator, case, &group).await.is_empty(),
                "case {case:?}: a fleet with no worker registered holds no stream in {group}"
            );

            let mut registered: Vec<String> = Vec::new();
            for _ in 0..*count {
                let worker_id = register_worker(&emulator, case, &farm_id, &fleet_id).await;
                // The destination the service reports for the worker is the one it opened:
                // the fleet's group, the worker's own stream.
                let want = expected_worker_log(&farm_id, &fleet_id, &worker_id);
                let (status, got) = emulator
                    .get(&get_worker_path(&farm_id, &fleet_id, &worker_id))
                    .await;
                assert_eq!(
                    (status, got.get("log")),
                    (200, Some(&want)),
                    "case {case:?}: expected GetWorker to name the opened destination, got {got}"
                );
                registered.push(worker_id);
            }

            let mut held = stream_names(&emulator, case, &group).await;
            held.sort();
            let mut expected = registered.clone();
            expected.sort();
            assert_eq!(
                held, expected,
                "case {case:?}: expected one stream per registered worker in {group} and no other"
            );

            // The destination serves the write the agent makes with no stream of its own to
            // create first, which is the whole point of opening it at registration.
            for worker_id in &registered {
                put_events(&emulator, case, &group, worker_id, &["worker agent starting"]).await;
                let read = read_events(&emulator, case, &group, worker_id).await;
                assert_eq!(
                    read,
                    vec!["worker agent starting".to_string()],
                    "case {case:?}: expected the agent's own write to {worker_id} to be readable"
                );
            }
        }
    }
}

/// A retry of one registration under the same `clientToken` answers with the worker the first
/// call registered, so the fleet's group holds ONE stream for it; a second, distinct worker
/// gets its own.
#[tokio::test]
async fn an_idempotent_worker_retry_opens_no_second_stream() {
    // Rows differ along the token's text, which is all that distinguishes one retried
    // registration from another.
    for case in ["worker-token-a", "a-much-longer-idempotency-token-0003"] {
        let emulator = Emulator::with_cloud_watch_logs();
        let farm_id = emulator.farm("retry-farm").await;
        let fleet_id = create_fleet(&emulator, &farm_id, "retried").await;
        let group = fleet_group(&farm_id, &fleet_id);

        let (status, created) =
            create_worker(&emulator, &farm_id, &fleet_id, json!({}), Some(case)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateWorker expected 200, got {status} with {created}"
        );
        let first = string_at(&created, "workerId");
        let (status, retried) =
            create_worker(&emulator, &farm_id, &fleet_id, json!({}), Some(case)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the retry expected 200, got {status} with {retried}"
        );
        assert_eq!(
            string_at(&retried, "workerId"),
            first,
            "case {case:?}: a retry under one token answers with the first worker"
        );

        let second = register_worker(&emulator, case, &farm_id, &fleet_id).await;
        let mut held = stream_names(&emulator, case, &group).await;
        held.sort();
        let mut expected = vec![first, second];
        expected.sort();
        assert_eq!(
            held, expected,
            "case {case:?}: expected exactly the two workers' streams in {group}"
        );
    }
}

/// A worker that stops and starts again keeps the ONE stream it was given and every event
/// already in it: the open is idempotent, so no restart re-mints the destination.
#[tokio::test]
async fn a_restarted_worker_keeps_one_stream_and_its_events() {
    // Rows differ along how many times the worker is stopped and started again, and so along
    // how many batches accumulate in the one stream.
    for (case, restarts) in [
        ("started once", 0usize),
        ("stopped and started again", 1),
        ("stopped and started twice", 2),
    ] {
        let emulator = Emulator::with_cloud_watch_logs();
        let farm_id = emulator.farm("restart-farm").await;
        let fleet_id = create_fleet(&emulator, &farm_id, "restarting").await;
        let group = fleet_group(&farm_id, &fleet_id);
        let worker_id = register_worker(&emulator, case, &farm_id, &fleet_id).await;
        let want = expected_worker_log(&farm_id, &fleet_id, &worker_id);

        // What the destination looked like when the worker was registered: a restart may not
        // replace it, so the record read back at the end must be this same stream.
        let opened = stream_record(&emulator, case, &group, &worker_id).await;
        let opened_at = opened["creationTime"].as_i64();
        assert!(
            opened_at.unwrap_or_default() > 0,
            "case {case:?}: expected a creation instant on the worker's stream, got {opened}"
        );

        let mut written: Vec<String> = Vec::new();
        for run in 0..=restarts {
            // The answer to the start report names the destination the agent then writes to,
            // and it is the same one across every run of the worker.
            // The capabilities a start report has to carry come from the `worker` suite that
            // owns that rule.
            let (status, reported) = emulator
                .call(
                    "PATCH",
                    &get_worker_path(&farm_id, &fleet_id, &worker_id),
                    Some(json!({"status": "STARTED", "capabilities": worker_capabilities()})),
                    None,
                )
                .await;
            assert_eq!(
                (status, reported.get("log")),
                (200, Some(&want)),
                "case {case:?}: expected run {run} to be told the one destination, got {reported}"
            );

            let message = format!("run {run} logged");
            put_events(&emulator, case, &group, &worker_id, &[message.as_str()]).await;
            written.push(message);

            let (status, stopped) = emulator
                .call(
                    "PATCH",
                    &get_worker_path(&farm_id, &fleet_id, &worker_id),
                    Some(json!({"status": "STOPPED"})),
                    None,
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: stopping the worker expected 200, got {status} with {stopped}"
            );
        }

        assert_eq!(
            stream_names(&emulator, case, &group).await,
            vec![worker_id.clone()],
            "case {case:?}: expected the fleet's group to hold the worker's one stream"
        );
        let held = stream_record(&emulator, case, &group, &worker_id).await;
        assert_eq!(
            held["creationTime"].as_i64(),
            opened_at,
            "case {case:?}: expected the stream opened at registration, got {held}"
        );
        assert_eq!(
            read_events(&emulator, case, &group, &worker_id).await,
            written,
            "case {case:?}: expected every run's events in the one stream"
        );
    }
}
