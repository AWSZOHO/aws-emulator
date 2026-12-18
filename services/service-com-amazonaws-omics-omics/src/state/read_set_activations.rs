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
//! still holds the read set it names, the read set it names is the one left in the modelled
//! active status, and what that source REPORTS is read off the state that read set stood in
//! when the activation reached it — a read set that was already readable needed no
//! activation, and the source says so instead of claiming work this job did not do.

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

/// The `statusMessage` one SOURCE of such a job carries once the read set it names was
/// restored BY this job, worded the same way: fixed text naming that source's own outcome.
pub const ACTIVATION_SOURCE_COMPLETED_MESSAGE: &str = IMPORT_SOURCE_COMPLETED_MESSAGE;

/// The `statusMessage` one SOURCE carries when the read set it names needed no activation:
/// the read set was already readable, or already being made readable, when the job reached
/// it, so nothing was restored for it.
///
/// Fixed text for that outcome class — it states the condition that made the activation
/// unnecessary and takes nothing from the request or from state — inside the modelled
/// `JobStatusMessage` length (1..127).
pub const ACTIVATION_SOURCE_NO_ACTIVATION_NEEDED_MESSAGE: &str =
    "No activation needed as read set is already in ACTIVATING or ACTIVE state.";

/// The `ReadSetStatus` values an activation finds nothing to do in: the status a readable
/// read set carries, and the one a read set already being made readable carries.
/// Source: `smithy_query(query="shape",shape="ReadSetStatus")` -> ACTIVATING | ACTIVE |
/// ARCHIVED | DELETED | DELETING | PROCESSING_UPLOAD | UPLOAD_FAILED.
pub const READ_SET_STATUSES_NEEDING_NO_ACTIVATION: &[&str] =
    &[READ_SET_STATUS_ACTIVATING, READ_SET_STATUS_ACTIVE];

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
    /// What became of this source: the fixed wording of a source whose read set this job
    /// restored, of one whose read set needed no activation, or the condition that stopped
    /// one that finished neither way.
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

impl ReadSet {
    /// Whether an activation that reaches this read set has data to restore for it.
    ///
    /// An activation makes archived read set data readable again, so the read sets it has
    /// work to do on are the ones not already readable: a read set in one of
    /// [`READ_SET_STATUSES_NEEDING_NO_ACTIVATION`] is left exactly as it stands.
    pub fn needs_activation(&self) -> bool {
        !READ_SET_STATUSES_NEEDING_NO_ACTIVATION.contains(&self.status.as_str())
    }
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
    /// read set whose data is still archived is left in the modelled active status, which is
    /// what makes that data readable again. A read set that already stands in one of
    /// [`READ_SET_STATUSES_NEEDING_NO_ACTIVATION`] is left untouched and its source reports
    /// that no activation was needed, so the per-source message tells a caller whether this
    /// job actually restored anything.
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
                        // What this source established is read off the state of the read set
                        // it names AT THE INSTANT the activation reaches it: a read set that
                        // still has archived data is left in the modelled active status by
                        // this job, and one already readable (or already being made
                        // readable) had nothing for this job to restore and stays as it
                        // stands. Either way the source finished — the message is what says
                        // which of the two happened.
                        let restored = read_set.needs_activation();
                        if restored {
                            read_set.status = READ_SET_STATUS_ACTIVE.to_string();
                            read_set.status_due_at_ms = None;
                        }
                        source.status = READ_SET_ACTIVATION_SOURCE_STATUS_FINISHED.to_string();
                        source.status_message = Some(
                            if restored {
                                ACTIVATION_SOURCE_COMPLETED_MESSAGE
                            } else {
                                ACTIVATION_SOURCE_NO_ACTIVATION_NEEDED_MESSAGE
                            }
                            .to_string(),
                        );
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

    /// Mint the next read set activation job id, from this emulator's ten-digit minting
    /// origin ([`MintOrigin::storage_base`]) plus [`READ_SET_ACTIVATION_JOB_ID_OFFSET`], so
    /// every one is the ten-digit decimal the modelled `ActivationJobId` length admits and
    /// no job shares an id with a store, an upload, a read set, a reference or an import
    /// job.
    pub fn next_read_set_activation_job_id(&mut self) -> (u64, String) {
        let key = self.mint.storage_base()
            + READ_SET_ACTIVATION_JOB_ID_OFFSET
            + self.next_read_set_activation_job_id;
        self.next_read_set_activation_job_id += 1;
        (key, key.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sequence store every read set of these rows belongs to, and the store the job is
    /// started against: a `SequenceStoreId`-shaped decimal.
    const STORE: &str = "1234567890";

    /// One row: a source of the job, the status the read set it names stands in when the
    /// activation reaches it, and what that source must then report.
    struct Row {
        case: &'static str,
        /// The `ReadSetStatus` the read set carries beforehand; `None` for an id the store
        /// holds no read set under.
        before: Option<&'static str>,
        /// The status it must carry afterwards, for a row whose store holds the read set.
        after: Option<&'static str>,
        source_status: &'static str,
        source_message: &'static str,
    }

    /// RULE: each source of a read set activation job reports what became of the ONE read
    /// set it names, read off that read set's state when the activation reached it — a read
    /// set whose data was still archived is restored and says so, one already readable (or
    /// already being made readable) says no activation was needed, and an id the store holds
    /// no read set under fails.
    ///
    /// The rows differ along what the rule generalises over: the `ReadSetStatus` the read
    /// set stood in, covering both entries of
    /// [`READ_SET_STATUSES_NEEDING_NO_ACTIVATION`] and the archived status an activation
    /// exists for, plus an id no read set carries.
    #[test]
    fn a_source_reports_the_state_the_read_set_stood_in_when_the_activation_reached_it() {
        let rows = [
            Row {
                case: "a read set whose data is still archived",
                before: Some(READ_SET_STATUS_ARCHIVED),
                after: Some(READ_SET_STATUS_ACTIVE),
                source_status: READ_SET_ACTIVATION_SOURCE_STATUS_FINISHED,
                source_message: ACTIVATION_SOURCE_COMPLETED_MESSAGE,
            },
            Row {
                case: "a read set that is already readable",
                before: Some(READ_SET_STATUS_ACTIVE),
                after: Some(READ_SET_STATUS_ACTIVE),
                source_status: READ_SET_ACTIVATION_SOURCE_STATUS_FINISHED,
                source_message: ACTIVATION_SOURCE_NO_ACTIVATION_NEEDED_MESSAGE,
            },
            Row {
                case: "a read set already being made readable",
                before: Some(READ_SET_STATUS_ACTIVATING),
                after: Some(READ_SET_STATUS_ACTIVATING),
                source_status: READ_SET_ACTIVATION_SOURCE_STATUS_FINISHED,
                source_message: ACTIVATION_SOURCE_NO_ACTIVATION_NEEDED_MESSAGE,
            },
            Row {
                case: "an id the store holds no read set under",
                before: None,
                after: None,
                source_status: READ_SET_ACTIVATION_SOURCE_STATUS_FAILED,
                source_message: ACTIVATION_SOURCE_READ_SET_ABSENT_MESSAGE,
            },
        ];

        // One job naming every row's read set, so each source is graded on its OWN read set
        // inside one settle rather than on the job it belongs to.
        let mut state = ComAmazonawsOmicsOmicsState::default();
        let now_ms = 1_700_000_000_000;
        let mut named: Vec<String> = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            let read_set_id = format!("20000000{:02}", index + 1);
            if let Some(before) = row.before {
                state.read_sets.insert(
                    numeric_id(&read_set_id).expect("the row's read set id is a decimal"),
                    ReadSet {
                        id: read_set_id.clone(),
                        sequence_store_id: STORE.to_string(),
                        status: before.to_string(),
                        ..Default::default()
                    },
                );
            }
            named.push(read_set_id);
        }
        state.read_set_activation_jobs.insert(
            7_000_000_001,
            ReadSetActivationJob {
                id: "7000000001".to_string(),
                sequence_store_id: STORE.to_string(),
                status: READ_SET_ACTIVATION_JOB_STATUS_SUBMITTED.to_string(),
                creation_time_ms: now_ms,
                status_due_at_ms: Some(now_ms),
                sources: named
                    .iter()
                    .map(|read_set_id| ReadSetActivationSource {
                        read_set_id: read_set_id.clone(),
                        status: READ_SET_ACTIVATION_SOURCE_STATUS_NOT_STARTED.to_string(),
                        status_message: None,
                    })
                    .collect(),
                ..Default::default()
            },
        );

        state.settle_read_set_activations(now_ms);

        let job = state
            .read_set_activation_job(STORE, "7000000001")
            .expect("the settled job is still held by its store");
        for (row, source) in rows.iter().zip(&job.sources) {
            assert_eq!(
                source.status, row.source_status,
                "case {:?}: expected source status {:?}, got {:?}",
                row.case, row.source_status, source.status
            );
            assert_eq!(
                source.status_message.as_deref(),
                Some(row.source_message),
                "case {:?}: expected source statusMessage {:?}, got {:?}",
                row.case,
                row.source_message,
                source.status_message
            );
        }
        for (row, read_set_id) in rows.iter().zip(&named) {
            let actual = state.read_set(STORE, read_set_id).map(|set| set.status.clone());
            assert_eq!(
                actual.as_deref(),
                row.after,
                "case {:?}: expected read set {read_set_id} to stand {:?} once the activation \
                 settled, got {actual:?}",
                row.case,
                row.after
            );
        }
    }
}
