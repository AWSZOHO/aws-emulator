// SPDX-License-Identifier: CC0-1.0

//! The network-migration MAPPING UPDATE job concern of this service's state: the job
//! `StartNetworkMigrationMappingUpdate` records against an execution to apply the caller's
//! modifications to the mappings that execution's mapping run generated, and which
//! `ListNetworkMigrationMappingUpdates` reports.
//!
//! A mapping update job is recorded the way every other job of the pipeline is
//! (`super::network_migration_jobs`): it carries the updates it was started to apply and the
//! instant the work it runs is due to have finished, so its status is READ from the stored
//! instants rather than from a timer, and two reads at the same instant answer the same
//! status.

use std::time::{Duration, SystemTime};

use super::*;

/// The most network migration mapping update jobs this store holds at a time — per account
/// AND in total.
///
/// The emulator's own bound on this growth site, not a claim about any AWS quota: the same
/// reasoning as [`NETWORK_MIGRATION_MAPPING_JOB_QUOTA`]. Whatever records a mapping update
/// job checks
/// [`ComAmazonawsMgnApplicationmigrationserviceState::network_migration_mapping_update_job_store_is_full`]
/// before minting anything and refuses past it with the modelled
/// `ServiceQuotaExceededException`.
pub const NETWORK_MIGRATION_MAPPING_UPDATE_JOB_QUOTA: usize = 1_000;

/// How long the work a mapping update job runs takes before the clock owes its completion.
///
/// The emulator's own span for a transition it owes rather than a figure AWS documents,
/// exactly as [`MAPPING_JOB_DURATION`] is, and never zero: a caller that reads the job
/// straight after starting it still sees the work running.
pub const MAPPING_UPDATE_JOB_DURATION: Duration = Duration::from_secs(3);

/// How the service names the stage's work a mapping update job runs, in the refusals a job
/// in flight words.
pub const MAPPING_UPDATE_JOB_KIND: &str = "mapping update";

/// One stored network migration mapping update job: the run
/// `StartNetworkMigrationMappingUpdate` recorded for one execution of one definition,
/// together with the construct and segment updates it was started to apply.
///
/// The status is NOT stored, for the same reason [`NetworkMigrationMappingJob`]'s is not: it
/// follows from [`Self::completes_at`], so no read has to move it on and two reads at the
/// same instant answer the same status.
#[derive(Debug, Clone)]
pub struct NetworkMigrationMappingUpdateJob {
    pub job_id: String,
    /// The execution this job applies the updates to.
    pub network_migration_execution_id: String,
    /// The definition that execution belongs to.
    pub network_migration_definition_id: String,
    /// The account the job lives in, so one account's jobs are never another's to read.
    pub account_id: String,
    /// The construct updates the request asked this run to apply, exactly as it stated
    /// them: the request's own `constructs`, empty when it named none.
    pub constructs: Vec<StartNetworkMigrationMappingUpdateConstruct>,
    /// The segment updates the request asked this run to apply, likewise.
    pub segments: Vec<StartNetworkMigrationMappingUpdateSegment>,
    pub created_at: SystemTime,
    /// The instant this job's work is due to have finished: until then the job is running,
    /// from then on it has succeeded.
    pub completes_at: SystemTime,
}

impl NetworkMigrationMappingUpdateJob {
    /// The job a mapping update start records: minted for `execution_id` under
    /// `definition_id` in `account_id`, applying `constructs` and `segments`, running from
    /// `at` and due to have finished one [`MAPPING_UPDATE_JOB_DURATION`] later.
    pub fn started(
        job_id: String,
        definition_id: &str,
        execution_id: &str,
        account_id: &str,
        constructs: Vec<StartNetworkMigrationMappingUpdateConstruct>,
        segments: Vec<StartNetworkMigrationMappingUpdateSegment>,
        at: SystemTime,
    ) -> Self {
        Self {
            job_id,
            network_migration_execution_id: execution_id.to_string(),
            network_migration_definition_id: definition_id.to_string(),
            account_id: account_id.to_string(),
            constructs,
            segments,
            created_at: at,
            completes_at: at + MAPPING_UPDATE_JOB_DURATION,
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

    /// Whether this job was started by the same request as one asking for `constructs` and
    /// `segments`: the operation is `@idempotent` and models no idempotency token, so the
    /// updates the request states are the only thing a retry can be recognised by.
    pub fn was_started_for(
        &self,
        constructs: &[StartNetworkMigrationMappingUpdateConstruct],
        segments: &[StartNetworkMigrationMappingUpdateSegment],
    ) -> bool {
        mapping_update_fingerprint(&self.constructs, &self.segments)
            == mapping_update_fingerprint(constructs, segments)
    }

    /// This job as the model's `NetworkMigrationMappingUpdateJobDetails` structure — the
    /// shape `ListNetworkMigrationMappingUpdates` lists — as of `now`.
    ///
    /// `statusDetails` is the job's detail entries, which for a run the emulator carried to
    /// its due instant is the empty list ([`NETWORK_MIGRATION_JOB_NO_STATUS_DETAILS`]).
    pub fn to_shape(&self, now: SystemTime) -> NetworkMigrationMappingUpdateJobDetails {
        NetworkMigrationMappingUpdateJobDetails {
            job_id: Some(self.job_id.clone()),
            network_migration_execution_id: Some(self.network_migration_execution_id.clone()),
            network_migration_definition_id: Some(self.network_migration_definition_id.clone()),
            created_at: Some(to_date_time(self.created_at)),
            ended_at: self.ended_at(now).map(to_date_time),
            status: Some(self.status(now).to_string()),
            status_details: Some(NETWORK_MIGRATION_JOB_NO_STATUS_DETAILS.to_string()),
        }
    }
}

/// What two requests asking for the SAME mapping update have in common: each update in the
/// order it was stated, named by the target it addresses and the operation it performs on
/// it.
///
/// A mapping update addresses a construct or a segment by id (or by the logical id a
/// create in the same request gives it) and performs one of the modelled operation-union
/// members on it, so that pair is what identifies the update a request asks for — and the
/// request's order is kept, since the updates are applied in the order they are stated.
fn mapping_update_fingerprint(
    constructs: &[StartNetworkMigrationMappingUpdateConstruct],
    segments: &[StartNetworkMigrationMappingUpdateSegment],
) -> Vec<String> {
    let mut fingerprint: Vec<String> = segments
        .iter()
        .map(|segment| {
            format!(
                "segment:{}:{}:{}",
                segment.segment_id.as_deref().unwrap_or_default(),
                segment.segment_logical_id.as_deref().unwrap_or_default(),
                segment
                    .operation
                    .as_ref()
                    .map(segment_operation_name)
                    .unwrap_or_default(),
            )
        })
        .collect();
    fingerprint.extend(constructs.iter().map(|construct| {
        format!(
            "construct:{}:{}:{}:{}:{}:{}",
            construct.segment_id.as_deref().unwrap_or_default(),
            construct.segment_logical_id.as_deref().unwrap_or_default(),
            construct.construct_id.as_deref().unwrap_or_default(),
            construct.construct_logical_id.as_deref().unwrap_or_default(),
            construct.construct_type,
            construct
                .operation
                .as_ref()
                .map(construct_operation_name)
                .unwrap_or_default(),
        )
    }));
    fingerprint
}

/// The member name the model gives the `OperationUnion` variant `operation` carries
/// (`smithy_query(query="shape",shape="OperationUnion")` → `members`), which is how a
/// construct update names the operation it performs.
fn construct_operation_name(operation: &OperationUnion) -> &'static str {
    match operation {
        OperationUnion::Merge(_) => "merge",
        OperationUnion::Split(_) => "split",
        OperationUnion::Delete(_) => "delete",
        OperationUnion::Update(_) => "update",
        OperationUnion::updateV2(_) => "updateV2",
        OperationUnion::Create(_) => "create",
    }
}

/// The member name the model gives the `SegmentOperation` variant `operation` carries
/// (`smithy_query(query="shape",shape="SegmentOperation")` → `members`), likewise.
fn segment_operation_name(operation: &SegmentOperation) -> &'static str {
    match operation {
        SegmentOperation::Create(_) => "create",
        SegmentOperation::Update(_) => "update",
        SegmentOperation::Delete(_) => "delete",
    }
}

impl ComAmazonawsMgnApplicationmigrationserviceState {
    /// Every mapping update job recorded for the execution `execution_id` names under
    /// `definition_id` within `account_id`, in creation order. A job of another account, of
    /// another definition or of another execution is not part of this selection.
    pub fn network_migration_mapping_update_jobs_of(
        &self,
        account_id: &str,
        definition_id: &str,
        execution_id: &str,
    ) -> Vec<&NetworkMigrationMappingUpdateJob> {
        self.network_migration_mapping_update_job_order
            .iter()
            .filter_map(|id| self.network_migration_mapping_update_jobs.get(id))
            .filter(|job| {
                job.account_id == account_id
                    && job.network_migration_definition_id == definition_id
                    && job.network_migration_execution_id == execution_id
            })
            .collect()
    }

    /// The mapping update job still running for that execution at `now`, or `None` when none
    /// is: the job a retry of the call that started it answers, and the one a start of
    /// conflicting work conflicts with.
    pub fn running_network_migration_mapping_update_job(
        &self,
        account_id: &str,
        definition_id: &str,
        execution_id: &str,
        now: SystemTime,
    ) -> Option<&NetworkMigrationMappingUpdateJob> {
        self.network_migration_mapping_update_jobs_of(account_id, definition_id, execution_id)
            .into_iter()
            .rev()
            .find(|job| job.is_running(now))
    }

    /// Whether the mapping-update-job store is full: either the account already holds
    /// [`NETWORK_MIGRATION_MAPPING_UPDATE_JOB_QUOTA`] such jobs, or the whole store does.
    /// Checked before a start mints anything, so neither the per-account count nor the total
    /// can be grown past the bound.
    pub fn network_migration_mapping_update_job_store_is_full(&self, account_id: &str) -> bool {
        self.network_migration_mapping_update_jobs.len()
            >= NETWORK_MIGRATION_MAPPING_UPDATE_JOB_QUOTA
            || self
                .network_migration_mapping_update_jobs
                .values()
                .filter(|job| job.account_id == account_id)
                .count()
                >= NETWORK_MIGRATION_MAPPING_UPDATE_JOB_QUOTA
    }

    /// Store a network migration mapping update job, remembering its place in creation
    /// order.
    ///
    /// Answers whether it was stored, exactly as
    /// [`Self::insert_network_migration_mapping_job`] does: a store already at
    /// [`NETWORK_MIGRATION_MAPPING_UPDATE_JOB_QUOTA`] refuses rather than growing past the
    /// bound, and re-storing a known id keeps its place in the creation order rather than
    /// duplicating it.
    pub fn insert_network_migration_mapping_update_job(
        &mut self,
        job: NetworkMigrationMappingUpdateJob,
    ) -> bool {
        let known = self
            .network_migration_mapping_update_jobs
            .contains_key(&job.job_id);
        if !known
            && self.network_migration_mapping_update_jobs.len()
                >= NETWORK_MIGRATION_MAPPING_UPDATE_JOB_QUOTA
        {
            return false;
        }
        if !known {
            self.network_migration_mapping_update_job_order
                .push(job.job_id.clone());
        }
        self.network_migration_mapping_update_jobs
            .insert(job.job_id.clone(), job);
        true
    }

    /// Drop every mapping update job recorded under the definition `definition_id` names
    /// within `account_id`, as removing that definition does for the jobs of every other
    /// stage: nothing stays addressable under a record this store no longer holds.
    pub(super) fn remove_network_migration_mapping_update_jobs_of(
        &mut self,
        account_id: &str,
        definition_id: &str,
    ) {
        let jobs: Vec<String> = self
            .network_migration_mapping_update_jobs
            .values()
            .filter(|job| {
                job.account_id == account_id
                    && job.network_migration_definition_id == definition_id
            })
            .map(|job| job.job_id.clone())
            .collect();
        for job_id in &jobs {
            self.network_migration_mapping_update_jobs.remove(job_id);
        }
        self.network_migration_mapping_update_job_order
            .retain(|id| !jobs.contains(id));
    }
}

/// The modelled refusal for an account already holding
/// [`NETWORK_MIGRATION_MAPPING_UPDATE_JOB_QUOTA`] network migration mapping update jobs, so
/// no further run can be recorded.
pub fn network_migration_mapping_update_job_quota_exceeded(
    account_id: &str,
) -> ServiceQuotaExceededException {
    ServiceQuotaExceededException {
        message: Some(format!(
            "Account {account_id} already holds the maximum of \
             {NETWORK_MIGRATION_MAPPING_UPDATE_JOB_QUOTA} network migration mapping update jobs."
        )),
        code: None,
        resource_id: None,
        resource_type: Some(NETWORK_MIGRATION_EXECUTION_RESOURCE_TYPE.to_string()),
        service_code: Some(ARN_NAMESPACE.to_string()),
        quota_code: None,
        quota_value: i32::try_from(NETWORK_MIGRATION_MAPPING_UPDATE_JOB_QUOTA).ok(),
    }
}
