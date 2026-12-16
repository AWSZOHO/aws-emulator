// SPDX-License-Identifier: CC0-1.0

//! What a notebook execution's status walk COSTS: that it stays observable and still
//! converges inside one poll of a client.
//!
//! THE RULE: the statuses `NotebookExecution$Status` names are phases a client really reaches
//! — "`START_PENDING` indicates that the cluster has received the execution request but
//! execution has not begun", "`STARTING` indicates that the execution is starting on the
//! cluster", "`RUNNING` indicates that the execution is being processed by the cluster",
//! "`FINISHED` indicates that the execution has completed without error" — so each move is
//! owed a span of its own, and the phase a caller ACTS on (`RUNNING`, the one
//! `StopNotebookExecution` reaches) is a window rather than an instant between two reads. At
//! the same time the whole walk is owed within ONE poll of a client that polls a cluster-side
//! status, whatever its notebook came to: an execution started on a usable cluster reaches the
//! status its own run answered without a client's wait being spent on the clock of this
//! emulator.
//!
//! The rows span what the rule generalises over: the end the execution's own run answered
//! (every cell ran, a cell raised, nothing ran at all) and the walk a caller's stop takes it
//! through instead.
//!
//! The record's own clock is DRIVEN here rather than waited on, so nothing sleeps for a span
//! and nothing of the host's clock is read: each assertion states the instant it reads the
//! record at. The statuses are spelled out here rather than imported, so a wrong constant in
//! the implementation cannot make this suite pass.

use std::time::{Duration, SystemTime};

use service_com_amazonaws_emr_elasticmapreduce::ops::types::{
    ExecutionEngineConfig, NotebookS3LocationFromInput, StartNotebookExecutionInput,
};
use service_com_amazonaws_emr_elasticmapreduce::state::{
    NotebookExecutionRecord, NotebookOutcome, NOTEBOOK_PHASE_SPAN,
};

/// How long a client that polls a cluster-side status waits between reads, which is the window
/// the whole walk has to settle inside. Stated here rather than read from the implementation:
/// it is what a CLIENT does, not what this service chose.
const CLIENT_POLL: Duration = Duration::from_secs(15);

/// How much before a move's due instant a row looks: the move has not happened there, whatever
/// the host is doing, because the instant is stored and compared rather than slept for.
const JUST_BEFORE: Duration = Duration::from_millis(1);

/// The statuses an execution never leaves.
const TERMINAL: [&str; 3] = ["FINISHED", "FAILED", "STOPPED"];

/// A recorded execution of one notebook, started at `now`.
fn execution(id: &str, now: SystemTime) -> NotebookExecutionRecord {
    NotebookExecutionRecord::from_request(
        id.to_string(),
        format!("arn:aws:elasticmapreduce:us-east-1:000000000000:notebook-execution/{id}"),
        StartNotebookExecutionInput {
            execution_engine: ExecutionEngineConfig {
                id: "j-ONE".to_string(),
                ..ExecutionEngineConfig::default()
            },
            service_role: "EMR_Notebooks_DefaultRole".to_string(),
            notebook_s3_location: Some(NotebookS3LocationFromInput {
                bucket: Some("a-bucket".to_string()),
                key: Some("demo.ipynb".to_string()),
            }),
            ..StartNotebookExecutionInput::default()
        },
        now,
    )
}

/// The status the record reports now.
fn status(record: &NotebookExecutionRecord) -> String {
    record
        .execution
        .status
        .clone()
        .unwrap_or_else(|| "<none>".to_string())
}

/// The status the record reports when it is read at `at`, leaving the record itself where it
/// was — so one row can look at several instants of the same walk.
fn read_at(record: &NotebookExecutionRecord, at: SystemTime) -> String {
    let mut reading = record.clone();
    reading.advance_to(at);
    status(&reading)
}

/// One row: what this execution's own run answered, and the status it must end in.
struct Row {
    case: &'static str,
    outcome: NotebookOutcome,
    ends_in: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a notebook whose cells all ran",
            outcome: NotebookOutcome::Finished {
                cells: 1,
                output_notebook_uri: None,
            },
            ends_in: "FINISHED",
        },
        Row {
            case: "a notebook whose cell raised",
            outcome: NotebookOutcome::Failed {
                reason: "ValueError: the notebook said no".to_string(),
            },
            ends_in: "FAILED",
        },
        Row {
            case: "an execution nothing ran a notebook for",
            outcome: NotebookOutcome::NotRun,
            ends_in: "FAILED",
        },
    ]
}

/// THE RULE over the table: every phase on the way is reached, the `RUNNING` window a caller
/// acts in outlasts a move of its own, and the walk still settles inside one client poll.
#[test]
fn a_notebook_execution_stays_observable_and_settles_inside_one_client_poll() {
    let started = SystemTime::UNIX_EPOCH;
    for row in rows() {
        let case = row.case;
        let mut record = execution("ex-ONE", started);
        assert_eq!(
            status(&record),
            "START_PENDING",
            "case {case:?}: a just-recorded execution has been received, got {:?}",
            status(&record)
        );

        // Each phase on the way is owed one span after the one before it, and nothing moves
        // before its instant.
        let starting_at = started + NOTEBOOK_PHASE_SPAN;
        assert_eq!(
            read_at(&record, starting_at - JUST_BEFORE),
            "START_PENDING",
            "case {case:?}: the move to STARTING is not due before its instant"
        );
        assert_eq!(
            read_at(&record, starting_at),
            "STARTING",
            "case {case:?}: the execution is starting on the cluster one span in"
        );
        let running_at = starting_at + NOTEBOOK_PHASE_SPAN;
        assert_eq!(
            read_at(&record, running_at - JUST_BEFORE),
            "STARTING",
            "case {case:?}: the move to RUNNING is not due before its instant"
        );
        record.advance_to(running_at);
        assert_eq!(
            status(&record),
            "RUNNING",
            "case {case:?}: the execution is being processed by the cluster one span later"
        );

        // Its own run answers while it waits there, which is what starts the move off
        // `RUNNING` — and that phase is a WINDOW: a caller reading a whole move later still
        // finds an execution being processed, which is the one a stop can still reach.
        record.record_outcome(row.outcome, running_at);
        assert_eq!(
            read_at(&record, running_at + NOTEBOOK_PHASE_SPAN),
            "RUNNING",
            "case {case:?}: the phase a caller acts on outlasts a move of its own"
        );

        // And the whole walk is owed inside one poll of a client: by then it has reached the
        // status its own run answered.
        let polled = read_at(&record, started + CLIENT_POLL);
        assert_eq!(
            polled, row.ends_in,
            "case {case:?}: the walk settles inside one client poll, read {polled:?}"
        );
        assert!(
            TERMINAL.contains(&polled.as_str()),
            "case {case:?}: the status it settles in is one it never leaves, read {polled:?}"
        );
    }
}

/// The same rule for the walk a caller's STOP takes an execution through: it is owed its own
/// spans and settles inside one client poll too, so a client that stops an execution learns
/// that it stopped.
#[test]
fn a_stopped_notebook_execution_settles_inside_one_client_poll() {
    let case = "an execution a caller stopped while it ran";
    let started = SystemTime::UNIX_EPOCH;
    let mut record = execution("ex-TWO", started);
    let running_at = started + NOTEBOOK_PHASE_SPAN + NOTEBOOK_PHASE_SPAN;
    record.advance_to(running_at);
    assert_eq!(
        status(&record),
        "RUNNING",
        "case {case:?}: an execution waiting for its run is RUNNING, got {:?}",
        status(&record)
    );

    assert!(
        record.begin_stop(running_at),
        "case {case:?}: a running execution has something to stop"
    );
    assert_eq!(
        status(&record),
        "STOP_PENDING",
        "case {case:?}: the cluster has received the stop, got {:?}",
        status(&record)
    );
    assert_eq!(
        read_at(&record, running_at + NOTEBOOK_PHASE_SPAN),
        "STOPPING",
        "case {case:?}: the cluster is stopping the execution one span later"
    );
    let polled = read_at(&record, running_at + CLIENT_POLL);
    assert_eq!(
        polled, "STOPPED",
        "case {case:?}: the stop settles inside one client poll, read {polled:?}"
    );
}
