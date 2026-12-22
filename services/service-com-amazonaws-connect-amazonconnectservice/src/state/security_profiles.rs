// SPDX-License-Identifier: CC0-1.0

//! The security profiles of an instance: the record `CreateSecurityProfile` writes and the
//! projection `DescribeSecurityProfile` reports.
//!
//! One concern, so one file. The store hangs off the instance the security profiles belong
//! to, the same way every other resource inside an instance is kept, so an instance's delete
//! drops its security profiles with it.
//!
//! A security profile names the permissions the agents holding it are granted and the
//! restrictions their access is narrowed by. A profile a caller mints is
//! [`SECURITY_PROFILE_TYPE_CUSTOMER_MANAGED`]: the model's `SecurityProfileType`
//! (`smithy_query(query="shape",shape="SecurityProfileType")` -> AWS_MANAGED,
//! CUSTOMER_MANAGED) tells the profiles an instance is provisioned with from the ones a
//! caller created, and a create answers for the latter.

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::ops::types::{AIAgent, Application, FlowModule, GranularAccessControlConfiguration,
    SecurityProfile};

use super::{map_out, tags_out, to_date_time, InstanceRecord};

/// How many security profiles one instance holds before `CreateSecurityProfile` refuses with
/// the modelled `LimitExceededException`. The emulator's own bound on the store, for the
/// reason [`super::INSTANCE_QUOTA`] gives; released by deleting a profile.
pub const SECURITY_PROFILES_PER_INSTANCE_QUOTA: usize = 500;

/// The segment a security profile's ARN adds to its instance's own: AWS publishes a security
/// profile as `arn:…:instance/<InstanceId>/security-profile/<SecurityProfileId>`.
pub const SECURITY_PROFILE_SEGMENT: &str = "security-profile";

/// The `SecurityProfileType` of a profile a caller created, from
/// `com.amazonaws.connect#SecurityProfileType` (see this module's header): the other value of
/// that enum belongs to the profiles the instance itself is provisioned with.
pub const SECURITY_PROFILE_TYPE_CUSTOMER_MANAGED: &str = "CUSTOMER_MANAGED";

/// The resource names a security profile may apply hierarchy restrictions to, as the model
/// documents them on the member
/// (`smithy_query(query="doc",shape="SecurityProfile",member="HierarchyRestrictedResources")`
/// -> "Following are acceptable ResourceNames: User."): a name outside this set describes a
/// restriction on nothing Connect can restrict.
pub const HIERARCHY_RESTRICTED_RESOURCE_NAMES: [&str; 1] = ["User"];

/// The first entry of `resource_names` that is not one of
/// [`HIERARCHY_RESTRICTED_RESOURCE_NAMES`], or `None` when every entry is one of them — the
/// one rule every operation that takes a security profile's hierarchy restrictions applies.
#[must_use]
pub fn unsupported_hierarchy_restricted_resource(resource_names: &[String]) -> Option<&str> {
    resource_names
        .iter()
        .map(String::as_str)
        .find(|name| !HIERARCHY_RESTRICTED_RESOURCE_NAMES.contains(name))
}

/// One stored security profile, inside its instance.
#[derive(Debug, Clone)]
pub struct SecurityProfileRecord {
    /// `SecurityProfileId`: this profile's identifier, and this record's key in the instance.
    pub id: String,
    /// `SecurityProfileArn`: the instance's own ARN plus the security-profile segment and this
    /// identifier.
    pub arn: String,
    /// `SecurityProfileName`: unique within the instance, which is what makes a same-name
    /// create a duplicate.
    pub name: String,
    pub description: Option<String>,
    /// The permissions the profile grants, as created — what `ListSecurityProfilePermissions`
    /// pages over.
    pub permissions: Vec<String>,
    /// The tags a resource must carry for this profile to reach it, as created.
    pub allowed_access_control_tags: BTreeMap<String, String>,
    /// The resource names those tag restrictions apply to, as created.
    pub tag_restricted_resources: Vec<String>,
    /// The resource names the hierarchy restriction applies to, as created.
    pub hierarchy_restricted_resources: Vec<String>,
    /// The hierarchy group the profile's access is narrowed to, when it names one.
    pub allowed_access_control_hierarchy_group_id: Option<String>,
    /// The granular (data-table) access control the profile carries, when it names any.
    pub granular_access_control_configuration: Option<GranularAccessControlConfiguration>,
    /// The third-party applications the profile gives access to, as created — what
    /// `ListSecurityProfileApplications` reports.
    pub applications: Vec<Application>,
    /// The flow modules an AI agent holding this profile may invoke, as created.
    pub allowed_flow_modules: Vec<FlowModule>,
    /// The AI agents the profile gives access to, as created.
    pub allowed_ai_agents: Vec<AIAgent>,
    /// `Type`: [`SECURITY_PROFILE_TYPE_CUSTOMER_MANAGED`] for a profile a caller minted.
    pub profile_type: String,
    pub tags: BTreeMap<String, String>,
    pub last_modified_time: SystemTime,
    pub last_modified_region: String,
}

impl SecurityProfileRecord {
    /// The modelled `SecurityProfile` shape `DescribeSecurityProfile` returns for this
    /// record, inside the instance `instance_id` holding it.
    ///
    /// `OrganizationResourceId` is that instance's own identifier — the model targets
    /// `InstanceId` with it (`smithy_query(query="shape",shape="SecurityProfile")`) — so the
    /// read names the instance the profile lives in rather than keeping a second copy of it
    /// beside the record.
    ///
    /// The restriction members carry a modelled `@length` minimum of 0, so a profile created
    /// without any reports them empty rather than omitting them; `Tags` targets `TagMap`,
    /// whose minimum is 1, so an untagged profile reports no `Tags` member at all
    /// ([`tags_out`]).
    #[must_use]
    pub fn to_security_profile(&self, instance_id: &str) -> SecurityProfile {
        SecurityProfile {
            id: Some(self.id.clone()),
            organization_resource_id: Some(instance_id.to_string()),
            arn: Some(self.arn.clone()),
            security_profile_name: Some(self.name.clone()),
            description: self.description.clone(),
            tags: tags_out(&self.tags),
            allowed_access_control_tags: Some(
                map_out(&self.allowed_access_control_tags).unwrap_or_default(),
            ),
            tag_restricted_resources: Some(self.tag_restricted_resources.clone()),
            last_modified_time: Some(to_date_time(self.last_modified_time)),
            last_modified_region: Some(self.last_modified_region.clone()),
            hierarchy_restricted_resources: Some(self.hierarchy_restricted_resources.clone()),
            allowed_access_control_hierarchy_group_id: self
                .allowed_access_control_hierarchy_group_id
                .clone(),
            granular_access_control_configuration: self
                .granular_access_control_configuration
                .clone(),
            r#type: Some(self.profile_type.clone()),
        }
    }
}

impl InstanceRecord {
    /// The id of this instance's security profile called `name`, if it has one. A security
    /// profile's name is unique within its instance, which is what makes a same-name create a
    /// duplicate.
    #[must_use]
    pub fn security_profile_id_named(&self, name: &str) -> Option<&str> {
        self.security_profiles
            .values()
            .find(|profile| profile.name == name)
            .map(|profile| profile.id.as_str())
    }

    /// The ARN a security profile of this instance carries: the instance's own ARN plus the
    /// security-profile segment and the profile's identifier.
    #[must_use]
    pub fn security_profile_arn(&self, security_profile_id: &str) -> String {
        format!("{}/{SECURITY_PROFILE_SEGMENT}/{security_profile_id}", self.arn)
    }
}
