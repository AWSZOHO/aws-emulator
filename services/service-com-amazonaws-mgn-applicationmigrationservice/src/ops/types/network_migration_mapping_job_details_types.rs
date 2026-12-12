// SPDX-License-Identifier: CC0-1.0

//! The `NetworkMigrationMappingJobDetails` structure `ListNetworkMigrationMappings` lists,
//! and the per-step PROGRESS a mapping job reports beside it.
//!
//! WHY THIS SHAPE IS HAND-WRITTEN. A mapping summary on this service's wire carries a
//! `progress` member — the step list a client learns which mapping step a job reached from,
//! and how many segments translated — and the Smithy model checked into this crate declares
//! no such member: `smithy_query(query="shape",shape="NetworkMigrationMappingJobDetails")`
//! lists `jobID`, `networkMigrationExecutionID`, `networkMigrationDefinitionID`,
//! `createdAt`, `endedAt`, `status` and `statusDetails` and stops there. The model a crate
//! is generated from is a SNAPSHOT of the API and the live wire has moved past it here, so
//! the member cannot be a field of a shape `#[smithy_macros::smithy(shape = ...)]` builds
//! and cannot be written through the schema that macro emits.
//!
//! So this module declares the structure and the three things the macro would have emitted
//! for it — one member schema per member, the structure schema naming them in the model's
//! member order, and the `SerializableStruct` / `DeserializableStruct` pair — with the extra
//! member among them. The modelled members keep their model names, their order and their
//! wire form; the only addition is `progress` and the two structures it is built from,
//! which the model declares nowhere and which therefore carry ids of this service's
//! namespace that no modelled shape uses.
//!
//! REMOVE the hand-written half when the model is refreshed to a snapshot that declares
//! `progress`: the structure is then a plain `#[smithy_macros::smithy(shape = ...)]` one
//! like every other. `tests/all/network_migration_pipeline_progress.rs` pins the wire form
//! either way.
//!
//! WHAT IS DELIBERATELY ABSENT. Constraint traits (`@length`, `@pattern`): the validating
//! walk that enforces them runs on operation INPUTS only, and this structure is
//! output-only, so a captured constraint would be inert here. A timestamp format: every
//! `Timestamp` member of this service is written in the date-time form the service answers,
//! supplied at the body codec `crate::service` installs for a member schema that declares
//! none. `@jsonName`: no member here declares one, so each member's wire name IS its
//! member name.

use ::aws_smithy_schema::serde::{
    SerdeError, SerializableStruct, ShapeDeserializer, ShapeSerializer,
};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType};
use ::aws_smithy_schema_server::DeserializableStruct;
use ::aws_smithy_types::DateTime;

/// One member schema, exactly as the generated code emits one: the member's absolute id
/// (`<namespace>#<Shape>$<member>`), its shape type, its wire name and its position in the
/// structure's member list, which is the index the read walk dispatches on.
macro_rules! member_schema {
    ($local:literal, $wire:literal, $index:literal, $kind:ident) => {
        ::aws_smithy_schema::Schema::new_member(
            ::aws_smithy_schema::ShapeId::from_static(
                concat!("com.amazonaws.mgn#", $local, "$", $wire),
                "com.amazonaws.mgn",
                $wire,
            ),
            ::aws_smithy_schema::ShapeType::$kind,
            $wire,
            $index,
        )
    };
}

/// One structure schema, likewise: the shape's own absolute id and its members in order.
macro_rules! structure_schema {
    ($local:literal, [$($member:expr),+ $(,)?]) => {
        Schema::new_struct(
            ShapeId::from_static(
                concat!("com.amazonaws.mgn#", $local),
                "com.amazonaws.mgn",
                $local,
            ),
            ShapeType::Structure,
            &[$($member,)+],
        )
    };
}

/// Details about a network migration mapping job, as a mapping listing reports one: the
/// modelled members, plus the `progress` the wire carries (see the module docs).
#[derive(Debug, Clone, Default)]
pub struct NetworkMigrationMappingJobDetails {
    pub job_id: Option<String>,
    pub network_migration_execution_id: Option<String>,
    pub network_migration_definition_id: Option<String>,
    pub created_at: Option<DateTime>,
    pub ended_at: Option<DateTime>,
    pub status: Option<String>,
    pub status_details: Option<String>,
    pub progress: Option<NetworkMigrationMappingJobProgress>,
}

/// How far a mapping job has got: how many steps its run has, and each of them.
#[derive(Debug, Clone, Default)]
pub struct NetworkMigrationMappingJobProgress {
    pub total_step_count: Option<i32>,
    pub steps: Option<Vec<NetworkMigrationMappingJobProgressStep>>,
}

/// One step of a mapping job's run: its name, its status, and — for the step that
/// translates the source network into segments — the segment counts of that work.
#[derive(Debug, Clone, Default)]
pub struct NetworkMigrationMappingJobProgressStep {
    pub name: Option<String>,
    pub status: Option<String>,
    pub total_segment_count: Option<i32>,
    pub running_segment_count: Option<i32>,
    pub succeeded_segment_count: Option<i32>,
    pub failed_segment_count: Option<i32>,
}

impl NetworkMigrationMappingJobDetails {
    const M_JOB_ID: Schema =
        member_schema!("NetworkMigrationMappingJobDetails", "jobID", 0, String);
    const M_EXECUTION_ID: Schema = member_schema!(
        "NetworkMigrationMappingJobDetails",
        "networkMigrationExecutionID",
        1,
        String
    );
    const M_DEFINITION_ID: Schema = member_schema!(
        "NetworkMigrationMappingJobDetails",
        "networkMigrationDefinitionID",
        2,
        String
    );
    const M_CREATED_AT: Schema =
        member_schema!("NetworkMigrationMappingJobDetails", "createdAt", 3, Timestamp);
    const M_ENDED_AT: Schema =
        member_schema!("NetworkMigrationMappingJobDetails", "endedAt", 4, Timestamp);
    const M_STATUS: Schema =
        member_schema!("NetworkMigrationMappingJobDetails", "status", 5, String);
    const M_STATUS_DETAILS: Schema = member_schema!(
        "NetworkMigrationMappingJobDetails",
        "statusDetails",
        6,
        String
    );
    /// The member the model does not declare; see the module docs.
    const M_PROGRESS: Schema = member_schema!(
        "NetworkMigrationMappingJobDetails",
        "progress",
        7,
        Structure
    );

    pub const SCHEMA: Schema = structure_schema!(
        "NetworkMigrationMappingJobDetails",
        [
            &Self::M_JOB_ID,
            &Self::M_EXECUTION_ID,
            &Self::M_DEFINITION_ID,
            &Self::M_CREATED_AT,
            &Self::M_ENDED_AT,
            &Self::M_STATUS,
            &Self::M_STATUS_DETAILS,
            &Self::M_PROGRESS,
        ]
    );
}

/// The structure schema a reader of this shape names, as the generated code names such a
/// static for every other shape of this service.
pub static NETWORK_MIGRATION_MAPPING_JOB_DETAILS_SCHEMA: &Schema =
    &NetworkMigrationMappingJobDetails::SCHEMA;

impl SerializableStruct for NetworkMigrationMappingJobDetails {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        if let Some(value) = self.job_id.as_deref() {
            s.write_string(&Self::M_JOB_ID, value)?;
        }
        if let Some(value) = self.network_migration_execution_id.as_deref() {
            s.write_string(&Self::M_EXECUTION_ID, value)?;
        }
        if let Some(value) = self.network_migration_definition_id.as_deref() {
            s.write_string(&Self::M_DEFINITION_ID, value)?;
        }
        if let Some(value) = self.created_at.as_ref() {
            s.write_timestamp(&Self::M_CREATED_AT, value)?;
        }
        if let Some(value) = self.ended_at.as_ref() {
            s.write_timestamp(&Self::M_ENDED_AT, value)?;
        }
        if let Some(value) = self.status.as_deref() {
            s.write_string(&Self::M_STATUS, value)?;
        }
        if let Some(value) = self.status_details.as_deref() {
            s.write_string(&Self::M_STATUS_DETAILS, value)?;
        }
        if let Some(value) = self.progress.as_ref() {
            s.write_struct(&Self::M_PROGRESS, value)?;
        }
        Ok(())
    }
}

impl DeserializableStruct for NetworkMigrationMappingJobDetails {
    fn deserialize(d: &mut dyn ShapeDeserializer) -> Result<Self, SerdeError> {
        let mut details = Self::default();
        d.read_struct(&Self::SCHEMA, &mut |member, d| {
            match member.member_index() {
                Some(0) => details.job_id = Some(d.read_string(&Self::M_JOB_ID)?),
                Some(1) => {
                    details.network_migration_execution_id =
                        Some(d.read_string(&Self::M_EXECUTION_ID)?);
                }
                Some(2) => {
                    details.network_migration_definition_id =
                        Some(d.read_string(&Self::M_DEFINITION_ID)?);
                }
                Some(3) => details.created_at = Some(d.read_timestamp(&Self::M_CREATED_AT)?),
                Some(4) => details.ended_at = Some(d.read_timestamp(&Self::M_ENDED_AT)?),
                Some(5) => details.status = Some(d.read_string(&Self::M_STATUS)?),
                Some(6) => {
                    details.status_details = Some(d.read_string(&Self::M_STATUS_DETAILS)?);
                }
                Some(7) => {
                    details.progress = Some(NetworkMigrationMappingJobProgress::deserialize(d)?);
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(details)
    }
}

impl NetworkMigrationMappingJobProgress {
    const M_TOTAL_STEP_COUNT: Schema = member_schema!(
        "NetworkMigrationMappingJobProgress",
        "totalStepCount",
        0,
        Integer
    );
    const M_STEPS: Schema =
        member_schema!("NetworkMigrationMappingJobProgress", "steps", 1, List);

    pub const SCHEMA: Schema = structure_schema!(
        "NetworkMigrationMappingJobProgress",
        [&Self::M_TOTAL_STEP_COUNT, &Self::M_STEPS]
    );
}

impl SerializableStruct for NetworkMigrationMappingJobProgress {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        if let Some(value) = self.total_step_count {
            s.write_integer(&Self::M_TOTAL_STEP_COUNT, value)?;
        }
        if let Some(steps) = self.steps.as_ref() {
            // A list of structures writes each element against the ELEMENT shape's own
            // schema, which is what the generated code does for this member kind.
            s.write_list(&Self::M_STEPS, &|elements| {
                for step in steps {
                    elements
                        .write_struct(&NetworkMigrationMappingJobProgressStep::SCHEMA, step)?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}

impl DeserializableStruct for NetworkMigrationMappingJobProgress {
    fn deserialize(d: &mut dyn ShapeDeserializer) -> Result<Self, SerdeError> {
        let mut progress = Self::default();
        d.read_struct(&Self::SCHEMA, &mut |member, d| {
            match member.member_index() {
                Some(0) => {
                    progress.total_step_count = Some(d.read_integer(&Self::M_TOTAL_STEP_COUNT)?);
                }
                Some(1) => {
                    let mut steps = Vec::new();
                    d.read_list(&Self::M_STEPS, &mut |element| {
                        steps.push(NetworkMigrationMappingJobProgressStep::deserialize(element)?);
                        Ok(())
                    })?;
                    progress.steps = Some(steps);
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(progress)
    }
}

impl NetworkMigrationMappingJobProgressStep {
    const M_NAME: Schema =
        member_schema!("NetworkMigrationMappingJobProgressStep", "name", 0, String);
    const M_STATUS: Schema =
        member_schema!("NetworkMigrationMappingJobProgressStep", "status", 1, String);
    const M_TOTAL_SEGMENT_COUNT: Schema = member_schema!(
        "NetworkMigrationMappingJobProgressStep",
        "totalSegmentCount",
        2,
        Integer
    );
    const M_RUNNING_SEGMENT_COUNT: Schema = member_schema!(
        "NetworkMigrationMappingJobProgressStep",
        "runningSegmentCount",
        3,
        Integer
    );
    const M_SUCCEEDED_SEGMENT_COUNT: Schema = member_schema!(
        "NetworkMigrationMappingJobProgressStep",
        "succeededSegmentCount",
        4,
        Integer
    );
    const M_FAILED_SEGMENT_COUNT: Schema = member_schema!(
        "NetworkMigrationMappingJobProgressStep",
        "failedSegmentCount",
        5,
        Integer
    );

    pub const SCHEMA: Schema = structure_schema!(
        "NetworkMigrationMappingJobProgressStep",
        [
            &Self::M_NAME,
            &Self::M_STATUS,
            &Self::M_TOTAL_SEGMENT_COUNT,
            &Self::M_RUNNING_SEGMENT_COUNT,
            &Self::M_SUCCEEDED_SEGMENT_COUNT,
            &Self::M_FAILED_SEGMENT_COUNT,
        ]
    );
}

impl SerializableStruct for NetworkMigrationMappingJobProgressStep {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        if let Some(value) = self.name.as_deref() {
            s.write_string(&Self::M_NAME, value)?;
        }
        if let Some(value) = self.status.as_deref() {
            s.write_string(&Self::M_STATUS, value)?;
        }
        if let Some(value) = self.total_segment_count {
            s.write_integer(&Self::M_TOTAL_SEGMENT_COUNT, value)?;
        }
        if let Some(value) = self.running_segment_count {
            s.write_integer(&Self::M_RUNNING_SEGMENT_COUNT, value)?;
        }
        if let Some(value) = self.succeeded_segment_count {
            s.write_integer(&Self::M_SUCCEEDED_SEGMENT_COUNT, value)?;
        }
        if let Some(value) = self.failed_segment_count {
            s.write_integer(&Self::M_FAILED_SEGMENT_COUNT, value)?;
        }
        Ok(())
    }
}

impl DeserializableStruct for NetworkMigrationMappingJobProgressStep {
    fn deserialize(d: &mut dyn ShapeDeserializer) -> Result<Self, SerdeError> {
        let mut step = Self::default();
        d.read_struct(&Self::SCHEMA, &mut |member, d| {
            match member.member_index() {
                Some(0) => step.name = Some(d.read_string(&Self::M_NAME)?),
                Some(1) => step.status = Some(d.read_string(&Self::M_STATUS)?),
                Some(2) => {
                    step.total_segment_count = Some(d.read_integer(&Self::M_TOTAL_SEGMENT_COUNT)?);
                }
                Some(3) => {
                    step.running_segment_count =
                        Some(d.read_integer(&Self::M_RUNNING_SEGMENT_COUNT)?);
                }
                Some(4) => {
                    step.succeeded_segment_count =
                        Some(d.read_integer(&Self::M_SUCCEEDED_SEGMENT_COUNT)?);
                }
                Some(5) => {
                    step.failed_segment_count = Some(d.read_integer(&Self::M_FAILED_SEGMENT_COUNT)?);
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(step)
    }
}
