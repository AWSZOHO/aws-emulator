// SPDX-License-Identifier: CC0-1.0

//! The network-migration CODE-GENERATION SEGMENT concern of this service's state: the
//! infrastructure components a code-generation run turns into code, which
//! `ListNetworkMigrationCodeGenerationSegments` reports.
//!
//! A segment is ONE component of the plan the run generated code for. The components are
//! read off the definition the run's execution belongs to: its target network is the one
//! network component every run generates, and each source configuration the definition
//! names is one more component — the same count the mapping stage translates
//! ([`NetworkMigrationMappingJob::segment_count`]). Each component carries one artifact per
//! output format the run generates code in.
//!
//! The segments are recorded WITH the run that generates them (on
//! [`NetworkMigrationCodeGenerationJob`]), so their ids and composition are stored once and
//! every read answers the same records. What follows the clock is only whether the run has
//! generated them yet: a run still in flight has generated nothing, and from the instant its
//! completion is owed its segments are what it generated — read from the run's stored
//! instants exactly as its status is, so no read has to move anything on.

use std::collections::HashSet;
use std::time::SystemTime;

use super::*;
use crate::ops::types::{
    NetworkMigrationCodeGenerationArtifact,
    NetworkMigrationCodeGenerationSegment as NetworkMigrationCodeGenerationSegmentShape,
};

/// One stored code-generation segment: one component of the plan a run generated code for.
///
/// The run it belongs to carries which execution and definition it is of and the instant it
/// was generated at, so the record holds what is the SEGMENT's own: its id, what kind of
/// component it is, the logical name the generated code gives it, the segments it is
/// generated into and the artifacts generated for it.
#[derive(Debug, Clone)]
pub struct NetworkMigrationCodeGenerationSegmentRecord {
    /// The segment's own id, in the model's `SegmentID` form.
    pub segment_id: String,
    /// One of the model's `NetworkMigrationCodeGenerationSegmentType` values
    /// ([`CODE_GENERATION_SEGMENT_TYPE_NETWORK`],
    /// [`CODE_GENERATION_SEGMENT_TYPE_WORKLOAD`],
    /// [`CODE_GENERATION_SEGMENT_TYPE_APPLIANCE`]).
    pub segment_type: String,
    /// The name the generated code gives this component, in the model's `LogicalID` form.
    pub logical_id: String,
    /// The segments this one is generated into: a component deployed into the run's network
    /// names that network's segment, and the network segment itself names none.
    pub referenced_segments: Vec<String>,
    /// The artifacts generated for this component: one per output format the run generates
    /// code in.
    pub artifacts: Vec<NetworkMigrationCodeGenerationArtifactRecord>,
}

/// One stored code-generation artifact: the code generated for one segment in one output
/// format.
///
/// The artifact's `outputS3Configuration` and `checksum` are NOT stored, because this
/// emulator's run writes no object for them: a location no bucket holds an object at, or a
/// hash of bytes nothing wrote, would be a claim about another component's state. Every read
/// reports them absent.
#[derive(Debug, Clone)]
pub struct NetworkMigrationCodeGenerationArtifactRecord {
    /// The artifact's own id, in the model's `NetworkMigrationCodeGenerationArtifactID`
    /// form.
    pub artifact_id: String,
    /// One of the model's `NetworkMigrationCodeGenerationArtifactType` values: the code form
    /// the output format the run was asked for is generated in
    /// ([`code_generation_artifact_type_of`]).
    pub artifact_type: String,
    /// One of the model's `NetworkMigrationCodeGenerationArtifactSubType` values: what the
    /// generated code is, within the run's output ([`code_generation_artifact_sub_type_of`]).
    pub artifact_sub_type: String,
    /// The logical name of the segment this artifact carries the code of.
    pub logical_id: String,
}

impl NetworkMigrationCodeGenerationArtifactRecord {
    /// This artifact as the model's `NetworkMigrationCodeGenerationArtifact` structure,
    /// generated at `generated_at` — the instant the run that generated it completed.
    pub fn to_shape(&self, generated_at: SystemTime) -> NetworkMigrationCodeGenerationArtifact {
        NetworkMigrationCodeGenerationArtifact {
            artifact_id: Some(self.artifact_id.clone()),
            artifact_type: Some(self.artifact_type.clone()),
            artifact_sub_type: Some(self.artifact_sub_type.clone()),
            logical_id: Some(self.logical_id.clone()),
            // See the type's docs: nothing wrote an object, so no location and no hash of
            // one is reported.
            output_s3_configuration: None,
            checksum: None,
            created_at: Some(to_date_time(generated_at)),
        }
    }
}

/// One segment a code-generation run HAS generated, together with the run that generated
/// it: the run carries the execution, the definition and the instant the segment was
/// generated at, which the segment's own record does not repeat.
#[derive(Debug, Clone, Copy)]
pub struct GeneratedCodeGenerationSegment<'a> {
    pub job: &'a NetworkMigrationCodeGenerationJob,
    pub segment: &'a NetworkMigrationCodeGenerationSegmentRecord,
}

impl GeneratedCodeGenerationSegment<'_> {
    /// The segment's id: what a `segmentIDs` filter selects on and what a page's cursor
    /// resumes after.
    pub fn segment_id(&self) -> &str {
        &self.segment.segment_id
    }

    /// This segment as the model's `NetworkMigrationCodeGenerationSegment` structure — the
    /// shape `ListNetworkMigrationCodeGenerationSegments` lists.
    ///
    /// `createdAt` is the instant the run that generated it completed, which is also the
    /// instant from which it is reported at all.
    ///
    /// `mapperSegmentID` is absent: the segment a mapping run would have produced this one
    /// from is a record this service does not keep, and an id that resolves to nothing is
    /// worse than no id.
    pub fn to_shape(&self) -> NetworkMigrationCodeGenerationSegmentShape {
        let generated_at = self.job.completes_at;
        NetworkMigrationCodeGenerationSegmentShape {
            job_id: Some(self.job.job_id.clone()),
            network_migration_execution_id: Some(self.job.network_migration_execution_id.clone()),
            network_migration_definition_id: Some(self.job.network_migration_definition_id.clone()),
            segment_id: Some(self.segment.segment_id.clone()),
            segment_type: Some(self.segment.segment_type.clone()),
            logical_id: Some(self.segment.logical_id.clone()),
            mapper_segment_id: None,
            artifacts: if self.segment.artifacts.is_empty() {
                None
            } else {
                Some(
                    self.segment
                        .artifacts
                        .iter()
                        .map(|artifact| artifact.to_shape(generated_at))
                        .collect(),
                )
            },
            referenced_segments: if self.segment.referenced_segments.is_empty() {
                None
            } else {
                Some(self.segment.referenced_segments.clone())
            },
            created_at: Some(to_date_time(generated_at)),
        }
    }
}

/// The `NetworkMigrationCodeGenerationSegmentType` of the network a run generates: the
/// target network of the definition the run's execution belongs to.
pub const CODE_GENERATION_SEGMENT_TYPE_NETWORK: &str = code_generation_segment_type("NETWORK");

/// The `NetworkMigrationCodeGenerationSegmentType` of a component that carries workloads.
pub const CODE_GENERATION_SEGMENT_TYPE_WORKLOAD: &str = code_generation_segment_type("WORKLOAD");

/// The `NetworkMigrationCodeGenerationSegmentType` of a network appliance component.
pub const CODE_GENERATION_SEGMENT_TYPE_APPLIANCE: &str = code_generation_segment_type("APPLIANCE");

/// The `NetworkMigrationCodeGenerationSegmentType` value the model spells `wanted`,
/// resolved at compile time exactly as a job status is: a name the model does not declare is
/// a compile error, not a wire value no client would recognise.
const fn code_generation_segment_type(wanted: &str) -> &str {
    declared_value(
        crate::ops::types::NETWORK_MIGRATION_CODE_GENERATION_SEGMENT_TYPE_VALUES,
        wanted,
    )
}

/// The `NetworkMigrationCodeGenerationArtifactType` value the model spells `wanted`,
/// likewise.
const fn code_generation_artifact_type(wanted: &str) -> &str {
    declared_value(
        crate::ops::types::NETWORK_MIGRATION_CODE_GENERATION_ARTIFACT_TYPE_VALUES,
        wanted,
    )
}

/// The `NetworkMigrationCodeGenerationArtifactSubType` value the model spells `wanted`,
/// likewise.
const fn code_generation_artifact_sub_type(wanted: &str) -> &str {
    declared_value(
        crate::ops::types::NETWORK_MIGRATION_CODE_GENERATION_ARTIFACT_SUB_TYPE_VALUES,
        wanted,
    )
}

/// The `CodeGenerationOutputFormatType` value the model spells `wanted`, likewise.
const fn code_generation_output_format_type(wanted: &str) -> &str {
    declared_value(
        crate::ops::types::CODE_GENERATION_OUTPUT_FORMAT_TYPE_VALUES,
        wanted,
    )
}

/// The `SourceEnvironment` value the model spells `wanted`, likewise.
const fn source_environment(wanted: &str) -> &str {
    declared_value(crate::ops::types::SOURCE_ENVIRONMENT_VALUES, wanted)
}

/// The entry of `declared` that spells `wanted`, resolved at compile time: the one place the
/// catalogues above check a name against the model's own generated value list.
const fn declared_value(declared: &[&'static str], wanted: &str) -> &'static str {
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
/// traffic manager — rather than an inventory of workloads, so the component generated for
/// such a source is an appliance.
///
/// Source of the value list: the model's `SourceEnvironment` member of `SourceConfiguration`
/// (`smithy_query(query="shape",shape="SourceEnvironment")`), every name below checked
/// against it at compile time. The split is the one the model itself draws for the segments
/// the mapping stage produces, whose `NetworkMigrationMapperSegmentType` is `APPLIANCE` or
/// `WORKLOAD` and nothing else.
const APPLIANCE_SOURCE_ENVIRONMENTS: [&str; 3] = [
    source_environment("FORTIGATE_FIREWALL"),
    source_environment("PALO_ALTO_FIREWALL"),
    source_environment("F5_BIGIP"),
];

/// What kind of component a run generates for a source configuration naming
/// `environment`: an appliance for a source that IS one
/// ([`APPLIANCE_SOURCE_ENVIRONMENTS`]), a workload component for every other.
pub fn code_generation_segment_type_of(environment: &str) -> &'static str {
    if APPLIANCE_SOURCE_ENVIRONMENTS.contains(&environment) {
        CODE_GENERATION_SEGMENT_TYPE_APPLIANCE
    } else {
        CODE_GENERATION_SEGMENT_TYPE_WORKLOAD
    }
}

/// The `NetworkMigrationCodeGenerationArtifactType` the code generated in the output format
/// `output_format` takes, or `None` for a format the model does not declare, which the run
/// generates nothing for.
///
/// Each of the model's `CodeGenerationOutputFormatType` values names the toolchain the code
/// is generated for, and the artifact type names the form that toolchain's code takes: the
/// two CDK levels are CDK TypeScript at that level, Terraform is a Terraform configuration,
/// and a landing-zone deployment is carried by a CloudFormation template.
pub fn code_generation_artifact_type_of(output_format: &str) -> Option<&'static str> {
    const CDK_L1: &str = code_generation_output_format_type("CDK_L1");
    const CDK_L2: &str = code_generation_output_format_type("CDK_L2");
    const TERRAFORM: &str = code_generation_output_format_type("TERRAFORM");
    const LZA: &str = code_generation_output_format_type("LZA");

    match output_format {
        CDK_L1 => Some(code_generation_artifact_type("CDK_TYPESCRIPT")),
        CDK_L2 => Some(code_generation_artifact_type("CDK_L2_TYPESCRIPT")),
        TERRAFORM => Some(code_generation_artifact_type("TERRAFORM_CONFIGURATION")),
        LZA => Some(code_generation_artifact_type("CLOUDFORMATION_TEMPLATE")),
        _ => None,
    }
}

/// What the code generated for a segment of `segment_type` IS within the run's output: the
/// network is the run's own stack, a workload component is an application deployed into it,
/// and an appliance is a stack nested in the network's.
pub fn code_generation_artifact_sub_type_of(segment_type: &str) -> &'static str {
    if segment_type == CODE_GENERATION_SEGMENT_TYPE_NETWORK {
        code_generation_artifact_sub_type("STACK")
    } else if segment_type == CODE_GENERATION_SEGMENT_TYPE_APPLIANCE {
        code_generation_artifact_sub_type("NESTED_STACK")
    } else {
        code_generation_artifact_sub_type("APPLICATION")
    }
}

/// The logical name the generated code gives the network component: the definition's target
/// network, which every run generates exactly one of.
const TARGET_NETWORK_LOGICAL_ID: &str = "TargetNetwork";

/// The logical-name stem of a component generated for a source configuration, followed by
/// that configuration's 1-based place among the definition's — so the names a run generates
/// are distinct and in the model's `LogicalID` form (`^[a-zA-Z][a-zA-Z0-9-]*$`).
const WORKLOAD_LOGICAL_ID_STEM: &str = "Workload";
const APPLIANCE_LOGICAL_ID_STEM: &str = "Appliance";

impl ComAmazonawsMgnApplicationmigrationserviceState {
    /// Every segment the code-generation runs of the execution `execution_id` names under
    /// `definition_id` within `account_id` HAVE generated by `now`, in the order the runs
    /// generated them.
    ///
    /// A run still in flight at `now` has generated nothing, so its segments are not part of
    /// this selection: the code it is generating does not exist yet. A run of another
    /// account, of another definition or of another execution is not either.
    pub fn network_migration_code_generation_segments_of(
        &self,
        account_id: &str,
        definition_id: &str,
        execution_id: &str,
        now: SystemTime,
    ) -> Vec<GeneratedCodeGenerationSegment<'_>> {
        self.network_migration_code_generation_jobs_of(account_id, definition_id, execution_id)
            .into_iter()
            .filter(|job| !job.is_running(now))
            .flat_map(|job| {
                job.segments
                    .iter()
                    .map(move |segment| GeneratedCodeGenerationSegment { job, segment })
            })
            .collect()
    }

    /// The segments a code-generation run generates for a definition whose source
    /// configurations name `source_environments`, generating code in `output_formats`:
    /// one network component for the definition's target network, and one component per
    /// source configuration, each with one artifact per output format.
    ///
    /// Called where the run is RECORDED, so the ids and the composition are stored with it:
    /// every later read of the run's segments answers the same records, and nothing is
    /// computed per read.
    pub fn generated_code_generation_segments(
        &self,
        source_environments: &[String],
        output_formats: &[String],
    ) -> Vec<NetworkMigrationCodeGenerationSegmentRecord> {
        let mut minted: HashSet<String> = HashSet::new();
        let network_segment_id = self.fresh_code_generation_id(&mut minted);
        let network_artifacts = self.generated_artifacts(
            &mut minted,
            CODE_GENERATION_SEGMENT_TYPE_NETWORK,
            TARGET_NETWORK_LOGICAL_ID,
            output_formats,
        );
        let mut segments = vec![NetworkMigrationCodeGenerationSegmentRecord {
            segment_id: network_segment_id.clone(),
            segment_type: CODE_GENERATION_SEGMENT_TYPE_NETWORK.to_string(),
            logical_id: TARGET_NETWORK_LOGICAL_ID.to_string(),
            // The network is what the other components are generated INTO, so it is
            // generated into none of them.
            referenced_segments: Vec::new(),
            artifacts: network_artifacts,
        }];

        for (index, environment) in source_environments.iter().enumerate() {
            let segment_type = code_generation_segment_type_of(environment);
            let stem = if segment_type == CODE_GENERATION_SEGMENT_TYPE_APPLIANCE {
                APPLIANCE_LOGICAL_ID_STEM
            } else {
                WORKLOAD_LOGICAL_ID_STEM
            };
            let logical_id = format!("{stem}-{place}", place = index.saturating_add(1));
            let segment_id = self.fresh_code_generation_id(&mut minted);
            let artifacts =
                self.generated_artifacts(&mut minted, segment_type, &logical_id, output_formats);
            segments.push(NetworkMigrationCodeGenerationSegmentRecord {
                segment_id,
                segment_type: segment_type.to_string(),
                logical_id,
                // Every component of the plan is generated into the run's network.
                referenced_segments: vec![network_segment_id.clone()],
                artifacts,
            });
        }
        segments
    }

    /// The artifacts generated for one segment: one per output format the model declares
    /// among `output_formats`, each in the form that format's toolchain takes.
    fn generated_artifacts(
        &self,
        minted: &mut HashSet<String>,
        segment_type: &str,
        logical_id: &str,
        output_formats: &[String],
    ) -> Vec<NetworkMigrationCodeGenerationArtifactRecord> {
        let sub_type = code_generation_artifact_sub_type_of(segment_type);
        output_formats
            .iter()
            .filter_map(|format| code_generation_artifact_type_of(format))
            .map(|artifact_type| NetworkMigrationCodeGenerationArtifactRecord {
                artifact_id: self.fresh_code_generation_id(minted),
                artifact_type: artifact_type.to_string(),
                artifact_sub_type: sub_type.to_string(),
                logical_id: logical_id.to_string(),
            })
            .collect()
    }

    /// A fresh uuid-shaped id for a segment or an artifact that neither the store nor this
    /// run's own records already hold: the form the model's `SegmentID` and
    /// `NetworkMigrationCodeGenerationArtifactID` patterns both require.
    fn fresh_code_generation_id(&self, minted: &mut HashSet<String>) -> String {
        loop {
            let candidate = mint_uuid_shaped_id();
            if minted.contains(&candidate) || self.holds_code_generation_segment_id(&candidate) {
                continue;
            }
            minted.insert(candidate.clone());
            return candidate;
        }
    }

    /// Whether any stored run already holds `candidate` as a segment or an artifact id.
    fn holds_code_generation_segment_id(&self, candidate: &str) -> bool {
        self.network_migration_code_generation_jobs
            .values()
            .any(|job| {
                job.segments.iter().any(|segment| {
                    segment.segment_id == candidate
                        || segment
                            .artifacts
                            .iter()
                            .any(|artifact| artifact.artifact_id == candidate)
                })
            })
    }
}
