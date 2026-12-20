// SPDX-License-Identifier: CC0-1.0

//! The per-step PROGRESS a network-migration job reports, and the hand-written schema
//! helpers the details shapes that carry it are built with.
//!
//! WHY THESE SHAPES ARE HAND-WRITTEN. A job summary on this service's wire carries a
//! `progress` member — the step list a client learns which step of its stage a job reached
//! from, and how many of the run's segments are done — and the Smithy model checked into
//! this crate declares no such member on any of the job details shapes
//! (`smithy_query(query="shape",shape="NetworkMigrationMappingJobDetails")` and
//! `…shape="NetworkMigrationCodeGenerationJobDetails"` list the ids, the instants, the
//! status and the status details and stop there). The model a crate is generated from is a
//! SNAPSHOT of the API and the live wire has moved past it here, so neither the member nor
//! the structures under it can be written through the schema
//! `#[smithy_macros::smithy(shape = ...)]` emits.
//!
//! So this module declares those structures and the three things the macro would have
//! emitted for them — one member schema per member, the structure schema naming them in
//! member order, and the `SerializableStruct` / `DeserializableStruct` pair — and lends the
//! two macros that write such a schema out to the details modules that carry the member
//! (`super::network_migration_mapping_job_details_types`,
//! `super::network_migration_code_generation_job_details_types`).
//!
//! ONE progress shape serves every stage of the pipeline: the member carries the same two
//! structures whichever job reports it, and which STEPS a job reports is the stage's own
//! (see `crate::state::network_migration_job_progress`).
//!
//! REMOVE the hand-written half when the model is refreshed to a snapshot that declares
//! `progress`: each details structure is then a plain
//! `#[smithy_macros::smithy(shape = ...)]` one like every other.
//! `tests/all/network_migration_pipeline_progress.rs` pins the wire form either way.
//!
//! WHAT IS DELIBERATELY ABSENT. Constraint traits (`@length`, `@pattern`): the validating
//! walk that enforces them runs on operation INPUTS only, and these structures are
//! output-only, so a captured constraint would be inert here. A timestamp format: every
//! `Timestamp` member of this service is written in the date-time form the service answers,
//! supplied at the body codec `crate::service` installs for a member schema that declares
//! none. `@jsonName`: no member here declares one, so each member's wire name IS its member
//! name.

use ::aws_smithy_schema::serde::{
    SerdeError, SerializableStruct, ShapeDeserializer, ShapeSerializer,
};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::DeserializableStruct;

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
        ::aws_smithy_schema::Schema::new_struct(
            ::aws_smithy_schema::ShapeId::from_static(
                concat!("com.amazonaws.mgn#", $local),
                "com.amazonaws.mgn",
                $local,
            ),
            ::aws_smithy_schema::ShapeType::Structure,
            &[$($member,)+],
        )
    };
}

pub(super) use {member_schema, structure_schema};

/// How far a network-migration job has got: how many steps its run has, and each of them.
#[derive(Debug, Clone, Default)]
pub struct NetworkMigrationJobProgress {
    pub total_step_count: Option<i32>,
    pub steps: Option<Vec<NetworkMigrationJobProgressStep>>,
}

/// One step of a job's run: its name, its status, and — for a step that works on the run's
/// segments — the segment counts of that work.
#[derive(Debug, Clone, Default)]
pub struct NetworkMigrationJobProgressStep {
    pub name: Option<String>,
    pub status: Option<String>,
    pub total_segment_count: Option<i32>,
    pub running_segment_count: Option<i32>,
    pub succeeded_segment_count: Option<i32>,
    pub failed_segment_count: Option<i32>,
}

impl NetworkMigrationJobProgress {
    const M_TOTAL_STEP_COUNT: Schema = member_schema!(
        "NetworkMigrationJobProgress",
        "totalStepCount",
        0,
        Integer
    );
    const M_STEPS: Schema = member_schema!("NetworkMigrationJobProgress", "steps", 1, List);

    pub const SCHEMA: Schema = structure_schema!(
        "NetworkMigrationJobProgress",
        [&Self::M_TOTAL_STEP_COUNT, &Self::M_STEPS]
    );
}

/// The structure schema a reader of this shape names, as the generated code names such a
/// static for every other shape of this service.
pub static NETWORK_MIGRATION_JOB_PROGRESS_SCHEMA: &Schema = &NetworkMigrationJobProgress::SCHEMA;

impl SerializableStruct for NetworkMigrationJobProgress {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        if let Some(value) = self.total_step_count {
            s.write_integer(&Self::M_TOTAL_STEP_COUNT, value)?;
        }
        if let Some(steps) = self.steps.as_ref() {
            // A list of structures writes each element against the ELEMENT shape's own
            // schema, which is what the generated code does for this member kind.
            s.write_list(&Self::M_STEPS, &|elements| {
                for step in steps {
                    elements.write_struct(&NetworkMigrationJobProgressStep::SCHEMA, step)?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}

impl DeserializableStruct for NetworkMigrationJobProgress {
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
                        steps.push(NetworkMigrationJobProgressStep::deserialize(element)?);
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

impl NetworkMigrationJobProgressStep {
    const M_NAME: Schema = member_schema!("NetworkMigrationJobProgressStep", "name", 0, String);
    const M_STATUS: Schema =
        member_schema!("NetworkMigrationJobProgressStep", "status", 1, String);
    const M_TOTAL_SEGMENT_COUNT: Schema = member_schema!(
        "NetworkMigrationJobProgressStep",
        "totalSegmentCount",
        2,
        Integer
    );
    const M_RUNNING_SEGMENT_COUNT: Schema = member_schema!(
        "NetworkMigrationJobProgressStep",
        "runningSegmentCount",
        3,
        Integer
    );
    const M_SUCCEEDED_SEGMENT_COUNT: Schema = member_schema!(
        "NetworkMigrationJobProgressStep",
        "succeededSegmentCount",
        4,
        Integer
    );
    const M_FAILED_SEGMENT_COUNT: Schema = member_schema!(
        "NetworkMigrationJobProgressStep",
        "failedSegmentCount",
        5,
        Integer
    );

    pub const SCHEMA: Schema = structure_schema!(
        "NetworkMigrationJobProgressStep",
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

impl SerializableStruct for NetworkMigrationJobProgressStep {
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

impl DeserializableStruct for NetworkMigrationJobProgressStep {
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
                    step.failed_segment_count =
                        Some(d.read_integer(&Self::M_FAILED_SEGMENT_COUNT)?);
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(step)
    }
}
