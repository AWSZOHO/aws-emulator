// SPDX-License-Identifier: CC0-1.0

//! The `NetworkMigrationCodeGenerationJobDetails` structure
//! `ListNetworkMigrationCodeGenerations` lists.
//!
//! WHY THIS SHAPE IS HAND-WRITTEN. A code-generation summary on this service's wire carries
//! a `progress` member — the step list a client learns which generation phase a job reached
//! from — and the Smithy model checked into this crate declares no such member:
//! `smithy_query(query="shape",shape="NetworkMigrationCodeGenerationJobDetails")` lists
//! `jobID`, `networkMigrationExecutionID`, `networkMigrationDefinitionID`, `createdAt`,
//! `endedAt`, `status`, `statusDetails` and
//! `codeGenerationOutputFormatStatusDetailsMap` and stops there. The reasoning, and what
//! this module therefore writes out, are the ones
//! `super::network_migration_mapping_job_details_types` states for the mapping summary:
//! the modelled members keep their model names, their order and their wire form, and the
//! only addition is `progress`, whose structures
//! `super::network_migration_job_progress_types` declares once for every stage.
//!
//! REMOVE the hand-written half when the model is refreshed to a snapshot that declares
//! `progress`: the structure is then a plain `#[smithy_macros::smithy(shape = ...)]` one
//! like every other.

use std::collections::HashMap;

use ::aws_smithy_schema::serde::{
    SerdeError, SerializableStruct, ShapeDeserializer, ShapeSerializer,
};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::DeserializableStruct;
use ::aws_smithy_types::DateTime;

use super::network_migration_job_progress_types::{
    member_schema, structure_schema, NetworkMigrationJobProgress,
};
use super::CodeGenerationOutputFormatStatusDetails;

/// Details about a network migration code generation job, as a code-generation listing
/// reports one: the modelled members, plus the `progress` the wire carries (see the module
/// docs).
#[derive(Debug, Clone, Default)]
pub struct NetworkMigrationCodeGenerationJobDetails {
    pub job_id: Option<String>,
    pub network_migration_execution_id: Option<String>,
    pub network_migration_definition_id: Option<String>,
    pub created_at: Option<DateTime>,
    pub ended_at: Option<DateTime>,
    pub status: Option<String>,
    pub status_details: Option<String>,
    pub code_generation_output_format_status_details_map:
        Option<HashMap<String, CodeGenerationOutputFormatStatusDetails>>,
    pub progress: Option<NetworkMigrationJobProgress>,
}

impl NetworkMigrationCodeGenerationJobDetails {
    const M_JOB_ID: Schema = member_schema!(
        "NetworkMigrationCodeGenerationJobDetails",
        "jobID",
        0,
        String
    );
    const M_EXECUTION_ID: Schema = member_schema!(
        "NetworkMigrationCodeGenerationJobDetails",
        "networkMigrationExecutionID",
        1,
        String
    );
    const M_DEFINITION_ID: Schema = member_schema!(
        "NetworkMigrationCodeGenerationJobDetails",
        "networkMigrationDefinitionID",
        2,
        String
    );
    const M_CREATED_AT: Schema = member_schema!(
        "NetworkMigrationCodeGenerationJobDetails",
        "createdAt",
        3,
        Timestamp
    );
    const M_ENDED_AT: Schema = member_schema!(
        "NetworkMigrationCodeGenerationJobDetails",
        "endedAt",
        4,
        Timestamp
    );
    const M_STATUS: Schema = member_schema!(
        "NetworkMigrationCodeGenerationJobDetails",
        "status",
        5,
        String
    );
    const M_STATUS_DETAILS: Schema = member_schema!(
        "NetworkMigrationCodeGenerationJobDetails",
        "statusDetails",
        6,
        String
    );
    const M_OUTPUT_FORMAT_STATUS_DETAILS_MAP: Schema = member_schema!(
        "NetworkMigrationCodeGenerationJobDetails",
        "codeGenerationOutputFormatStatusDetailsMap",
        7,
        Map
    );
    /// The member the model does not declare; see the module docs.
    const M_PROGRESS: Schema = member_schema!(
        "NetworkMigrationCodeGenerationJobDetails",
        "progress",
        8,
        Structure
    );

    pub const SCHEMA: Schema = structure_schema!(
        "NetworkMigrationCodeGenerationJobDetails",
        [
            &Self::M_JOB_ID,
            &Self::M_EXECUTION_ID,
            &Self::M_DEFINITION_ID,
            &Self::M_CREATED_AT,
            &Self::M_ENDED_AT,
            &Self::M_STATUS,
            &Self::M_STATUS_DETAILS,
            &Self::M_OUTPUT_FORMAT_STATUS_DETAILS_MAP,
            &Self::M_PROGRESS,
        ]
    );
}

/// The structure schema a reader of this shape names, as the generated code names such a
/// static for every other shape of this service.
pub static NETWORK_MIGRATION_CODE_GENERATION_JOB_DETAILS_SCHEMA: &Schema =
    &NetworkMigrationCodeGenerationJobDetails::SCHEMA;

impl SerializableStruct for NetworkMigrationCodeGenerationJobDetails {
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
        if let Some(formats) = self.code_generation_output_format_status_details_map.as_ref() {
            // A map writes each entry as its key followed by its value, which is what the
            // generated code does for this member kind.
            s.write_map(&Self::M_OUTPUT_FORMAT_STATUS_DETAILS_MAP, &|entries| {
                for (format, details) in formats {
                    entries
                        .write_string(&Self::M_OUTPUT_FORMAT_STATUS_DETAILS_MAP, format.as_str())?;
                    entries.write_struct(&Self::M_OUTPUT_FORMAT_STATUS_DETAILS_MAP, details)?;
                }
                Ok(())
            })?;
        }
        if let Some(value) = self.progress.as_ref() {
            s.write_struct(&Self::M_PROGRESS, value)?;
        }
        Ok(())
    }
}

impl DeserializableStruct for NetworkMigrationCodeGenerationJobDetails {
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
                    let mut formats: HashMap<String, CodeGenerationOutputFormatStatusDetails> =
                        HashMap::new();
                    d.read_map(
                        &Self::M_OUTPUT_FORMAT_STATUS_DETAILS_MAP,
                        &mut |format, value| {
                            formats.insert(
                                format,
                                CodeGenerationOutputFormatStatusDetails::deserialize(value)?,
                            );
                            Ok(())
                        },
                    )?;
                    details.code_generation_output_format_status_details_map = Some(formats);
                }
                Some(8) => {
                    details.progress = Some(NetworkMigrationJobProgress::deserialize(d)?);
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(details)
    }
}
