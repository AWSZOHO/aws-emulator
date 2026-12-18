// SPDX-License-Identifier: CC0-1.0

//! The PHASES a batch build reports, and the phase it is in at each point of its life.
//!
//! `BuildBatchPhaseType` is its own enum — `SUBMITTED`, `DOWNLOAD_BATCHSPEC`, `IN_PROGRESS`,
//! `COMBINE_ARTIFACTS`, `SUCCEEDED`, `FAILED`, `STOPPED` — so a batch's timeline is built
//! from these values rather than from a build's, and each function here answers the whole
//! list a batch in one state reports: the phase it was submitted into, the one it moves to
//! when the clock owes it that move, the terminal list it ends with, and the list a stop
//! leaves behind.

use super::*;

/// The phase a batch build is in the instant it is STARTED: it has been submitted, and
/// nothing of its own work has begun yet.
///
/// `BuildBatchPhaseType`'s first value, and the one AWS reports for a freshly started
/// batch: the batchspec download is work the batch does AFTER being submitted, so a caller
/// that reads the start's answer sees the phase the batch was submitted into rather than
/// the one it moves to next ([`BATCH_PHASE_DOWNLOAD_BATCHSPEC`]).
pub const BATCH_PHASE_SUBMITTED: &str = "SUBMITTED";

/// The phase a batch build moves into once it has been submitted: CodeBuild fetches the
/// batch build specification from the project's source.
pub const BATCH_PHASE_DOWNLOAD_BATCHSPEC: &str = "DOWNLOAD_BATCHSPEC";

/// The phases of a batch build that has just been submitted: the one open phase it sits in
/// until the clock owes it the move into [`BATCH_PHASE_DOWNLOAD_BATCHSPEC`].
pub fn submitted_batch_phases(start_millis: i64) -> Vec<BuildBatchPhase> {
    vec![open_batch_phase(BATCH_PHASE_SUBMITTED, start_millis)]
}

/// The phases of a batch build that is still `IN_PROGRESS`: it was submitted,
/// and CodeBuild is fetching the batch build specification.
///
/// `BuildBatchPhaseType` is its own enum — `SUBMITTED`, `DOWNLOAD_BATCHSPEC`,
/// `IN_PROGRESS`, `COMBINE_ARTIFACTS`, `SUCCEEDED`, `FAILED`, `STOPPED` — so a
/// batch's phases are built from these rather than from a build's.
pub fn in_progress_batch_phases(start_millis: i64) -> Vec<BuildBatchPhase> {
    vec![
        finished_batch_phase(
            BATCH_PHASE_SUBMITTED,
            "SUCCEEDED",
            start_millis,
            start_millis,
            None,
        ),
        open_batch_phase(BATCH_PHASE_DOWNLOAD_BATCHSPEC, start_millis),
    ]
}

/// The phase a batch build is in while the builds it fanned out into are RUNNING: the
/// specification has been fetched and the batch's own builds are in flight.
pub const BATCH_PHASE_IN_PROGRESS: &str = "IN_PROGRESS";

/// The phases of a batch build whose specification has been fetched and whose builds are
/// still running: it was submitted, it downloaded its batchspec, and it sits in the phase
/// those builds run in until the last of them ends.
///
/// `batchspec_millis` is the instant the batchspec download finished at, which is where the
/// batch's own `IN_PROGRESS` phase begins.
pub fn running_batch_phases(start_millis: i64, batchspec_millis: i64) -> Vec<BuildBatchPhase> {
    vec![
        finished_batch_phase(
            BATCH_PHASE_SUBMITTED,
            "SUCCEEDED",
            start_millis,
            start_millis,
            None,
        ),
        finished_batch_phase(
            BATCH_PHASE_DOWNLOAD_BATCHSPEC,
            "SUCCEEDED",
            start_millis,
            start_millis,
            None,
        ),
        open_batch_phase(BATCH_PHASE_IN_PROGRESS, batchspec_millis.max(start_millis)),
    ]
}

/// The terminal `BuildBatchPhaseType` marker a batch ends in: the phase a batch build
/// reports last, which is its own outcome.
pub(super) fn terminal_batch_phase(fan_out: Option<bool>) -> &'static str {
    if fan_out == Some(true) {
        buildspec::BUILD_STATUS_SUCCEEDED
    } else {
        buildspec::BUILD_STATUS_FAILED
    }
}

/// The phases of a batch build that has reached its terminal state.
///
/// Where a batch ends depends on whether its specification declared any build: a batch
/// that fanned out got past `DOWNLOAD_BATCHSPEC` and its `IN_PROGRESS` phase ends in the
/// status its own builds ended in (`fan_out`), while one that declared nothing never got
/// a specification to act on at all (see [`BATCH_SPEC_NOT_DOWNLOADED_MESSAGE`]).
///
/// A batch that fanned out then does its OWN finishing work before it ends, which the
/// model names and documents as a phase of its own: `COMBINE_ARTIFACTS`, where "build
/// output artifacts are being combined and uploaded to the output location". That is the
/// work the batch does after its builds have finished, so it fills the last span of the
/// batch's life — the one span the batch takes beyond its deepest level of builds — and
/// carries the outcome those builds settled on.
pub(super) fn terminal_batch_phases(
    start_millis: i64,
    due_millis: i64,
    fan_out: Option<bool>,
) -> Vec<BuildBatchPhase> {
    let Some(succeeded) = fan_out else {
        return vec![
            finished_batch_phase("SUBMITTED", "SUCCEEDED", start_millis, start_millis, None),
            finished_batch_phase(
                "DOWNLOAD_BATCHSPEC",
                "FAULT",
                start_millis,
                due_millis,
                Some(vec![PhaseContext {
                    status_code: None,
                    message: Some(BATCH_SPEC_NOT_DOWNLOADED_MESSAGE.to_string()),
                }]),
            ),
            open_batch_phase("FAILED", due_millis),
        ];
    };
    let outcome = if succeeded {
        buildspec::BUILD_STATUS_SUCCEEDED
    } else {
        buildspec::BUILD_STATUS_FAILED
    };
    // The instant the batch's builds were all done and the batch's own combining work
    // began: one span before the batch itself came due, which is the span
    // `StartBuildBatch` allots the batch beyond its deepest level of builds.
    let builds_done_millis = due_millis
        .saturating_sub(BUILD_SETTLE_MILLIS)
        .max(start_millis);
    vec![
        finished_batch_phase("SUBMITTED", "SUCCEEDED", start_millis, start_millis, None),
        finished_batch_phase(
            "DOWNLOAD_BATCHSPEC",
            "SUCCEEDED",
            start_millis,
            start_millis,
            None,
        ),
        finished_batch_phase(
            "IN_PROGRESS",
            outcome,
            start_millis,
            builds_done_millis,
            None,
        ),
        finished_batch_phase(
            "COMBINE_ARTIFACTS",
            outcome,
            builds_done_millis,
            due_millis,
            None,
        ),
        open_batch_phase(outcome, due_millis),
    ]
}

/// The phases of a batch build that was stopped while it was still running: it
/// leaves the phase it sat in with the same status the batch took, under
/// [`StoredBuild::stop`]'s rule applied to `BuildBatchPhaseType` — a running batch
/// reports `DOWNLOAD_BATCHSPEC` as the phase it is in, so that is the phase the stop
/// is stamped on.
pub fn stopped_batch_phases(start_millis: i64, stopped_millis: i64) -> Vec<BuildBatchPhase> {
    vec![
        finished_batch_phase("SUBMITTED", "SUCCEEDED", start_millis, start_millis, None),
        finished_batch_phase(
            "DOWNLOAD_BATCHSPEC",
            "STOPPED",
            start_millis,
            stopped_millis,
            None,
        ),
        open_batch_phase("STOPPED", stopped_millis),
    ]
}

/// [`finished_phase`], for a batch build's phase list.
pub(super) fn finished_batch_phase(
    phase_type: &str,
    phase_status: &str,
    start_millis: i64,
    end_millis: i64,
    contexts: Option<Vec<PhaseContext>>,
) -> BuildBatchPhase {
    BuildBatchPhase {
        phase_type: Some(phase_type.to_string()),
        phase_status: Some(phase_status.to_string()),
        start_time: Some(datetime(start_millis)),
        end_time: Some(datetime(end_millis)),
        duration_in_seconds: Some((end_millis - start_millis) / 1000),
        contexts,
    }
}

/// [`open_phase`], for a batch build's phase list.
pub(super) fn open_batch_phase(phase_type: &str, start_millis: i64) -> BuildBatchPhase {
    BuildBatchPhase {
        phase_type: Some(phase_type.to_string()),
        phase_status: None,
        start_time: Some(datetime(start_millis)),
        end_time: None,
        duration_in_seconds: None,
        contexts: None,
    }
}
