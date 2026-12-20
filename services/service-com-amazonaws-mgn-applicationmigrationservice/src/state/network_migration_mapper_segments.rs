// SPDX-License-Identifier: CC0-1.0

//! The network-migration MAPPER SEGMENT concern of this service's state: the segments the
//! mapping stage translates a definition's sources into, which
//! `ListNetworkMigrationMapperSegments` reports.
//!
//! A mapper segment is ONE logical grouping of the network resources that migrate together:
//! the mapping run translates one segment per source configuration the definition names,
//! which is exactly the work the run's translating step reports the segment counts of
//! ([`NetworkMigrationMappingJob::progress`]). What kind of grouping it is follows from the
//! source environment it was translated from — a network appliance, or an inventory of
//! workloads.
//!
//! The segments are recorded WITH the run that translates them (on
//! [`NetworkMigrationMappingJob`]), so their ids and composition are stored once and every
//! read answers the same records. What follows the clock is only whether the run has
//! translated them yet: a run still in flight has translated nothing, and from the instant
//! its completion is owed its segments are what it translated — read from the run's stored
//! instants exactly as its status is, so no read has to move anything on.

use std::collections::HashSet;
use std::time::SystemTime;

use super::*;
use crate::ops::types::UpdateNetworkMigrationMapperSegmentOutput as NetworkMigrationMapperSegmentShape;

/// One stored mapper segment: one grouping of the network resources a mapping run
/// translated out of the definition's sources.
///
/// The run it belongs to carries which execution, definition and account it is of and the
/// instant it was translated at, so the record holds what is the SEGMENT's own: its id, what
/// kind of grouping it is and the name the generated code gives it.
#[derive(Debug, Clone)]
pub struct NetworkMigrationMapperSegmentRecord {
    /// The segment's own id, in the model's `SegmentID` form.
    pub segment_id: String,
    /// One of the model's `NetworkMigrationMapperSegmentType` values
    /// ([`MAPPER_SEGMENT_TYPE_WORKLOAD`], [`MAPPER_SEGMENT_TYPE_APPLIANCE`]).
    pub segment_type: String,
    /// The segment's name, in the model's `SegmentName` form.
    pub name: String,
    /// The name the infrastructure code gives this grouping, in the model's `LogicalID`
    /// form.
    pub logical_id: String,
}

/// One segment a mapping run HAS translated, together with the run that translated it: the
/// run carries the execution, the definition, the account and the instant the segment was
/// translated at, which the segment's own record does not repeat.
#[derive(Debug, Clone, Copy)]
pub struct TranslatedMapperSegment<'a> {
    pub job: &'a NetworkMigrationMappingJob,
    pub segment: &'a NetworkMigrationMapperSegmentRecord,
}

impl TranslatedMapperSegment<'_> {
    /// The segment's id: what a `segmentIDs` filter selects on and what a page's cursor
    /// resumes after.
    pub fn segment_id(&self) -> &str {
        &self.segment.segment_id
    }

    /// This segment as the model's `NetworkMigrationMapperSegment` structure — the shape
    /// `ListNetworkMigrationMapperSegments` lists.
    ///
    /// `createdAt` is the instant the run that translated it completed, which is also the
    /// instant from which it is reported at all, and `updatedAt` is that same instant while
    /// nothing has changed the segment since.
    ///
    /// `targetAccount` is the account the run ran in: that is the account this emulator
    /// deploys the migration into, so it is read off the run rather than guessed at.
    ///
    /// `description`, `checksum`, `outputS3Configuration`, `scopeTags` and
    /// `referencedSegments` are absent. The mapping run wrote no object for the segment, so
    /// a location nothing holds an object at and a hash of bytes nothing wrote would both be
    /// claims about another component's state; nothing describes, scopes or links one
    /// grouping to another either, and an empty claim is worse than no claim.
    pub fn to_shape(&self) -> NetworkMigrationMapperSegmentShape {
        let translated_at = self.job.completes_at;
        NetworkMigrationMapperSegmentShape {
            job_id: Some(self.job.job_id.clone()),
            network_migration_execution_id: Some(self.job.network_migration_execution_id.clone()),
            network_migration_definition_id: Some(self.job.network_migration_definition_id.clone()),
            segment_id: Some(self.segment.segment_id.clone()),
            segment_type: Some(self.segment.segment_type.clone()),
            name: Some(self.segment.name.clone()),
            description: None,
            logical_id: Some(self.segment.logical_id.clone()),
            checksum: None,
            output_s3_configuration: None,
            created_at: Some(to_date_time(translated_at)),
            updated_at: Some(to_date_time(translated_at)),
            scope_tags: None,
            target_account: Some(self.job.account_id.clone()),
            referenced_segments: None,
        }
    }
}

/// The `NetworkMigrationMapperSegmentType` of a grouping that carries workloads.
pub const MAPPER_SEGMENT_TYPE_WORKLOAD: &str = mapper_segment_type("WORKLOAD");

/// The `NetworkMigrationMapperSegmentType` of a network appliance grouping.
pub const MAPPER_SEGMENT_TYPE_APPLIANCE: &str = mapper_segment_type("APPLIANCE");

/// The `NetworkMigrationMapperSegmentType` value the model spells `wanted`, resolved at
/// compile time exactly as a job status is: a name the model does not declare is a compile
/// error, not a wire value no client would recognise.
const fn mapper_segment_type(wanted: &str) -> &str {
    declared(
        crate::ops::types::NETWORK_MIGRATION_MAPPER_SEGMENT_TYPE_VALUES,
        wanted,
    )
}

/// The `SourceEnvironment` value the model spells `wanted`, likewise.
const fn source_environment(wanted: &str) -> &str {
    declared(crate::ops::types::SOURCE_ENVIRONMENT_VALUES, wanted)
}

/// The entry of `declared` that spells `wanted`, resolved at compile time: the one place the
/// catalogues above check a name against the model's own generated value list.
const fn declared(declared: &[&'static str], wanted: &str) -> &'static str {
    let mut index = 0;
    while index < declared.len() {
        if same_ascii(declared[index], wanted) {
            return declared[index];
        }
        index += 1;
    }
    panic!("the model declares no such value")
}

/// The `SourceEnvironment` values that describe a network APPLIANCE — a firewall or a
/// traffic manager — rather than an inventory of workloads, so the grouping translated out
/// of such a source is an appliance.
///
/// Source of the value list: the model's `sourceEnvironment` member of `SourceConfiguration`
/// (`smithy_query(query="shape",shape="SourceEnvironment")`), every name below checked
/// against it at compile time. The split is the one the model itself draws for the segments
/// this stage produces, whose `NetworkMigrationMapperSegmentType` is `APPLIANCE` or
/// `WORKLOAD` and nothing else.
const APPLIANCE_SOURCE_ENVIRONMENTS: [&str; 3] = [
    source_environment("FORTIGATE_FIREWALL"),
    source_environment("PALO_ALTO_FIREWALL"),
    source_environment("F5_BIGIP"),
];

/// Whether a source configuration naming `environment` describes a network appliance
/// ([`APPLIANCE_SOURCE_ENVIRONMENTS`]) rather than an inventory of workloads.
///
/// The one split of the source environments the pipeline draws: the mapping stage's segment
/// type and the kind of component the code-generation stage then generates for it are both
/// this answer.
pub fn source_environment_is_appliance(environment: &str) -> bool {
    APPLIANCE_SOURCE_ENVIRONMENTS.contains(&environment)
}

/// What kind of grouping the mapping run translates a source configuration naming
/// `environment` into: an appliance for a source that IS one, a workload grouping for every
/// other.
pub fn mapper_segment_type_of(environment: &str) -> &'static str {
    if source_environment_is_appliance(environment) {
        MAPPER_SEGMENT_TYPE_APPLIANCE
    } else {
        MAPPER_SEGMENT_TYPE_WORKLOAD
    }
}

/// The stem of a translated segment's name and logical name, followed by that source
/// configuration's 1-based place among the definition's — so the names one run translates
/// are distinct, in the model's `SegmentName` (`^[^\s\x00]( *[^\s\x00])*$`) and `LogicalID`
/// (`^[a-zA-Z][a-zA-Z0-9-]*$`) forms.
const WORKLOAD_SEGMENT_STEM: &str = "Workload";
const APPLIANCE_SEGMENT_STEM: &str = "Appliance";

impl ComAmazonawsMgnApplicationmigrationserviceState {
    /// Every segment the mapping runs of the execution `execution_id` names under
    /// `definition_id` within `account_id` HAVE translated by `now`, in the order the runs
    /// translated them.
    ///
    /// A run still in flight at `now` has translated nothing, so its segments are not part
    /// of this selection: the groupings it is translating do not exist yet. A run of another
    /// account, of another definition or of another execution is not either.
    pub fn network_migration_mapper_segments_of(
        &self,
        account_id: &str,
        definition_id: &str,
        execution_id: &str,
        now: SystemTime,
    ) -> Vec<TranslatedMapperSegment<'_>> {
        self.network_migration_mapping_jobs_of(account_id, definition_id, execution_id)
            .into_iter()
            .filter(|job| !job.is_running(now))
            .flat_map(|job| {
                job.segments
                    .iter()
                    .map(move |segment| TranslatedMapperSegment { job, segment })
            })
            .collect()
    }

    /// The segments a mapping run translates for a definition whose source configurations
    /// name `source_environments`: one grouping per source configuration, of the kind that
    /// source environment gives it.
    ///
    /// Called where the run is RECORDED, so the ids and the composition are stored with it:
    /// every later read of the run's segments answers the same records, and nothing is
    /// computed per read.
    pub fn translated_mapper_segments(
        &self,
        source_environments: &[String],
    ) -> Vec<NetworkMigrationMapperSegmentRecord> {
        let mut minted: HashSet<String> = HashSet::new();
        source_environments
            .iter()
            .enumerate()
            .map(|(index, environment)| {
                let segment_type = mapper_segment_type_of(environment);
                let stem = if segment_type == MAPPER_SEGMENT_TYPE_APPLIANCE {
                    APPLIANCE_SEGMENT_STEM
                } else {
                    WORKLOAD_SEGMENT_STEM
                };
                let place = index.saturating_add(1);
                NetworkMigrationMapperSegmentRecord {
                    segment_id: self.fresh_mapper_segment_id(&mut minted),
                    segment_type: segment_type.to_string(),
                    name: format!("{stem} {place}"),
                    logical_id: format!("{stem}-{place}"),
                }
            })
            .collect()
    }

    /// A fresh uuid-shaped id for a segment that neither the store nor this run's own
    /// records already hold: the form the model's `SegmentID` pattern requires.
    fn fresh_mapper_segment_id(&self, minted: &mut HashSet<String>) -> String {
        loop {
            let candidate = mint_uuid_shaped_id();
            if minted.contains(&candidate) || self.holds_mapper_segment_id(&candidate) {
                continue;
            }
            minted.insert(candidate.clone());
            return candidate;
        }
    }

    /// Whether any stored mapping run already holds `candidate` as a segment id.
    fn holds_mapper_segment_id(&self, candidate: &str) -> bool {
        self.network_migration_mapping_jobs
            .values()
            .any(|job| job.segments.iter().any(|s| s.segment_id == candidate))
    }
}
