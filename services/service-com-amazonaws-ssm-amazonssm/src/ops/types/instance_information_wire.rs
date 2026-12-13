// SPDX-License-Identifier: CC0-1.0

//! The `InstanceInformation` a managed-node report answers with, and the two members of it
//! the on-disk model does not declare.
//!
//! WHY THIS MODULE EXISTS. `#[smithy_macros::smithy(shape = ...)]` derives a structure's
//! `Schema`, its serializer and its deserializer from the on-disk model's member list, and it
//! admits EXACTLY that list: a Rust field with no member behind it is a compile error, so a
//! member the service really reports but the model omits cannot be declared through the derive
//! at all. Systems Manager reports the Availability Zone a managed node runs in on every node
//! it holds for an Amazon EC2 instance — by NAME and by the zone's own ID, the pair Amazon EC2
//! reports for that instance — and `smithy_query(query="shape", shape="InstanceInformation")`
//! declares neither, so this module emits for `InstanceInformation` the same items the derive
//! emits: one member schema per member (index = its position in the member list), the struct
//! `SCHEMA` naming them in that order, the `INSTANCE_INFORMATION_SCHEMA` static and the
//! `SerializableStruct`/`DeserializableStruct` pair. It is the same arrangement this crate
//! already makes for the members its own model omits on a command ([`super::command_wire`]).
//!
//! The model's own members keep the indices and the order the model gives them (the order
//! `smithy_query` lists them in); the two it does not declare are appended LAST, with their
//! shape ids in a namespace of their own ([`RECORDED_NAMESPACE`]), so they can neither claim to
//! be modelled nor collide with members the model may declare later — a model refresh only has
//! to move them into place and put the derive back. The ids never leave the process: the codec
//! writes a member's NAME as the key.
//!
//! WHAT IS DELIBERATELY ABSENT, for the same reason the derive's own output would be inert
//! here: the constraint traits (the validating walk runs on operation INPUTS only, and this
//! structure is output-only, which is also why `@sensitive` on `IPAddress` has nothing to hide
//! here), the `@http` chain (baked on only for an operation's input) and `@jsonName` (no member
//! here declares one: each one's wire name IS its member name).
//!
//! Nothing here decides a VALUE: every member is written from what the stored node holds
//! (`crate::state::ManagedNodeRecord::to_instance_information`).

use ::aws_smithy_schema::serde::{
    SerdeError, SerializableStruct, ShapeDeserializer, ShapeSerializer,
};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType};
use ::aws_smithy_schema_server::DeserializableStruct;
use ::aws_smithy_types::DateTime;

use super::InstanceAggregatedAssociationOverview;

/// The namespace the members the on-disk model does not declare sit in: NOT this service's
/// own, so a hand-written member can never be mistaken for a modelled one.
const RECORDED_NAMESPACE: &str = "com.amazonaws.ssm.recorded";

/// One managed node, as every report of the nodes a Region holds answers it.
///
/// The first twenty-two members are `com.amazonaws.ssm#InstanceInformation`'s, in the model's
/// member order. The two after them are the zone members Systems Manager reports beyond the
/// published model.
#[derive(Debug, Clone, Default)]
pub struct InstanceInformation {
    pub instance_id: Option<String>,
    pub ping_status: Option<String>,
    pub last_ping_date_time: Option<DateTime>,
    pub agent_version: Option<String>,
    pub is_latest_version: Option<bool>,
    pub platform_type: Option<String>,
    pub platform_name: Option<String>,
    pub platform_version: Option<String>,
    pub activation_id: Option<String>,
    pub iam_role: Option<String>,
    pub registration_date: Option<DateTime>,
    pub resource_type: Option<String>,
    pub name: Option<String>,
    pub ip_address: Option<String>,
    pub computer_name: Option<String>,
    pub association_status: Option<String>,
    pub last_association_execution_date: Option<DateTime>,
    pub last_successful_association_execution_date: Option<DateTime>,
    pub association_overview: Option<InstanceAggregatedAssociationOverview>,
    pub source_id: Option<String>,
    pub source_type: Option<String>,
    pub source_location: Option<String>,
    /// The NAME of the Availability Zone the node runs in, which is the zone its own instance
    /// is placed in. Unset for a node that runs in none — a hybrid node, which runs outside an
    /// Availability Zone altogether.
    pub availability_zone: Option<String>,
    /// The ID of that same zone, the other half of the pair Amazon EC2 reports for a zone.
    pub availability_zone_id: Option<String>,
}

/// One member this service's model DOES declare: its shape id in the service's own namespace,
/// its shape type, its wire name and its index in the member list — the member schema the
/// derive would emit for it.
macro_rules! modelled_member {
    ($wire:literal, $shape_type:expr, $index:literal) => {
        Schema::new_member(
            ShapeId::from_static(
                concat!("com.amazonaws.ssm#InstanceInformation$", $wire),
                "com.amazonaws.ssm",
                $wire,
            ),
            $shape_type,
            $wire,
            $index,
        )
    };
}

/// One member the model does NOT declare, in [`RECORDED_NAMESPACE`] so it cannot be mistaken
/// for a modelled one.
macro_rules! recorded_member {
    ($wire:literal, $shape_type:expr, $index:literal) => {
        Schema::new_member(
            ShapeId::from_static(
                concat!("com.amazonaws.ssm.recorded#InstanceInformation$", $wire),
                RECORDED_NAMESPACE,
                $wire,
            ),
            $shape_type,
            $wire,
            $index,
        )
    };
}

impl InstanceInformation {
    pub const M_INSTANCE_ID: Schema = modelled_member!("InstanceId", ShapeType::String, 0);
    pub const M_PING_STATUS: Schema = modelled_member!("PingStatus", ShapeType::String, 1);
    pub const M_LAST_PING_DATE_TIME: Schema =
        modelled_member!("LastPingDateTime", ShapeType::Timestamp, 2);
    pub const M_AGENT_VERSION: Schema = modelled_member!("AgentVersion", ShapeType::String, 3);
    pub const M_IS_LATEST_VERSION: Schema =
        modelled_member!("IsLatestVersion", ShapeType::Boolean, 4);
    pub const M_PLATFORM_TYPE: Schema = modelled_member!("PlatformType", ShapeType::String, 5);
    pub const M_PLATFORM_NAME: Schema = modelled_member!("PlatformName", ShapeType::String, 6);
    pub const M_PLATFORM_VERSION: Schema =
        modelled_member!("PlatformVersion", ShapeType::String, 7);
    pub const M_ACTIVATION_ID: Schema = modelled_member!("ActivationId", ShapeType::String, 8);
    pub const M_IAM_ROLE: Schema = modelled_member!("IamRole", ShapeType::String, 9);
    pub const M_REGISTRATION_DATE: Schema =
        modelled_member!("RegistrationDate", ShapeType::Timestamp, 10);
    pub const M_RESOURCE_TYPE: Schema = modelled_member!("ResourceType", ShapeType::String, 11);
    pub const M_NAME: Schema = modelled_member!("Name", ShapeType::String, 12);
    pub const M_IP_ADDRESS: Schema = modelled_member!("IPAddress", ShapeType::String, 13);
    pub const M_COMPUTER_NAME: Schema = modelled_member!("ComputerName", ShapeType::String, 14);
    pub const M_ASSOCIATION_STATUS: Schema =
        modelled_member!("AssociationStatus", ShapeType::String, 15);
    pub const M_LAST_ASSOCIATION_EXECUTION_DATE: Schema =
        modelled_member!("LastAssociationExecutionDate", ShapeType::Timestamp, 16);
    pub const M_LAST_SUCCESSFUL_ASSOCIATION_EXECUTION_DATE: Schema = modelled_member!(
        "LastSuccessfulAssociationExecutionDate",
        ShapeType::Timestamp,
        17
    );
    pub const M_ASSOCIATION_OVERVIEW: Schema =
        modelled_member!("AssociationOverview", ShapeType::Structure, 18);
    pub const M_SOURCE_ID: Schema = modelled_member!("SourceId", ShapeType::String, 19);
    pub const M_SOURCE_TYPE: Schema = modelled_member!("SourceType", ShapeType::String, 20);
    pub const M_SOURCE_LOCATION: Schema =
        modelled_member!("SourceLocation", ShapeType::String, 21);

    pub const M_AVAILABILITY_ZONE: Schema =
        recorded_member!("AvailabilityZone", ShapeType::String, 22);
    pub const M_AVAILABILITY_ZONE_ID: Schema =
        recorded_member!("AvailabilityZoneId", ShapeType::String, 23);

    pub const SCHEMA: Schema = Schema::new_struct(
        ShapeId::from_static(
            "com.amazonaws.ssm#InstanceInformation",
            "com.amazonaws.ssm",
            "InstanceInformation",
        ),
        ShapeType::Structure,
        &[
            &Self::M_INSTANCE_ID,
            &Self::M_PING_STATUS,
            &Self::M_LAST_PING_DATE_TIME,
            &Self::M_AGENT_VERSION,
            &Self::M_IS_LATEST_VERSION,
            &Self::M_PLATFORM_TYPE,
            &Self::M_PLATFORM_NAME,
            &Self::M_PLATFORM_VERSION,
            &Self::M_ACTIVATION_ID,
            &Self::M_IAM_ROLE,
            &Self::M_REGISTRATION_DATE,
            &Self::M_RESOURCE_TYPE,
            &Self::M_NAME,
            &Self::M_IP_ADDRESS,
            &Self::M_COMPUTER_NAME,
            &Self::M_ASSOCIATION_STATUS,
            &Self::M_LAST_ASSOCIATION_EXECUTION_DATE,
            &Self::M_LAST_SUCCESSFUL_ASSOCIATION_EXECUTION_DATE,
            &Self::M_ASSOCIATION_OVERVIEW,
            &Self::M_SOURCE_ID,
            &Self::M_SOURCE_TYPE,
            &Self::M_SOURCE_LOCATION,
            &Self::M_AVAILABILITY_ZONE,
            &Self::M_AVAILABILITY_ZONE_ID,
        ],
    );
}

pub static INSTANCE_INFORMATION_SCHEMA: &Schema = &InstanceInformation::SCHEMA;

impl SerializableStruct for InstanceInformation {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        if let Some(value) = self.instance_id.as_ref() {
            s.write_string(&Self::M_INSTANCE_ID, value.as_str())?;
        }
        if let Some(value) = self.ping_status.as_ref() {
            s.write_string(&Self::M_PING_STATUS, value.as_str())?;
        }
        if let Some(value) = self.last_ping_date_time.as_ref() {
            s.write_timestamp(&Self::M_LAST_PING_DATE_TIME, value)?;
        }
        if let Some(value) = self.agent_version.as_ref() {
            s.write_string(&Self::M_AGENT_VERSION, value.as_str())?;
        }
        if let Some(value) = self.is_latest_version.as_ref() {
            s.write_boolean(&Self::M_IS_LATEST_VERSION, *value)?;
        }
        if let Some(value) = self.platform_type.as_ref() {
            s.write_string(&Self::M_PLATFORM_TYPE, value.as_str())?;
        }
        if let Some(value) = self.platform_name.as_ref() {
            s.write_string(&Self::M_PLATFORM_NAME, value.as_str())?;
        }
        if let Some(value) = self.platform_version.as_ref() {
            s.write_string(&Self::M_PLATFORM_VERSION, value.as_str())?;
        }
        if let Some(value) = self.activation_id.as_ref() {
            s.write_string(&Self::M_ACTIVATION_ID, value.as_str())?;
        }
        if let Some(value) = self.iam_role.as_ref() {
            s.write_string(&Self::M_IAM_ROLE, value.as_str())?;
        }
        if let Some(value) = self.registration_date.as_ref() {
            s.write_timestamp(&Self::M_REGISTRATION_DATE, value)?;
        }
        if let Some(value) = self.resource_type.as_ref() {
            s.write_string(&Self::M_RESOURCE_TYPE, value.as_str())?;
        }
        if let Some(value) = self.name.as_ref() {
            s.write_string(&Self::M_NAME, value.as_str())?;
        }
        if let Some(value) = self.ip_address.as_ref() {
            s.write_string(&Self::M_IP_ADDRESS, value.as_str())?;
        }
        if let Some(value) = self.computer_name.as_ref() {
            s.write_string(&Self::M_COMPUTER_NAME, value.as_str())?;
        }
        if let Some(value) = self.association_status.as_ref() {
            s.write_string(&Self::M_ASSOCIATION_STATUS, value.as_str())?;
        }
        if let Some(value) = self.last_association_execution_date.as_ref() {
            s.write_timestamp(&Self::M_LAST_ASSOCIATION_EXECUTION_DATE, value)?;
        }
        if let Some(value) = self.last_successful_association_execution_date.as_ref() {
            s.write_timestamp(&Self::M_LAST_SUCCESSFUL_ASSOCIATION_EXECUTION_DATE, value)?;
        }
        if let Some(value) = self.association_overview.as_ref() {
            s.write_struct(&Self::M_ASSOCIATION_OVERVIEW, value)?;
        }
        if let Some(value) = self.source_id.as_ref() {
            s.write_string(&Self::M_SOURCE_ID, value.as_str())?;
        }
        if let Some(value) = self.source_type.as_ref() {
            s.write_string(&Self::M_SOURCE_TYPE, value.as_str())?;
        }
        if let Some(value) = self.source_location.as_ref() {
            s.write_string(&Self::M_SOURCE_LOCATION, value.as_str())?;
        }
        if let Some(value) = self.availability_zone.as_ref() {
            s.write_string(&Self::M_AVAILABILITY_ZONE, value.as_str())?;
        }
        if let Some(value) = self.availability_zone_id.as_ref() {
            s.write_string(&Self::M_AVAILABILITY_ZONE_ID, value.as_str())?;
        }
        Ok(())
    }
}

impl DeserializableStruct for InstanceInformation {
    fn deserialize(d: &mut dyn ShapeDeserializer) -> Result<Self, SerdeError> {
        let mut node = Self::default();
        d.read_struct(&Self::SCHEMA, &mut |member, d| {
            match member.member_index() {
                Some(0) => node.instance_id = Some(d.read_string(&Self::M_INSTANCE_ID)?),
                Some(1) => node.ping_status = Some(d.read_string(&Self::M_PING_STATUS)?),
                Some(2) => {
                    node.last_ping_date_time =
                        Some(d.read_timestamp(&Self::M_LAST_PING_DATE_TIME)?)
                }
                Some(3) => node.agent_version = Some(d.read_string(&Self::M_AGENT_VERSION)?),
                Some(4) => {
                    node.is_latest_version = Some(d.read_boolean(&Self::M_IS_LATEST_VERSION)?)
                }
                Some(5) => node.platform_type = Some(d.read_string(&Self::M_PLATFORM_TYPE)?),
                Some(6) => node.platform_name = Some(d.read_string(&Self::M_PLATFORM_NAME)?),
                Some(7) => {
                    node.platform_version = Some(d.read_string(&Self::M_PLATFORM_VERSION)?)
                }
                Some(8) => node.activation_id = Some(d.read_string(&Self::M_ACTIVATION_ID)?),
                Some(9) => node.iam_role = Some(d.read_string(&Self::M_IAM_ROLE)?),
                Some(10) => {
                    node.registration_date = Some(d.read_timestamp(&Self::M_REGISTRATION_DATE)?)
                }
                Some(11) => node.resource_type = Some(d.read_string(&Self::M_RESOURCE_TYPE)?),
                Some(12) => node.name = Some(d.read_string(&Self::M_NAME)?),
                Some(13) => node.ip_address = Some(d.read_string(&Self::M_IP_ADDRESS)?),
                Some(14) => node.computer_name = Some(d.read_string(&Self::M_COMPUTER_NAME)?),
                Some(15) => {
                    node.association_status = Some(d.read_string(&Self::M_ASSOCIATION_STATUS)?)
                }
                Some(16) => {
                    node.last_association_execution_date =
                        Some(d.read_timestamp(&Self::M_LAST_ASSOCIATION_EXECUTION_DATE)?)
                }
                Some(17) => {
                    node.last_successful_association_execution_date = Some(
                        d.read_timestamp(&Self::M_LAST_SUCCESSFUL_ASSOCIATION_EXECUTION_DATE)?,
                    )
                }
                Some(18) => {
                    node.association_overview =
                        Some(InstanceAggregatedAssociationOverview::deserialize(d)?)
                }
                Some(19) => node.source_id = Some(d.read_string(&Self::M_SOURCE_ID)?),
                Some(20) => node.source_type = Some(d.read_string(&Self::M_SOURCE_TYPE)?),
                Some(21) => {
                    node.source_location = Some(d.read_string(&Self::M_SOURCE_LOCATION)?)
                }
                Some(22) => {
                    node.availability_zone = Some(d.read_string(&Self::M_AVAILABILITY_ZONE)?)
                }
                Some(23) => {
                    node.availability_zone_id =
                        Some(d.read_string(&Self::M_AVAILABILITY_ZONE_ID)?)
                }
                _ => {}
            }
            Ok(())
        })?;
        Ok(node)
    }
}
