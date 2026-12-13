// SPDX-License-Identifier: CC0-1.0

//! Which resource an ARN this service's tag operations are given addresses, and the tag map
//! that resource holds.
//!
//! One concern, in one file: `TagResource`, `UntagResource` and `ListTagsForResource` each
//! take a `ResourceArn` and act on the resource its RESOURCE PORTION names, so the reading of
//! that portion ([`parse_resource_arn`]) and the map each resource holds
//! ([`ComAmazonawsAppconfigAmazonappconfigState::tags_of`] and its writing sibling) belong
//! together — an ARN form one of them resolves and the other does not would tag a resource no
//! read reports.

use super::*;

/// A resource one of this service's tag operations can address, as the resource portion
/// of its ARN names it.
///
/// One variant per resource whose tag map this service PERSISTS. AppConfig's ARN resource
/// portions are `/`-separated type/id pairs rooted at the owning application
/// (`application/<id>`, `application/<id>/environment/<id>`,
/// `application/<id>/configurationprofile/<id>`,
/// `application/<id>/environment/<id>/deployment/<number>`,
/// `application/<id>/experimentdefinition/<id>`,
/// `application/<id>/experimentdefinition/<id>/experimentrun/<number>`) or, for a resource
/// that has no owning application, at the resource type itself (`deploymentstrategy/<id>`,
/// `extension/<id>/<version>`), which is what [`parse_resource_arn`] reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaggedResource<'arn> {
    /// `application/<application id>`.
    Application { application_id: &'arn str },
    /// `application/<application id>/environment/<environment id>`.
    Environment {
        application_id: &'arn str,
        environment_id: &'arn str,
    },
    /// `application/<application id>/configurationprofile/<profile id>`.
    ConfigurationProfile {
        application_id: &'arn str,
        configuration_profile_id: &'arn str,
    },
    /// `application/<application id>/environment/<environment id>/deployment/<number>`.
    Deployment {
        application_id: &'arn str,
        environment_id: &'arn str,
        deployment_number: i32,
    },
    /// `deploymentstrategy/<deployment strategy id>`. A deployment strategy belongs to
    /// the account rather than to an application, so its resource portion is rooted at
    /// the type.
    DeploymentStrategy {
        deployment_strategy_id: &'arn str,
    },
    /// `extension/<extension id>/<version number>`. An extension belongs to the account
    /// rather than to an application, and each of its versions is addressed separately —
    /// which is the ARN `CreateExtension` answers with.
    Extension {
        extension_id: &'arn str,
        version_number: i32,
    },
    /// `extensionassociation/<association id>`. An association belongs to the account
    /// rather than to the resource it binds, so its resource portion is rooted at the
    /// type — which is the ARN `CreateExtensionAssociation` answers with.
    ExtensionAssociation {
        extension_association_id: &'arn str,
    },
    /// `application/<application id>/experimentdefinition/<definition id>`. A definition
    /// exists only under an application, so its resource portion is rooted at the one it
    /// belongs to, exactly as an environment's and a profile's are.
    ExperimentDefinition {
        application_id: &'arn str,
        experiment_definition_id: &'arn str,
    },
    /// `application/<application id>/experimentdefinition/<definition id>/experimentrun/
    /// <run number>`. A run exists only under the definition it was started from, and
    /// AppConfig NUMBERS it, so its resource portion ends in that number — the same shape a
    /// deployment's does one level down from its environment.
    ExperimentRun {
        application_id: &'arn str,
        experiment_definition_id: &'arn str,
        run: i32,
    },
}

/// The resource `resource_arn` addresses, or `None` when it addresses nothing whose tags
/// this service holds.
///
/// An ARN is `arn:<partition>:<service>:<region>:<account>:<resource>`; the partition,
/// region and account sections are not discriminating here (this emulator presents ONE
/// account, [`::engine::EMULATOR_ACCOUNT_ID`], and its store is not partitioned by
/// region), so what is read is the service namespace — which must be
/// [`SERVICE_NAMESPACE`] — and the resource portion. An ARN naming an AppConfig resource
/// type whose tags this service does not persist (a hosted configuration version: no
/// record this service stores for one carries a tag map) answers `None`, exactly as an ARN
/// naming a resource that does not exist does — which includes a predefined
/// `AppConfig.*` deployment strategy, since this service stores no record for one.
pub fn parse_resource_arn(resource_arn: &str) -> Option<TaggedResource<'_>> {
    let mut sections = resource_arn.splitn(6, ':');
    let prefix = sections.next()?;
    let partition = sections.next()?;
    let service = sections.next()?;
    let _region = sections.next()?;
    let _account = sections.next()?;
    let resource = sections.next()?;
    // The model's `Arn` pattern allows an empty partition, so only a non-empty one is
    // checked against the `aws` family it constrains partitions to.
    if prefix != "arn" || service != SERVICE_NAMESPACE {
        return None;
    }
    if !partition.is_empty() && !partition.starts_with("aws") {
        return None;
    }

    let segments: Vec<&str> = resource.split('/').collect();
    let named = |id: &str| !id.is_empty();
    match segments.as_slice() {
        ["application", application_id] if named(application_id) => {
            Some(TaggedResource::Application { application_id })
        }
        ["application", application_id, "environment", environment_id]
            if named(application_id) && named(environment_id) =>
        {
            Some(TaggedResource::Environment {
                application_id,
                environment_id,
            })
        }
        ["application", application_id, "configurationprofile", configuration_profile_id]
            if named(application_id) && named(configuration_profile_id) =>
        {
            Some(TaggedResource::ConfigurationProfile {
                application_id,
                configuration_profile_id,
            })
        }
        ["application", application_id, "environment", environment_id, "deployment", number]
            if named(application_id) && named(environment_id) =>
        {
            Some(TaggedResource::Deployment {
                application_id,
                environment_id,
                // AppConfig numbers a deployment, so a resource portion whose last
                // segment is not a deployment number addresses no deployment.
                deployment_number: number.parse().ok()?,
            })
        }
        ["deploymentstrategy", deployment_strategy_id] if named(deployment_strategy_id) => {
            Some(TaggedResource::DeploymentStrategy {
                deployment_strategy_id,
            })
        }
        ["extension", extension_id, version] if named(extension_id) => {
            Some(TaggedResource::Extension {
                extension_id,
                // Every extension ARN names one version, so a resource portion whose
                // last segment is not a version number addresses no extension.
                version_number: version.parse().ok()?,
            })
        }
        ["extensionassociation", extension_association_id] if named(extension_association_id) => {
            Some(TaggedResource::ExtensionAssociation {
                extension_association_id,
            })
        }
        ["application", application_id, "experimentdefinition", experiment_definition_id]
            if named(application_id) && named(experiment_definition_id) =>
        {
            Some(TaggedResource::ExperimentDefinition {
                application_id,
                experiment_definition_id,
            })
        }
        [
            "application",
            application_id,
            "experimentdefinition",
            experiment_definition_id,
            "experimentrun",
            number,
        ] if named(application_id) && named(experiment_definition_id) => {
            Some(TaggedResource::ExperimentRun {
                application_id,
                experiment_definition_id,
                // AppConfig numbers a run, so a resource portion whose last segment is not a
                // run number addresses no run.
                run: number.parse().ok()?,
            })
        }
        _ => None,
    }
}

impl ComAmazonawsAppconfigAmazonappconfigState {
    /// The tags the resource `resource_arn` addresses carries, or `None` when this
    /// service holds no such resource.
    ///
    /// Every resource whose tag map this service persists already owns it — a tag is part
    /// of the resource record a create wrote, not a separate store — so a tag call
    /// resolves its `ResourceArn` ([`parse_resource_arn`]) and reads the map in place.
    /// There is no second copy of a resource's tags anywhere.
    pub fn tags_of(&self, resource_arn: &str) -> Option<&HashMap<String, String>> {
        match parse_resource_arn(resource_arn)? {
            TaggedResource::Application { application_id } => {
                Some(&self.applications.get(application_id)?.tags)
            }
            TaggedResource::Environment {
                application_id,
                environment_id,
            } => Some(
                &self
                    .applications
                    .get(application_id)?
                    .environments
                    .get(environment_id)?
                    .tags,
            ),
            TaggedResource::ConfigurationProfile {
                application_id,
                configuration_profile_id,
            } => Some(
                &self
                    .applications
                    .get(application_id)?
                    .profiles
                    .get(configuration_profile_id)?
                    .tags,
            ),
            TaggedResource::Deployment {
                application_id,
                environment_id,
                deployment_number,
            } => Some(
                &self
                    .applications
                    .get(application_id)?
                    .environments
                    .get(environment_id)?
                    .deployments
                    .get(&deployment_number)?
                    .tags,
            ),
            // Only a strategy this account CREATED has a record here; a predefined
            // `AppConfig.*` one is not stored, so it carries no tag map.
            TaggedResource::DeploymentStrategy {
                deployment_strategy_id,
            } => Some(&self.deployment_strategies.get(deployment_strategy_id)?.tags),
            // An extension ARN names one VERSION, and each version carries the tags the
            // `CreateExtension` call that wrote it was asked to assign.
            TaggedResource::Extension {
                extension_id,
                version_number,
            } => Some(
                &self
                    .extensions
                    .get(extension_id)?
                    .versions
                    .get(&version_number)?
                    .tags,
            ),
            // An association carries the tags the `CreateExtensionAssociation` call that
            // wrote it was asked to assign.
            TaggedResource::ExtensionAssociation {
                extension_association_id,
            } => Some(&self.extension_associations.get(extension_association_id)?.tags),
            // A definition carries the tags its own `CreateExperimentDefinition` was asked to
            // assign, and a RUN the tags the `StartExperimentRun` that issued its number was.
            TaggedResource::ExperimentDefinition {
                application_id,
                experiment_definition_id,
            } => Some(
                &self
                    .applications
                    .get(application_id)?
                    .experiment_definitions
                    .get(experiment_definition_id)?
                    .tags,
            ),
            TaggedResource::ExperimentRun {
                application_id,
                experiment_definition_id,
                run,
            } => Some(
                &self
                    .applications
                    .get(application_id)?
                    .experiment_definitions
                    .get(experiment_definition_id)?
                    .runs
                    .get(&run)?
                    .tags,
            ),
        }
    }

    /// The tags of the resource `resource_arn` addresses, for a tag write. Resolves
    /// exactly the ARNs [`ComAmazonawsAppconfigAmazonappconfigState::tags_of`] resolves.
    pub fn tags_of_mut(&mut self, resource_arn: &str) -> Option<&mut HashMap<String, String>> {
        match parse_resource_arn(resource_arn)? {
            TaggedResource::Application { application_id } => {
                Some(&mut self.applications.get_mut(application_id)?.tags)
            }
            TaggedResource::Environment {
                application_id,
                environment_id,
            } => Some(
                &mut self
                    .applications
                    .get_mut(application_id)?
                    .environments
                    .get_mut(environment_id)?
                    .tags,
            ),
            TaggedResource::ConfigurationProfile {
                application_id,
                configuration_profile_id,
            } => Some(
                &mut self
                    .applications
                    .get_mut(application_id)?
                    .profiles
                    .get_mut(configuration_profile_id)?
                    .tags,
            ),
            TaggedResource::Deployment {
                application_id,
                environment_id,
                deployment_number,
            } => Some(
                &mut self
                    .applications
                    .get_mut(application_id)?
                    .environments
                    .get_mut(environment_id)?
                    .deployments
                    .get_mut(&deployment_number)?
                    .tags,
            ),
            TaggedResource::DeploymentStrategy {
                deployment_strategy_id,
            } => Some(
                &mut self
                    .deployment_strategies
                    .get_mut(deployment_strategy_id)?
                    .tags,
            ),
            TaggedResource::Extension {
                extension_id,
                version_number,
            } => Some(
                &mut self
                    .extensions
                    .get_mut(extension_id)?
                    .versions
                    .get_mut(&version_number)?
                    .tags,
            ),
            TaggedResource::ExtensionAssociation {
                extension_association_id,
            } => Some(
                &mut self
                    .extension_associations
                    .get_mut(extension_association_id)?
                    .tags,
            ),
            TaggedResource::ExperimentDefinition {
                application_id,
                experiment_definition_id,
            } => Some(
                &mut self
                    .applications
                    .get_mut(application_id)?
                    .experiment_definitions
                    .get_mut(experiment_definition_id)?
                    .tags,
            ),
            TaggedResource::ExperimentRun {
                application_id,
                experiment_definition_id,
                run,
            } => Some(
                &mut self
                    .applications
                    .get_mut(application_id)?
                    .experiment_definitions
                    .get_mut(experiment_definition_id)?
                    .runs
                    .get_mut(&run)?
                    .tags,
            ),
        }
    }
}
