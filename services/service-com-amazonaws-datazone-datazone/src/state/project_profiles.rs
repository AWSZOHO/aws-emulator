// SPDX-License-Identifier: CC0-1.0

//! Project profiles: the stored record of one template a project is created from, and the
//! view every operation that reports one renders it with.
//!
//! A project profile belongs to a DOMAIN and is addressed with the domain alone
//! (`/v2/domains/{domainIdentifier}/project-profiles/{identifier}`, smithy_query
//! operation="GetProjectProfile"), so the records are kept in one per-domain map keyed by
//! that `ProjectProfileId` and go with the domain when it is deleted. A project then names
//! the profile it was created from ([`super::Project::project_profile_id`]).
//!
//! `Status` is ENABLED | DISABLED (smithy_query shape="Status") and neither member is a
//! creation step, so a created profile is settled at once and owes the clock no
//! transition; the other member is reached by an update naming it.

use super::{date_time, name_conflict_message, Domain};

/// The `Status` members a project profile carries (model enum
/// `com.amazonaws.datazone#Status`: ENABLED | DISABLED).
///
/// A create that names none stores [`PROJECT_PROFILE_STATUS_ENABLED`]: a profile the
/// service admits is one a project can be created from, and `DISABLED` is the member that
/// withdraws it, which a call has to ask for.
pub const PROJECT_PROFILE_STATUS_ENABLED: &str = "ENABLED";
pub const PROJECT_PROFILE_STATUS_DISABLED: &str = "DISABLED";

/// How many project profiles this emulator stores in ONE domain.
///
/// A CHOSEN ceiling, not a published quota: `CreateProjectProfile` is a caller-driven
/// growth site, so the per-domain map has to be bounded or a create loop grows the
/// emulator's heap without limit. The refusal past it is the
/// `ServiceQuotaExceededException` the operation already models.
pub const MAX_PROJECT_PROFILES_PER_DOMAIN: usize = 500;

/// Whether a project created from a profile may carry resource tags of its own when nothing
/// said: it may not.
///
/// `allowCustomProjectResourceTags` is a Boolean every answer that reports a profile carries
/// (smithy_query query="operation" operation="CreateProjectProfile,GetProjectProfile"), and a
/// profile no call ever told to allow project resource tags of its own does not allow them —
/// so the stored profile materialises the member rather than leaving a client unable to tell
/// "not allowed" from "member dropped".
pub const ALLOW_CUSTOM_PROJECT_RESOURCE_TAGS_DEFAULT: bool = false;

/// The `createdBy` every answer that reports a project profile carries.
///
/// A project profile is attributed to no user: `createdBy` is a required member of every
/// shape that reports one (smithy_query query="operation"
/// operation="CreateProjectProfile,GetProjectProfile,UpdateProjectProfile"), so it is
/// always serialized, and what the live service puts in it is the EMPTY string — a profile
/// is a domain-level template rather than a resource owned by whoever happened to create
/// it. The model constrains only the member's TYPE, so this is the recorded value and not a
/// modelled one; it is deliberately NOT [`super::caller_user_id`], which is what the
/// resources that DO carry a creating user (a project, an asset, a glossary) report.
pub const PROJECT_PROFILE_CREATED_BY: &str = "";

/// The API's own type name for a project profile, as a DataZone conflict message names a
/// resource before its identifier ([`name_conflict_message`]).
pub const API_TYPE_NAME_PROJECT_PROFILE: &str = "projectProfile";

/// One stored project profile of one domain.
#[derive(Debug, Clone)]
pub struct ProjectProfile {
    /// The profile's own `ProjectProfileId`, minted by
    /// [`super::ComAmazonawsDatazoneDatazoneState::mint_id`].
    pub id: String,
    pub domain_id: String,
    pub name: String,
    pub description: Option<String>,
    /// One of the `Status` members above — [`PROJECT_PROFILE_STATUS_ENABLED`] for a
    /// profile nothing has withdrawn since it was created.
    pub status: String,
    /// The resource tag parameters a project created from this profile carries, or `None`
    /// when the create named no list at all: a list the caller did not send is not an
    /// empty list, and a report of the profile reproduces that difference.
    pub project_resource_tags: Option<Vec<crate::ops::types::ResourceTagParameter>>,
    /// Whether a project created from this profile may carry resource tags of its own —
    /// [`ALLOW_CUSTOM_PROJECT_RESOURCE_TAGS_DEFAULT`] for a profile whose create stated
    /// nothing about it, so every profile this store holds knows the answer.
    pub allow_custom_project_resource_tags: bool,
    pub project_resource_tags_description: Option<String>,
    /// The environments a project created from this profile is configured with, each with
    /// the `EnvironmentConfigurationId` it is stored under
    /// ([`stored_environment_configurations`]).
    pub environment_configurations: Option<Vec<crate::ops::types::EnvironmentConfiguration>>,
    /// The domain unit the profile belongs to: the one the create named, or the domain's
    /// ROOT unit when it named none — the unit a resource created without an explicit one
    /// hangs under.
    pub domain_unit_id: String,
    pub created_at_ms: i64,
    /// Moves with every update of the profile; equal to [`Self::created_at_ms`] until
    /// something updates it.
    pub last_updated_at_ms: i64,
}

/// The project profile of `domain` that already holds `name`, if one does — the profile a
/// create or a rename onto that name collides with.
///
/// A project profile NAME is unique within its domain: `CreateProjectProfile` and
/// `UpdateProjectProfile` both model `ConflictException` (httpError 409, smithy_query
/// query="operation" operation="CreateProjectProfile,UpdateProjectProfile"), and the
/// recorded answer to a create that re-uses the name of a profile the domain already holds
/// is that error naming the holder. `except` is the profile being updated, which does not
/// collide with itself. The scan is over a `BTreeMap` bounded by
/// [`MAX_PROJECT_PROFILES_PER_DOMAIN`] — the trade every lookup in this store makes: one
/// rule every handler shares, rather than a second index to keep in step.
#[must_use]
pub fn project_profile_named<'a>(
    domain: &'a Domain,
    name: &str,
    except: Option<&str>,
) -> Option<&'a ProjectProfile> {
    domain
        .project_profiles
        .values()
        .find(|profile| profile.name == name && except.is_none_or(|id| profile.id != id))
}

/// The `ConflictException` message a create or rename onto a name another project profile
/// of the same domain already holds is answered with: the service's shared
/// `Conflict with <type> <id>` sentence, with the id read off the STORE so the caller is
/// told WHICH profile it collided with.
#[must_use]
pub fn project_profile_name_conflict_message(project_profile_id: &str) -> String {
    name_conflict_message(API_TYPE_NAME_PROJECT_PROFILE, project_profile_id)
}

impl ProjectProfile {
    /// When this profile was created, as the modelled `createdAt` timestamp.
    #[must_use]
    pub fn created_at(&self) -> ::aws_smithy_types::DateTime {
        date_time(self.created_at_ms)
    }

    /// When it last changed, as the modelled `lastUpdatedAt` timestamp — its creation
    /// until something changes it, so the member is reported from the moment the profile
    /// is stored.
    #[must_use]
    pub fn last_updated_at(&self) -> ::aws_smithy_types::DateTime {
        date_time(self.last_updated_at_ms)
    }
}

/// The environment configurations a project profile is stored with, given the list the
/// request carried: each configuration as sent, with the `EnvironmentConfigurationId` it
/// is known by filled in where the request named none.
///
/// `id` is an OPTIONAL input of `EnvironmentConfiguration` ("The environment ID",
/// smithy_query shape="EnvironmentConfiguration") and the profile's readers report the
/// configurations back, so a configuration that arrived without one is stored under an id
/// this service mints for it — the same way every other resource of this store is
/// identified — rather than being reported back without one. `mint` hands out one id per
/// call, so two configurations of one profile never share an id.
///
/// The blueprint each configuration names is NOT resolved here: a project profile is a
/// template, and the environments it describes are provisioned by the project create that
/// uses it, so the reference is stored as the request stated it.
#[must_use]
pub fn stored_environment_configurations(
    sent: Option<Vec<crate::ops::types::EnvironmentConfiguration>>,
    mut mint: impl FnMut() -> String,
) -> Option<Vec<crate::ops::types::EnvironmentConfiguration>> {
    sent.map(|configurations| {
        configurations
            .into_iter()
            .map(|mut configuration| {
                if configuration.id.is_none() {
                    configuration.id = Some(mint());
                }
                configuration
            })
            .collect()
    })
}
