// SPDX-License-Identifier: CC0-1.0

//! The read set activation slice of this service's state: the jobs that make the read sets
//! of a sequence store readable again, and what each of their sources established.
//!
//! `StartReadSetActivationJob` activates read sets a sequence store holds, one source per
//! read set the request names. What this slice holds is therefore the job and the outcome
//! of each of its sources:
//!
//! * the job record every later `GetReadSetActivationJob` reports and every
//!   `ListReadSetActivationJobs` lists, one per call, with one entry per source;
//! * the per-source outcome, which is what became of the ONE read set that source names.
//!
//! The job is not finished when the start call answers: it is created in a non-terminal
//! status and the clock owes it its terminal one ([`ComAmazonawsOmicsOmicsState::settle`]),
//! which is where each source's read set is left readable. Nothing about the outcome is
//! invented there: a source finishes exactly when the store the job was started against
//! still holds the read set it names, and the read set it names is the one left in the
//! modelled active status.

use super::*;

/// How far above [`FIRST_SEQUENCE_STORE_ID`] the read-set-activation-job counter starts.
///
/// The modelled `ActivationJobId` is the same `^[0-9]+$` of length 10..36 as every other id
/// in this crate's storage half, so each id this mints is ten digits wide. Offsetting it
/// past every other counter keeps a job id in its own range, so a cross-type mix-up (a read
/// set id handed to `GetReadSetActivationJob`) resolves to nothing and is answered "not
/// found" instead of reaching an unrelated record.
pub const READ_SET_ACTIVATION_JOB_ID_OFFSET: u64 = 7_000_000_000;

/// The most read set activation jobs this emulator will hold for ONE sequence store.
///
/// Emulator resource guard, not an AWS quota: a job record is kept so its terminal status
/// and its per-source outcomes stay readable, so the collection is capped like every other
/// growth site in this crate. A start past it is refused with the modelled
/// `ServiceQuotaExceededException`.
pub const MAX_READ_SET_ACTIVATION_JOBS: usize = 100;

/// The modelled `ReadSetActivationJobStatus` a job stands in while the clock still owes it
/// its terminal one.
/// Source: `smithy_query(query="shape",shape="ReadSetActivationJobStatus")` -> SUBMITTED |
/// IN_PROGRESS | CANCELLING | CANCELLED | FAILED | COMPLETED | COMPLETED_WITH_FAILURES.
pub const READ_SET_ACTIVATION_JOB_STATUS_SUBMITTED: &str = "SUBMITTED";

/// The terminal `ReadSetActivationJobStatus` of a job every source of which was activated.
pub const READ_SET_ACTIVATION_JOB_STATUS_COMPLETED: &str = "COMPLETED";

/// The terminal status of a job SOME of whose sources were activated, from the same enum.
pub const READ_SET_ACTIVATION_JOB_STATUS_COMPLETED_WITH_FAILURES: &str =
    "COMPLETED_WITH_FAILURES";

/// The terminal status of a job NONE of whose sources was activated.
pub const READ_SET_ACTIVATION_JOB_STATUS_FAILED: &str = "FAILED";

/// The modelled `ReadSetActivationJobItemStatus` a source carries while the job that names
/// it has not reached its terminal status.
/// Source: `smithy_query(query="shape",shape="ReadSetActivationJobItemStatus")` ->
/// NOT_STARTED | IN_PROGRESS | FINISHED | FAILED.
pub const READ_SET_ACTIVATION_SOURCE_STATUS_NOT_STARTED: &str = "NOT_STARTED";

/// The `ReadSetActivationJobItemStatus` of a source whose read set is readable.
pub const READ_SET_ACTIVATION_SOURCE_STATUS_FINISHED: &str = "FINISHED";

/// The `ReadSetActivationJobItemStatus` of a source whose read set is not.
pub const READ_SET_ACTIVATION_SOURCE_STATUS_FAILED: &str = "FAILED";

/// What every operation that resolves a modelled `ActivationJobId` answers when the
/// sequence store it was asked in holds no such job: the same wording class the import half
/// of this service uses for the same kind of missing resource.
pub const READ_SET_ACTIVATION_JOB_NOT_FOUND_MESSAGE: &str =
    "The specified activation job does not exist.";

/// The `statusMessage` an activation job carries once every source it named was activated:
/// the fixed wording this service gives a job of any kind that finished its work.
pub const ACTIVATION_JOB_COMPLETED_MESSAGE: &str = IMPORT_JOB_COMPLETED_MESSAGE;

/// The `statusMessage` one SOURCE of such a job carries once its read set is readable,
/// worded the same way: fixed text naming that source's own outcome.
pub const ACTIVATION_SOURCE_COMPLETED_MESSAGE: &str = IMPORT_SOURCE_COMPLETED_MESSAGE;

/// Why one source of an activation job was not activated: the store the job was started
/// against holds no read set under the id that source names, which is the same statement
/// every other read of that id answers with.
pub const ACTIVATION_SOURCE_READ_SET_ABSENT_MESSAGE: &str = READ_SET_NOT_FOUND_MESSAGE;

/// The tag a `ListReadSetActivationJobs` page token carries. A job is keyed by its numeric
/// `ActivationJobId` inside the sequence store that holds it, so that listing's token names
/// the job the next page resumes at; the tag is distinct from every other, so no token can
/// resume another listing's walk.
pub const READ_SET_ACTIVATION_JOB_PAGE_TOKEN_TAG: &str = "rsaj_";

/// One source of a read set activation job: the read set it names and what became of it.
#[derive(Debug, Clone, Default)]
pub struct ReadSetActivationSource {
    /// The modelled `ReadSetId` this source activates, as the request spelled it.
    pub read_set_id: String,
    /// The modelled `ReadSetActivationJobItemStatus` this source stands in.
    pub status: String,
    /// What became of this source: the fixed wording of a source that finished its work, or
    /// the condition that stopped one that did not.
    pub status_message: Option<String>,
}

/// One stored read set activation job: every member `GetReadSetActivationJob` reports.
#[derive(Debug, Clone, Default)]
pub struct ReadSetActivationJob {
    /// The decimal numeric id: this record's store key, rendered.
    pub id: String,
    /// The sequence store whose read sets this job activates, so one store's jobs are the
    /// records that name it and a job id cannot be reached through another store.
    pub sequence_store_id: String,
    /// The modelled `ReadSetActivationJobStatus` this job stands in.
    pub status: String,
    pub status_message: Option<String>,
    pub creation_time_ms: i64,
    /// When the job reached its terminal status; `None` while it has not.
    pub completion_time_ms: Option<i64>,
    /// When the terminal status this job owes the clock becomes due, in epoch millis;
    /// `None` once it has settled.
    pub status_due_at_ms: Option<i64>,
    /// The job's sources, in the order the request named them, which is the order
    /// `GetReadSetActivationJob` reports them in.
    pub sources: Vec<ReadSetActivationSource>,
}

impl ReadSetActivationJob {
    /// `sources` as the wire shapes want it: one `ActivateReadSetSourceItem` per source,
    /// every member read off the stored record.
    pub fn sources_output(&self) -> Option<Vec<ActivateReadSetSourceItem>> {
        let sources: Vec<ActivateReadSetSourceItem> = self
            .sources
            .iter()
            .map(|source| ActivateReadSetSourceItem {
                read_set_id: source.read_set_id.clone(),
                status: source.status.clone(),
                status_message: source.status_message.clone(),
            })
            .collect();
        // A job always names at least one source (the modelled source list is 1..20 and
        // required), so the member is omitted only for a record that holds none rather than
        // reported as an empty list nothing computed.
        (!sources.is_empty()).then_some(sources)
    }
}

impl ComAmazonawsOmicsOmicsState {
    /// Apply the terminal status every read set activation job the clock already owed one
    /// by `now_ms` reaches, which is where each of that job's sources leaves the read set it
    /// names readable.
    ///
    /// Called from [`ComAmazonawsOmicsOmicsState::settle`], so no operation can observe a
    /// job the clock has already finished, nor a read set whose activation has not finished
    /// yet. A source finishes exactly when its store still holds the read set it names — an
    /// id no read set of that store carries is the one failure a source can report — and a
    /// read set that finishes is left in the modelled active status, which is what makes its
    /// data readable again.
    pub(super) fn settle_read_set_activations(&mut self, now_ms: i64) {
        let due: Vec<u64> = self
            .read_set_activation_jobs
            .iter()
            .filter(|(_, job)| job.status_due_at_ms.is_some_and(|due| due <= now_ms))
            .map(|(key, _)| *key)
            .collect();
        for key in due {
            // Taken out of the map for the duration: activating a source is a write to the
            // read sets of this same state, and the job goes back under its own key with the
            // outcome of every one of its sources.
            let Some(mut job) = self.read_set_activation_jobs.remove(&key) else {
                continue;
            };
            let completed_at_ms = job.status_due_at_ms.take().unwrap_or(now_ms);
            let (mut activated, mut failed) = (0usize, 0usize);
            for source in &mut job.sources {
                match self.read_set_mut(&job.sequence_store_id, &source.read_set_id) {
                    Some(read_set) => {
                        // The read set this source names is readable: the activation is what
                        // leaves it in the modelled active status, and a read set already in
                        // it stays there.
                        read_set.status = READ_SET_STATUS_ACTIVE.to_string();
                        read_set.status_due_at_ms = None;
                        source.status = READ_SET_ACTIVATION_SOURCE_STATUS_FINISHED.to_string();
                        source.status_message =
                            Some(ACTIVATION_SOURCE_COMPLETED_MESSAGE.to_string());
                        activated += 1;
                    }
                    None => {
                        source.status = READ_SET_ACTIVATION_SOURCE_STATUS_FAILED.to_string();
                        source.status_message =
                            Some(ACTIVATION_SOURCE_READ_SET_ABSENT_MESSAGE.to_string());
                        failed += 1;
                    }
                }
            }
            // The job's own status is what became of its sources: every one activated, none
            // activated (which is what a job that activated nothing is, however many sources
            // it named), or some of each — and the message that status is reported with,
            // under the rule the import jobs of this service follow.
            job.status = match (activated, failed) {
                (0, _) => READ_SET_ACTIVATION_JOB_STATUS_FAILED,
                (_, 0) => READ_SET_ACTIVATION_JOB_STATUS_COMPLETED,
                _ => READ_SET_ACTIVATION_JOB_STATUS_COMPLETED_WITH_FAILURES,
            }
            .to_string();
            job.status_message =
                (failed == 0 && activated > 0).then(|| ACTIVATION_JOB_COMPLETED_MESSAGE.to_string());
            job.completion_time_ms = Some(completed_at_ms);
            self.read_set_activation_jobs.insert(key, job);
        }
    }

    /// The read set activation job the modelled `ActivationJobId` `id` names INSIDE the
    /// sequence store `sequence_store_id`, or `None`.
    ///
    /// A job belongs to the store whose read sets it activates — every job operation names
    /// both ids — so a job id presented under another store resolves to nothing here rather
    /// than reaching that record.
    pub fn read_set_activation_job(
        &self,
        sequence_store_id: &str,
        id: &str,
    ) -> Option<&ReadSetActivationJob> {
        self.read_set_activation_jobs
            .get(&numeric_id(id)?)
            .filter(|job| job.sequence_store_id == sequence_store_id)
    }

    /// Every read set activation job started against `sequence_store_id`, in creation
    /// order: the map's own key order.
    pub fn read_set_activation_jobs_for<'a>(
        &'a self,
        sequence_store_id: &'a str,
    ) -> impl Iterator<Item = (&'a u64, &'a ReadSetActivationJob)> + 'a {
        self.read_set_activation_jobs
            .iter()
            .filter(move |(_, job)| job.sequence_store_id == sequence_store_id)
    }

    /// Mint the next read set activation job id, from [`FIRST_SEQUENCE_STORE_ID`] plus
    /// [`READ_SET_ACTIVATION_JOB_ID_OFFSET`], so every one is the ten-digit decimal the
    /// modelled `ActivationJobId` length admits and no job shares an id with a store, an
    /// upload, a read set, a reference or an import job.
    pub fn next_read_set_activation_job_id(&mut self) -> (u64, String) {
        let key = FIRST_SEQUENCE_STORE_ID
            + READ_SET_ACTIVATION_JOB_ID_OFFSET
            + self.next_read_set_activation_job_id;
        self.next_read_set_activation_job_id += 1;
        (key, key.to_string())
    }
}
