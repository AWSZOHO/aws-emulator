// SPDX-License-Identifier: CC0-1.0

//! The SYSTEM LOG of ONE job run: the document it is, the address it is downloaded from, and
//! what a fetch of that address answers.
//!
//! `GetSystemLogsForJobRun` "Retrieves the system logs for a job run" and answers one member,
//! `SystemLogsUrl` — "The URL to download the system logs for the job run". So the operation
//! hands out a DOWNLOAD LOCATION rather than the log itself, exactly as the session surface
//! beside it does ([`super::session_logs`]), and the three halves of that live here:
//!
//! * WHAT the log holds ([`JobRunEntry::system_log`]): the run's own record, rendered — the
//!   capacity its start asked for, the group its logs are written under, the state the run is
//!   in and since when, and the reason its own execution reported where it failed at
//!   something. Every line is read off the stored run ([`JobRunEntry`]), so the log cannot
//!   report anything the run's own reads (`GetJobRun`, `GetJobRuns`) do not also report, and a
//!   run that has only just been recorded has the lines its start wrote and no others.
//! * WHERE it is downloaded from ([`job_run_system_logs_url`]): an address PRESIGNED against
//!   this emulator's own signer for [`JOB_RUN_LOGS_URL_VALIDITY`], so a caller that follows it
//!   reaches the emulator that answered rather than an address nothing serves, and the address
//!   stops working once that validity has passed. It names the Region, the job and the run it
//!   is the log of, which together are the whole address of a job run
//!   ([`ComAmazonawsGlueAwsglueState::job_runs_mut`]), so no two runs share one address and
//!   two reads of one run's logs hand out the same location.
//! * WHAT a fetch of that address answers ([`job_run_system_log_at_address`]): the log of the
//!   run the address names, as of the instant it is fetched — so what a client downloads is
//!   this emulator's own record of that run and never a document invented for the download. An
//!   address naming a run this endpoint no longer holds answers nothing, and the route that
//!   serves it reports that as a location with nothing at it
//!   ([`crate::service::job_run_system_logs`]).
//!
//! Nothing here writes: the log is a projection of the run's record, so handing out its address
//! and serving it leave the store exactly as the next caller would have found it. The states
//! the CLOCK had already made due are materialised on a COPY of the record when a fetch renders
//! it, which is the same thing a read of the run reports ([`JobRunEntry::settle_if_due`]) and
//! changes nothing stored.

use super::*;
// A log line is rendered in ONE place for every system log this service serves, which is
// where the session's log renders its own ([`super::session_logs`]).
use super::session_logs::{log_line, LOG_LEVEL_ERROR, LOG_LEVEL_INFO};

/// The first path segment, on this emulator, the addresses of ONE job's own documents are
/// served under.
pub const JOB_RUN_LOGS_PATH_PREFIX: &str = "jobs";

/// The path segment the RUNS of one job are addressed under, below the Region and the name
/// that address that job: a run is addressed by the (job name, run id) PAIR, so both halves of
/// that pair are part of the address of its log.
pub const JOB_RUNS_PATH_SEGMENT: &str = "runs";

/// How long an address this service hands out for a job run's system logs stays valid.
///
/// The one span this service signs a log download location for
/// ([`SESSION_LOGS_URL_VALIDITY`]): Glue publishes no validity for either `SystemLogsUrl`, and
/// a client follows both the same way, so the two addresses expire alike rather than this
/// emulator choosing a second span.
pub const JOB_RUN_LOGS_URL_VALIDITY: Duration = SESSION_LOGS_URL_VALIDITY;

/// The path, on this emulator, the system log of the run `run_id` of the job `job_name` of
/// `region` is served at. Decoded, as the signer takes it, and read back by the route that
/// serves it ([`job_run_in_system_logs_path`]).
///
/// The Region is part of the path because it is part of a job run's address: a job exists only
/// in the Region it was created in, so two Regions may each hold a run under one pair and each
/// of those has a log of its own.
#[must_use]
pub fn job_run_system_logs_path(region: &str, job_name: &str, run_id: &str) -> String {
    format!(
        "/{JOB_RUN_LOGS_PATH_PREFIX}/{region}/{job_name}/{JOB_RUNS_PATH_SEGMENT}/{run_id}/\
         {LOGS_PATH_SEGMENT}/{SYSTEM_LOG_PATH_SEGMENT}"
    )
}

/// The Region, job name and run id whose system log `segments` are the path of, or `None` when
/// they are the path of no job-run system log of this service.
///
/// `segments` are the path's segments percent-DECODED, which is the view the signer built the
/// address from, so a name or an id that had to be encoded names the same run here as in the
/// record.
///
/// A `NameString` admits the whole printable range (`^[\u{0020}-\u{D7FF}…]*$`), so a job's name
/// may itself carry the path separator, and the signer escapes a path without escaping that
/// separator: the name is therefore read as EVERY segment between the Region and the runs
/// marker, rejoined, rather than as exactly one. The markers around it are fixed and a run id is
/// minted by this service ([`new_job_run_id`]), so the address of a run whose job name holds
/// separators still resolves to that run and to nothing else.
#[must_use]
pub fn job_run_in_system_logs_path(segments: &[String]) -> Option<(String, String, String)> {
    let [prefix, region, name_segments @ .., runs, run_id, logs, kind] = segments else {
        return None;
    };
    if prefix != JOB_RUN_LOGS_PATH_PREFIX
        || runs != JOB_RUNS_PATH_SEGMENT
        || logs != LOGS_PATH_SEGMENT
        || kind != SYSTEM_LOG_PATH_SEGMENT
        || region.is_empty()
        || run_id.is_empty()
    {
        return None;
    }
    let job_name = name_segments.join("/");
    if job_name.is_empty() {
        return None;
    }
    Some((region.clone(), job_name, run_id.clone()))
}

/// The presigned address the system log of the run `run_id` of the job `job_name` of `region`
/// is downloaded from — what `GetSystemLogsForJobRunResponse$SystemLogsUrl` reports.
///
/// Query-signed by this emulator's own signer for [`JOB_RUN_LOGS_URL_VALIDITY`]: a caller that
/// follows it reaches the emulator that answered — the route that serves it is
/// [`crate::service::job_run_system_logs`] — and the address carries the instant it was signed
/// and how long it stays valid, so it expires rather than serving a log for ever.
///
/// `None` when the request cannot be signed, which the answering call reports as its modelled
/// server error rather than an address that verifies nowhere.
#[must_use]
pub fn job_run_system_logs_url(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    job_name: &str,
    run_id: &str,
) -> Option<String> {
    let path = job_run_system_logs_path(region, job_name, run_id);
    let request = ::smithy_server_runtime::SignedUrlRequest::new(
        ::http::Method::GET,
        ctx.identity().signing_name(),
        &path,
    );
    match ctx.url_signer().sign(request, JOB_RUN_LOGS_URL_VALIDITY) {
        Ok(url) => Some(url.as_str().to_string()),
        Err(error) => {
            ::tracing::warn!(
                error = ?error,
                "a Glue job run's system logs URL could not be presigned",
            );
            None
        }
    }
}

/// The system log a fetch of the address of the run `run_id` of the job `job_name` of `region`
/// answers at `now`, or `None` where this emulator holds no such run.
///
/// Read out of the one store every run-addressed operation reads — through the RUN path, so a
/// run outlives the definition it was started of exactly as it does for `GetJobRun` — and so
/// what a client downloads cannot disagree with what that read reports. The states the clock
/// had already made due are materialised on a COPY of the record, so the log reports what the
/// clock had reached and the fetch itself writes nothing.
#[must_use]
pub fn job_run_system_log_at_address<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    region: &str,
    job_name: &str,
    run_id: &str,
    now: SystemTime,
) -> Option<String> {
    let state = super::service_state(engine)?;
    let mut run = {
        let mut store = state.lock();
        store.job_runs_mut(region, job_name)?.run(run_id)?.clone()
    };
    run.settle_if_due(now);
    Some(run.system_log())
}

/// The component a job run's log lines come from: the part of the service that provisions a
/// run's capacity, hands its script to the runtime and records what that came to.
const JOB_RUN_LOG_SOURCE: &str = "JobRunner";

impl JobRunEntry {
    /// This run's SYSTEM LOG: one line per thing its own record says happened, oldest first.
    ///
    /// Rendered from the stored record and nothing else — the capacity its start asked for,
    /// the trigger that began it and the attempt it retries where it has them, the group its
    /// logs are written under, the state it is in and the instant it entered it
    /// ([`JobRunEntry::last_modified_on`]), and the reason its own execution reported — so two
    /// renderings of one unchanged record are one document, and a state or a reason the record
    /// does not carry is reported by no line.
    #[must_use]
    pub fn system_log(&self) -> String {
        let mut lines = vec![log_line(
            self.started_on,
            LOG_LEVEL_INFO,
            JOB_RUN_LOG_SOURCE,
            &format!(
                "job run {} of job {} started, allocating capacity ({})",
                self.id,
                self.job_name,
                self.requested_capacity().join(", ")
            ),
        )];
        // "The name of the trigger that started this job run" (`JobRun$TriggerName`): stated
        // only for a run a trigger's firing began, because a run a caller started directly was
        // begun by no trigger.
        if let Some(trigger_name) = &self.trigger_name {
            lines.push(log_line(
                self.started_on,
                LOG_LEVEL_INFO,
                JOB_RUN_LOG_SOURCE,
                &format!("job run {} started by trigger {trigger_name}", self.id),
            ));
        }
        // The run this one retries (`JobRun$PreviousRunId`) and which attempt it is
        // (`JobRun$Attempt`), stated only for an attempt that retries one.
        if let Some(previous_run_id) = &self.previous_run_id {
            lines.push(log_line(
                self.started_on,
                LOG_LEVEL_INFO,
                JOB_RUN_LOG_SOURCE,
                &format!(
                    "job run {} is attempt {} retrying job run {previous_run_id}",
                    self.id, self.attempt
                ),
            ));
        }
        lines.push(log_line(
            self.started_on,
            LOG_LEVEL_INFO,
            JOB_RUN_LOG_SOURCE,
            &format!(
                "job run {} writes its logs under {}",
                self.id, self.log_group_name
            ),
        ));
        lines.push(log_line(
            // How severe the state a run is in is for the job is judged in ONE place
            // ([`state_severity`]), whose two halves are the same INFO/ERROR pair a log line
            // carries — so a run the log reports as having failed is the same run the state
            // change published for it reports as a failure.
            self.last_modified_on,
            state_severity(&self.state),
            JOB_RUN_LOG_SOURCE,
            &format!("job run {} state {}", self.id, self.state),
        ));
        // `JobRun$ErrorMessage`, "the error message associated with this job run": the reason
        // this run's own execution answered with, which a run that came to rest having failed
        // at nothing carries none of.
        if let Some(error_message) = &self.error_message {
            lines.push(log_line(
                self.completed_on.unwrap_or(self.last_modified_on),
                LOG_LEVEL_ERROR,
                JOB_RUN_LOG_SOURCE,
                &format!("job run {} reported {error_message}", self.id),
            ));
        }
        lines
            .into_iter()
            .map(|line| format!("{line}\n"))
            .collect::<String>()
    }

    /// The capacity and runtime this run was started with, as the first log line states it:
    /// the members of the record that describe it, each stated only where the record carries
    /// one — so nothing is invented for a run whose job named no worker type or no capacity.
    fn requested_capacity(&self) -> Vec<String> {
        let mut requested = vec![
            format!("glueVersion={}", self.glue_version),
            format!("jobMode={}", self.job_mode),
        ];
        if let Some(worker_type) = &self.worker_type {
            requested.push(format!("workerType={worker_type}"));
        }
        if let Some(number_of_workers) = self.number_of_workers {
            requested.push(format!("numberOfWorkers={number_of_workers}"));
        }
        if let Some(max_capacity) = self.max_capacity {
            requested.push(format!("maxCapacity={max_capacity}"));
        }
        if let Some(execution_class) = &self.execution_class {
            requested.push(format!("executionClass={execution_class}"));
        }
        requested
    }
}
