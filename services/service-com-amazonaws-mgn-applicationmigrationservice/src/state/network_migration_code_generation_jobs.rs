// SPDX-License-Identifier: CC0-1.0

//! The network-migration CODE-GENERATION job concern of this service's state: the run
//! `StartNetworkMigrationCodeGeneration` records against an execution once that execution's
//! mapping has produced something to generate code from.
//!
//! A code-generation job is recorded the way every other job of the pipeline is
//! (`super::network_migration_jobs`): it carries the instant the work it runs is due to
//! have finished, so its status is READ from the stored instants rather than from a timer,
//! and the execution it runs under reports the code-generation stage from the moment the run
//! starts and reports that run as having succeeded once that instant passes.

use std::time::{Duration, SystemTime};

use super::*;

/// The most network migration code generation jobs this store holds at a time — per account
/// AND in total.
///
/// The emulator's own bound on this growth site, not a claim about any AWS quota: the same
/// reasoning as [`NETWORK_MIGRATION_MAPPING_JOB_QUOTA`]. Whatever records a code-generation
/// job checks
/// [`ComAmazonawsMgnApplicationmigrationserviceState::network_migration_code_generation_job_store_is_full`]
/// before minting anything and refuses past it with the modelled
/// `ServiceQuotaExceededException`.
pub const NETWORK_MIGRATION_CODE_GENERATION_JOB_QUOTA: usize = 1_000;

/// How long the code-generation work a job runs takes before the clock owes its completion.
///
/// The emulator's own span for a transition it owes rather than a figure AWS documents,
/// exactly as [`MAPPING_JOB_DURATION`] is, and never zero: a caller that reads the execution
/// straight after starting the run still sees the work running.
pub const CODE_GENERATION_JOB_DURATION: Duration = Duration::from_secs(3);

/// How the service names the stage's work a code-generation job runs, in the refusals a job
/// in flight words.
pub const CODE_GENERATION_JOB_KIND: &str = "code generation";

/// One stored network migration code generation job: the run
/// `StartNetworkMigrationCodeGeneration` recorded for one execution of one definition.
///
/// The status is NOT stored, for the same reason [`NetworkMigrationMappingJob`]'s is not: it
/// follows from [`Self::completes_at`], so no read has to move it on and two reads at the
/// same instant answer the same status.
#[derive(Debug, Clone)]
pub struct NetworkMigrationCodeGenerationJob {
    pub job_id: String,
    /// The execution this job runs the code-generation stage of.
    pub network_migration_execution_id: String,
    /// The definition that execution belongs to.
    pub network_migration_definition_id: String,
    /// The account the job lives in, so one account's jobs are never another's to read.
    pub account_id: String,
    /// The request's `codeGenerationOutputFormatTypes`: the formats the run generates code
    /// in, empty when the request named none.
    pub output_format_types: Vec<String>,
    /// The components this run generates code for, recorded with the run itself: one per
    /// source configuration the definition names, which is what the execution's mapping
    /// stage translated (see `super::network_migration_code_generation_segments`). Stored
    /// rather than computed per read, so two reads answer the same segments, and reported
    /// only once the run's completion is owed — until then it has generated nothing.
    pub segments: Vec<NetworkMigrationCodeGenerationSegmentRecord>,
    pub created_at: SystemTime,
    /// The instant this job's work is due to have finished: until then the job is running,
    /// from then on it has succeeded.
    pub completes_at: SystemTime,
}

impl NetworkMigrationCodeGenerationJob {
    /// The job a code-generation start records: minted for `execution_id` under
    /// `definition_id` in `account_id`, generating `output_format_types` for `segments`,
    /// running from `at` and due to have finished one [`CODE_GENERATION_JOB_DURATION`]
    /// later.
    pub fn started(
        job_id: String,
        definition_id: &str,
        execution_id: &str,
        account_id: &str,
        output_format_types: Vec<String>,
        segments: Vec<NetworkMigrationCodeGenerationSegmentRecord>,
        at: SystemTime,
    ) -> Self {
        Self {
            job_id,
            network_migration_execution_id: execution_id.to_string(),
            network_migration_definition_id: definition_id.to_string(),
            account_id: account_id.to_string(),
            output_format_types,
            segments,
            created_at: at,
            completes_at: at + CODE_GENERATION_JOB_DURATION,
        }
    }

    /// Whether this job's work is still running at `now`: the clock has not reached the
    /// instant its completion is owed at.
    pub fn is_running(&self, now: SystemTime) -> bool {
        now < self.completes_at
    }

    /// This job's `status` at `now`: one of the model's `NetworkMigrationJobStatus` values,
    /// read from the stored instants.
    pub fn status(&self, now: SystemTime) -> &'static str {
        if self.is_running(now) {
            NETWORK_MIGRATION_JOB_STATUS_STARTED
        } else {
            NETWORK_MIGRATION_JOB_STATUS_SUCCEEDED
        }
    }

    /// The instant this job ended, or `None` while its work is still running.
    pub fn ended_at(&self, now: SystemTime) -> Option<SystemTime> {
        if self.is_running(now) {
            None
        } else {
            Some(self.completes_at)
        }
    }

    /// Whether this job was started by the same request as one naming `output_format_types`:
    /// the operation is `@idempotent` and models no idempotency token, so the request's own
    /// members are the only thing a retry can be recognised by.
    pub fn was_started_for(&self, output_format_types: &[String]) -> bool {
        self.output_format_types == output_format_types
    }

    /// This job as the model's `NetworkMigrationCodeGenerationJobDetails` structure — the
    /// shape `ListNetworkMigrationCodeGenerations` lists — as of `now`.
    ///
    /// `statusDetails` is the job's detail entries, which for a run the emulator carried to
    /// its due instant is the empty list
    /// ([`NETWORK_MIGRATION_JOB_NO_STATUS_DETAILS`]), and
    /// `codeGenerationOutputFormatStatusDetailsMap` reports one entry per output format the
    /// run generates code in: each one has succeeded once the run has, and is absent from
    /// the map while the run is still going, since nothing has been generated for it yet.
    /// `progress` is where the run has got to ([`Self::progress`]).
    pub fn to_shape(&self, now: SystemTime) -> NetworkMigrationCodeGenerationJobDetails {
        let generated = !self.is_running(now);
        let formats: std::collections::HashMap<String, CodeGenerationOutputFormatStatusDetails> =
            if generated {
                self.output_format_types
                    .iter()
                    .map(|format| {
                        (
                            format.clone(),
                            CodeGenerationOutputFormatStatusDetails {
                                status: Some(CODE_GENERATION_OUTPUT_FORMAT_SUCCEEDED.to_string()),
                                // A format the run generated without incident has no
                                // detail entries to report, so the member is absent
                                // rather than carrying an empty list of them.
                                status_detail_list: None,
                            },
                        )
                    })
                    .collect()
            } else {
                std::collections::HashMap::new()
            };
        NetworkMigrationCodeGenerationJobDetails {
            job_id: Some(self.job_id.clone()),
            network_migration_execution_id: Some(self.network_migration_execution_id.clone()),
            network_migration_definition_id: Some(self.network_migration_definition_id.clone()),
            created_at: Some(to_date_time(self.created_at)),
            ended_at: self.ended_at(now).map(to_date_time),
            status: Some(self.status(now).to_string()),
            status_details: Some(NETWORK_MIGRATION_JOB_NO_STATUS_DETAILS.to_string()),
            code_generation_output_format_status_details_map: if formats.is_empty() {
                None
            } else {
                Some(formats)
            },
            progress: Some(self.progress(now)),
        }
    }

    /// Where this run has got to at `now`: the steps of the CODE-GENERATION stage's own
    /// pipeline for the output formats it generates
    /// ([`code_generation_job_steps`]), each with the status its share of the run's span
    /// gives it, derived from this job's stored instants and record by the one component
    /// every stage's progress is built by ([`network_migration_job_progress`]).
    ///
    /// The segments the counters count are the components this run generates code for, the
    /// ones recorded with the run itself ([`Self::segments`]).
    pub fn progress(&self, now: SystemTime) -> NetworkMigrationJobProgress {
        network_migration_job_progress(
            &code_generation_job_steps(&self.output_format_types),
            self.created_at,
            self.completes_at,
            self.segments.len(),
            now,
        )
    }
}

/// The `CodeGenerationOutputFormatStatus` an output format carries once the run that
/// generates it has succeeded, taken from the model's own generated value list
/// (`CODE_GENERATION_OUTPUT_FORMAT_STATUS_VALUES`: `SUCCEEDED` | `FAILED`).
const CODE_GENERATION_OUTPUT_FORMAT_SUCCEEDED: &str = code_generation_output_format_status("SUCCEEDED");

/// The `CodeGenerationOutputFormatStatus` value the model spells `wanted`, resolved at
/// compile time exactly as [`super::network_migration_jobs`] resolves a job status: a name
/// the model does not declare is a compile error, not a wire value no client would
/// recognise.
const fn code_generation_output_format_status(wanted: &str) -> &str {
    let declared = crate::ops::types::CODE_GENERATION_OUTPUT_FORMAT_STATUS_VALUES;
    let mut index = 0;
    while index < declared.len() {
        if same_ascii(declared[index], wanted) {
            return declared[index];
        }
        index += 1;
    }
    panic!("the model declares no such CodeGenerationOutputFormatStatus")
}

impl ComAmazonawsMgnApplicationmigrationserviceState {
    /// Every code-generation job recorded for the execution `execution_id` names under
    /// `definition_id` within `account_id`, in creation order. A job of another account, of
    /// another definition or of another execution is not part of this selection.
    pub fn network_migration_code_generation_jobs_of(
        &self,
        account_id: &str,
        definition_id: &str,
        execution_id: &str,
    ) -> Vec<&NetworkMigrationCodeGenerationJob> {
        self.network_migration_code_generation_job_order
            .iter()
            .filter_map(|id| self.network_migration_code_generation_jobs.get(id))
            .filter(|job| {
                job.account_id == account_id
                    && job.network_migration_definition_id == definition_id
                    && job.network_migration_execution_id == execution_id
            })
            .collect()
    }

    /// The code-generation job still running for that execution at `now`, or `None` when
    /// none is: the job a retry of the call that started it answers, and the one a start of
    /// conflicting work conflicts with.
    pub fn running_network_migration_code_generation_job(
        &self,
        account_id: &str,
        definition_id: &str,
        execution_id: &str,
        now: SystemTime,
    ) -> Option<&NetworkMigrationCodeGenerationJob> {
        self.network_migration_code_generation_jobs_of(account_id, definition_id, execution_id)
            .into_iter()
            .rev()
            .find(|job| job.is_running(now))
    }

    /// Whether the code-generation-job store is full: either the account already holds
    /// [`NETWORK_MIGRATION_CODE_GENERATION_JOB_QUOTA`] such jobs, or the whole store does.
    /// Checked before a start mints anything, so neither the per-account count nor the total
    /// can be grown past the bound.
    pub fn network_migration_code_generation_job_store_is_full(&self, account_id: &str) -> bool {
        self.network_migration_code_generation_jobs.len()
            >= NETWORK_MIGRATION_CODE_GENERATION_JOB_QUOTA
            || self
                .network_migration_code_generation_jobs
                .values()
                .filter(|job| job.account_id == account_id)
                .count()
                >= NETWORK_MIGRATION_CODE_GENERATION_JOB_QUOTA
    }

    /// Store a network migration code generation job, remembering its place in creation
    /// order.
    ///
    /// Answers whether it was stored, exactly as
    /// [`Self::insert_network_migration_mapping_job`] does: a store already at
    /// [`NETWORK_MIGRATION_CODE_GENERATION_JOB_QUOTA`] refuses rather than growing past the
    /// bound, and re-storing a known id keeps its place in the creation order rather than
    /// duplicating it.
    pub fn insert_network_migration_code_generation_job(
        &mut self,
        job: NetworkMigrationCodeGenerationJob,
    ) -> bool {
        let known = self
            .network_migration_code_generation_jobs
            .contains_key(&job.job_id);
        if !known
            && self.network_migration_code_generation_jobs.len()
                >= NETWORK_MIGRATION_CODE_GENERATION_JOB_QUOTA
        {
            return false;
        }
        if !known {
            self.network_migration_code_generation_job_order
                .push(job.job_id.clone());
        }
        self.network_migration_code_generation_jobs
            .insert(job.job_id.clone(), job);
        true
    }

    /// Drop every code-generation job recorded under the definition `definition_id` names
    /// within `account_id`, as removing that definition does for the jobs of every other
    /// stage: nothing stays addressable under a record this store no longer holds.
    pub(super) fn remove_network_migration_code_generation_jobs_of(
        &mut self,
        account_id: &str,
        definition_id: &str,
    ) {
        let jobs: Vec<String> = self
            .network_migration_code_generation_jobs
            .values()
            .filter(|job| {
                job.account_id == account_id
                    && job.network_migration_definition_id == definition_id
            })
            .map(|job| job.job_id.clone())
            .collect();
        for job_id in &jobs {
            self.network_migration_code_generation_jobs.remove(job_id);
        }
        self.network_migration_code_generation_job_order
            .retain(|id| !jobs.contains(id));
    }
}

/// The modelled refusal for an account already holding
/// [`NETWORK_MIGRATION_CODE_GENERATION_JOB_QUOTA`] network migration code generation jobs,
/// so no further run can be recorded.
pub fn network_migration_code_generation_job_quota_exceeded(
    account_id: &str,
) -> ServiceQuotaExceededException {
    ServiceQuotaExceededException {
        message: Some(format!(
            "Account {account_id} already holds the maximum of \
             {NETWORK_MIGRATION_CODE_GENERATION_JOB_QUOTA} network migration code generation \
             jobs."
        )),
        code: None,
        resource_id: None,
        resource_type: Some(NETWORK_MIGRATION_EXECUTION_RESOURCE_TYPE.to_string()),
        service_code: Some(ARN_NAMESPACE.to_string()),
        quota_code: None,
        quota_value: i32::try_from(NETWORK_MIGRATION_CODE_GENERATION_JOB_QUOTA).ok(),
    }
}
