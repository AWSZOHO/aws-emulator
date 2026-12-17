// SPDX-License-Identifier: CC0-1.0

//! The threat model JOBS started from a stored threat model: each "a threat model job,
//! which is an execution instance of a threat model" (source: the `ThreatModelJob` shape
//! doc).
//!
//! One concern, one module: the record a start writes, the projections every threat model
//! job response is answered from, the form the job's id takes, how many one threat model
//! may hold, and the one clock-owed transition a job's status follows. Every operation of a
//! threat model job — the start, the batch read, and the stop and listing paths implemented
//! after them — reads and writes THIS record, so none of them keeps a second copy of a job.
//!
//! Unlike the threat model it runs ([`super::ThreatModelRecord`]), a job is not a
//! configuration: it is reported in a non-terminal status while it runs and is owed a
//! terminal one by the clock ([`super::JOB_SETTLE_AFTER`]), so the instant that outcome
//! falls due is stored on the record and materialised by the next call that reads it, never
//! slept on.
//!
//! The members this emulator leaves absent on every projection are the RESULTS of the
//! analysis: the system overview and the error information. Nothing analyses the configured
//! inputs here, so reporting either of them would be reporting an outcome no work produced.

use std::time::SystemTime;

use crate::ops::types::{
    DocumentInfo, IntegratedRepository, ReportDestination, SourceCodeRepository, ThreatModelJob,
};

use super::{
    timestamp, ThreatModelRecord, JOB_SETTLE_AFTER, JOB_STATUS_COMPLETED, JOB_STATUS_IN_PROGRESS,
};

/// The prefix every `threatModelJobId` this service hands out carries.
///
/// RECORDED, not modelled: `StartThreatModelJobOutput$threatModelJobId` targets the prelude
/// `String` and carries neither a `@pattern` nor a `@length`, but the recorded starts of
/// three independent threat model jobs all answer an id of this form — this prefix, then a
/// hyphenated uuid body freshly generated for that one job — so the prefix is part of the
/// class's id FORM rather than one run's value. Distinct from the threat model's own prefix
/// ([`super::THREAT_MODEL_ID_PREFIX`]), so a client can tell a job's id from the id of the
/// threat model it runs.
pub const THREAT_MODEL_JOB_ID_PREFIX: &str = "tj-";

/// The most threat model jobs ONE threat model holds before `StartThreatModelJob` answers
/// the service's `ServiceQuotaExceededException`.
///
/// CHOSEN, not cited, for the same reason as
/// [`super::MAX_CODE_REVIEW_JOBS_PER_CODE_REVIEW`]: every job is a stored record carrying
/// the configuration snapshot it runs under, and a job is never removed by the start path,
/// so this bounds what repeated starts can accumulate.
pub const MAX_THREAT_MODEL_JOBS_PER_THREAT_MODEL: usize = 100;

/// One stored threat model job: an execution instance of a threat model, carrying the
/// configuration SNAPSHOT it runs under.
///
/// The snapshot is taken from the threat model when the job starts, member for member (the
/// job's own members are the model's, with the `Assets` lists flattened — compare
/// `smithy_query(query="shape",shape="ThreatModelJob,Assets")`), so a later change to the
/// threat model does not rewrite the configuration a job already started under.
///
/// A job belongs to exactly ONE agent space — every operation that names a job names the
/// space beside it — so the owning id is part of the record and a read resolves the PAIR
/// rather than the job id alone.
#[derive(Debug, Clone)]
pub struct ThreatModelJobRecord {
    pub threat_model_job_id: String,
    /// The agent space the job's threat model lives in.
    pub agent_space_id: String,
    /// The threat model this job is an execution of.
    pub threat_model_id: String,
    pub title: String,
    /// The job's `JobStatus`.
    pub status: String,
    pub source_code: Option<Vec<SourceCodeRepository>>,
    pub integrated_repositories: Option<Vec<IntegratedRepository>>,
    pub documents: Option<Vec<DocumentInfo>>,
    pub scope_docs: Option<Vec<DocumentInfo>>,
    pub report_destination: Option<ReportDestination>,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
    /// When this job's execution began: the instant the start put it in a running status,
    /// so the window a read reports is the run the record itself holds.
    pub execution_start_time: SystemTime,
    /// When this job's execution ended, i.e. the instant it reached a terminal status, or
    /// `None` while it is still running.
    pub execution_end_time: Option<SystemTime>,
    /// When the status change the clock owes this job is due, and the `JobStatus` it
    /// settles to, or `None` when nothing is in flight. Stored rather than slept on: the
    /// next call that reads this record materialises the outcome the clock has made due.
    pub settles_at: Option<SystemTime>,
    /// See [`Self::settles_at`].
    pub settled_status: Option<String>,
}

impl ThreatModelJobRecord {
    /// A job just started from `threat_model`: `IN_PROGRESS`, carrying the model's own
    /// title and a snapshot of the inputs it analyses, and owed its terminal status once
    /// the analysis span has passed.
    pub fn started(
        threat_model_job_id: String,
        threat_model: &ThreatModelRecord,
        at: SystemTime,
    ) -> Self {
        let assets = threat_model.assets.clone();
        Self {
            threat_model_job_id,
            agent_space_id: threat_model.agent_space_id.clone(),
            threat_model_id: threat_model.threat_model_id.clone(),
            // A job is an execution of the threat model, so it runs under the model's
            // title rather than one of its own: the model gives a start no title to
            // supply.
            title: threat_model.title.clone(),
            status: JOB_STATUS_IN_PROGRESS.to_string(),
            source_code: assets.source_code,
            integrated_repositories: assets.integrated_repositories,
            documents: assets.documents,
            scope_docs: threat_model.scope_docs.clone(),
            report_destination: threat_model.report_destination.clone(),
            created_at: at,
            // Nothing has changed the job since it was started.
            updated_at: at,
            // The run begins with the call that started it, and has not ended yet.
            execution_start_time: at,
            execution_end_time: None,
            // A job the caller started runs and then ends: the status it ends in is owed
            // by the clock from the start call, so a caller that polls the job sees it
            // reach a terminal status without anything else being asked for.
            settles_at: Some(at + JOB_SETTLE_AFTER),
            settled_status: Some(JOB_STATUS_COMPLETED.to_string()),
        }
    }

    /// Materialise the status change this record is waiting on once the clock has made it
    /// due by `now`; a record with nothing in flight, or one whose outcome is not due yet,
    /// is left exactly as it was.
    ///
    /// The record changed at the instant the outcome was DUE, not at the instant some later
    /// call happened to materialise it, so that is what `updated_at` and the end of the run
    /// carry.
    pub fn settle(&mut self, now: SystemTime) {
        let Some(due) = self.settles_at else {
            return;
        };
        if now < due {
            return;
        }
        if let Some(status) = self.settled_status.take() {
            self.status = status;
        }
        self.settles_at = None;
        self.updated_at = due;
        // The run ends with the status that ends it, at the instant that status fell due.
        self.execution_end_time = Some(due);
    }

    /// This threat model job projected onto the [`ThreatModelJob`] shape every threat model
    /// job response carries: the stored record's own fields, never request input.
    ///
    /// The batch read is answered through THIS projection, so what the start left on the
    /// record — and what the clock has since made due on it — is what a later read of the
    /// store reports.
    pub fn modelled(&self) -> ThreatModelJob {
        ThreatModelJob {
            threat_model_job_id: Some(self.threat_model_job_id.clone()),
            threat_model_id: Some(self.threat_model_id.clone()),
            agent_space_id: Some(self.agent_space_id.clone()),
            title: Some(self.title.clone()),
            status: Some(self.status.clone()),
            created_at: Some(timestamp(self.created_at)),
            updated_at: Some(timestamp(self.updated_at)),
            execution_start_time: Some(timestamp(self.execution_start_time)),
            execution_end_time: self.execution_end_time.map(timestamp),
            source_code: self.source_code.clone(),
            integrated_repositories: self.integrated_repositories.clone(),
            documents: self.documents.clone(),
            scope_docs: self.scope_docs.clone(),
            // The results of the analysis, which nothing ran: see the module's own note.
            error_information: None,
            system_overview: None,
            report_destination: self.report_destination.clone(),
        }
    }
}
