// SPDX-License-Identifier: CC0-1.0

//! The deployment a project created FROM a project profile carries: the environments that
//! profile configures, where each of them has got to, and the overall status every answer
//! that reports the project projects from them.
//!
//! A project created with a `projectProfileId` deploys the environment configurations of
//! that profile ([`super::ProjectProfile::environment_configurations`]), and the progress of
//! that deployment is what `environmentDeploymentDetails` reports (smithy_query
//! shape="EnvironmentDeploymentDetails"). The deployment is ASYNCHRONOUS: the create records
//! the environments it started with the instant their next step is due, and
//! [`settle_project_deployments`] is what moves them on once that instant has passed — no
//! handler ever sleeps for it.
//!
//! A project created WITHOUT a project profile configures no environments, so it holds no
//! deployment at all and no answer reports the member for it.
//!
//! The record is BOUNDED by the ceilings the store already applies: one environment per
//! environment configuration the named profile holds — the list that profile was created with
//! — for at most [`super::MAX_PROJECTS_PER_DOMAIN`] projects in a domain, and the environments
//! of one project are written once, by the create, and never grown by a later call.

use super::{Domain, ResourceKind};

/// The `OverallDeploymentStatus` members (model enum
/// `com.amazonaws.datazone#OverallDeploymentStatus`: PENDING_DEPLOYMENT | IN_PROGRESS |
/// SUCCESSFUL | FAILED_VALIDATION | FAILED_DEPLOYMENT).
///
/// `PENDING_DEPLOYMENT` is where a deployment starts — it is recorded and has not begun —
/// `IN_PROGRESS` where its environments are being provisioned, and `SUCCESSFUL` where one
/// that provisioned lands. `FAILED_VALIDATION` is where an environment whose configuration
/// cannot be deployed as stated lands ([`DeployedEnvironment::failure_reason`]).
///
/// `FAILED_DEPLOYMENT` reports provisioning that itself went wrong after validation passed.
/// Nothing in this emulator makes provisioning fail, so no environment it holds is ever in
/// it; the member is still read when an overall status is projected
/// ([`overall_deployment_status`]), so the one rule covers every failed member.
pub const OVERALL_DEPLOYMENT_STATUS_PENDING_DEPLOYMENT: &str = "PENDING_DEPLOYMENT";
pub const OVERALL_DEPLOYMENT_STATUS_IN_PROGRESS: &str = "IN_PROGRESS";
pub const OVERALL_DEPLOYMENT_STATUS_SUCCESSFUL: &str = "SUCCESSFUL";
pub const OVERALL_DEPLOYMENT_STATUS_FAILED_VALIDATION: &str = "FAILED_VALIDATION";
pub const OVERALL_DEPLOYMENT_STATUS_FAILED_DEPLOYMENT: &str = "FAILED_DEPLOYMENT";

/// The span this emulator gives one step of a project's environment deployment: how long
/// after the call that starts it the next step is due (`PENDING_DEPLOYMENT` -> `IN_PROGRESS`
/// or `FAILED_VALIDATION`, then `IN_PROGRESS` -> `SUCCESSFUL`).
///
/// AWS does not document how long deploying a project's environments takes, so this is a
/// CHOSEN span. It is deliberately non-zero: a caller that reads the project straight after
/// creating it must still observe the non-terminal status the real service reports, which is
/// what a deployment wait polls for.
pub const PROJECT_DEPLOYMENT_SETTLE_MS: i64 = 3_000;

/// One environment a project's deployment is provisioning: which configuration of the
/// project profile it came from, and where it has got to.
#[derive(Debug, Clone)]
pub struct DeployedEnvironment {
    /// The `EnvironmentConfigurationId` of the profile configuration this environment is
    /// deployed from — the id that configuration is stored and reported under
    /// ([`super::stored_environment_configurations`]), and the key this environment's
    /// failure reasons are reported against.
    pub configuration_id: String,
    /// The configuration's `name`, so a report of the deployment names the environment the
    /// way the profile does.
    pub name: String,
    /// Why this environment cannot be deployed as the configuration states it, when
    /// something about the configuration is unresolvable in the domain the project lives in.
    /// `None` for an environment whose configuration resolved, which is the only kind that
    /// goes on to be provisioned.
    pub failure_reason: Option<String>,
    /// One of the `OverallDeploymentStatus` members above: where this environment is.
    pub status: String,
}

/// The deployment of the environments a project's project profile configures.
#[derive(Debug, Clone)]
pub struct ProjectDeployment {
    /// The environments being deployed, in the order the profile configures them. Empty for
    /// a profile that configures none, which is a deployment with nothing to provision.
    pub environments: Vec<DeployedEnvironment>,
    /// Whether the clock has BEGUN this deployment: false from the create that records it
    /// until the first step it owes falls due.
    ///
    /// A deployment is of the PROJECT, so it is pending as a whole until it begins, whatever
    /// it has to provision — which is the only thing that carries the status of a deployment
    /// with no environment to read one off.
    pub begun: bool,
    /// When the next step of this deployment is due. `None` once every environment has
    /// reached a terminal status, so the deployment owes the clock nothing.
    pub status_due_ms: Option<i64>,
}

impl ProjectDeployment {
    /// This deployment as the modelled `EnvironmentDeploymentDetails` every answer that
    /// reports the project carries it as.
    ///
    /// Both members are DERIVED from the deployment this is, so a create, a read and an
    /// update cannot describe one deployment differently, and a status can never go stale
    /// against the environments it is the status of.
    #[must_use]
    pub fn details(&self) -> crate::ops::types::EnvironmentDeploymentDetails {
        crate::ops::types::EnvironmentDeploymentDetails {
            overall_deployment_status: Some(self.overall_status()),
            environment_failure_reasons: Some(self.environment_failure_reasons()),
        }
    }

    /// Where this deployment is, as the `overallDeploymentStatus` every answer reports.
    ///
    /// A deployment the clock has not begun is PENDING: the create recorded it and nothing of
    /// it has been provisioned yet. Once begun, the status is the one the environments
    /// together are in ([`overall_deployment_status`]), so a status can never go stale
    /// against the environments it is the status of.
    #[must_use]
    pub fn overall_status(&self) -> String {
        if !self.begun {
            return OVERALL_DEPLOYMENT_STATUS_PENDING_DEPLOYMENT.to_string();
        }
        overall_deployment_status(&self.environments)
    }

    /// The `environmentFailureReasons` map: one entry per environment that has FAILED,
    /// keyed by the environment's configuration id, carrying the reason it failed.
    ///
    /// EMPTY while no environment has failed — the map is reported with the deployment
    /// whether or not it has anything in it, so a client reads the failures of every reported
    /// deployment out of the same member rather than having to tell an absent member from one
    /// naming no failure. An environment that has not reached its failed status yet
    /// contributes nothing either: what is reported is where the deployment IS, not where it
    /// is going.
    fn environment_failure_reasons(
        &self,
    ) -> std::collections::HashMap<String, Vec<crate::ops::types::EnvironmentError>> {
        self.environments
            .iter()
            .filter(|environment| is_failed_status(&environment.status))
            .map(|environment| {
                (
                    environment.configuration_id.clone(),
                    vec![crate::ops::types::EnvironmentError {
                        // `code` is optional ("The error code for the failure reason for the
                        // environment deployment", smithy_query shape="EnvironmentError");
                        // this emulator records the reason itself, so there is no code to
                        // report beside it.
                        code: None,
                        message: environment
                            .failure_reason
                            .clone()
                            .unwrap_or_else(|| environment.status.clone()),
                    }],
                )
            })
            .collect()
    }
}

/// Whether `status` is one of the two members that report a deployment that went wrong.
#[must_use]
pub fn is_failed_status(status: &str) -> bool {
    status == OVERALL_DEPLOYMENT_STATUS_FAILED_VALIDATION
        || status == OVERALL_DEPLOYMENT_STATUS_FAILED_DEPLOYMENT
}

/// The OVERALL status of a deployment of `environments`: the status of the environments
/// taken together.
///
/// A deployment is of every environment the profile configures, so it has failed as soon as
/// one environment has (the member that environment failed with, so a caller is told which
/// kind of failure it was), it is still going while any environment is non-terminal, and it
/// has succeeded only once every environment has. A deployment of NO environments has
/// nothing left to do, so it reports the successful member.
#[must_use]
pub fn overall_deployment_status(environments: &[DeployedEnvironment]) -> String {
    if let Some(failed) = environments
        .iter()
        .find(|environment| is_failed_status(&environment.status))
    {
        return failed.status.clone();
    }
    if environments
        .iter()
        .all(|environment| environment.status == OVERALL_DEPLOYMENT_STATUS_PENDING_DEPLOYMENT)
    {
        // Every environment, if there is one at all, is still waiting to be deployed.
        return if environments.is_empty() {
            OVERALL_DEPLOYMENT_STATUS_SUCCESSFUL.to_string()
        } else {
            OVERALL_DEPLOYMENT_STATUS_PENDING_DEPLOYMENT.to_string()
        };
    }
    if environments
        .iter()
        .all(|environment| environment.status == OVERALL_DEPLOYMENT_STATUS_SUCCESSFUL)
    {
        return OVERALL_DEPLOYMENT_STATUS_SUCCESSFUL.to_string();
    }
    OVERALL_DEPLOYMENT_STATUS_IN_PROGRESS.to_string()
}

/// The deployment a `CreateProject` naming the project profile `profile_id` starts in
/// `domain`, with its first step already due at `due_ms`.
///
/// The environments are the ones the profile configures, resolved from the stored profile
/// as the create records them: a project profile is a TEMPLATE whose environment references
/// are stored as the request stated them
/// ([`super::stored_environment_configurations`]), so the project create is where each
/// configuration's environment blueprint is resolved against the domain, and a configuration
/// naming a blueprint the domain holds none of carries the reason it cannot be deployed from
/// the moment the deployment is recorded.
///
/// A `profile_id` the domain holds no profile for configures no environments, so the
/// deployment it starts has none either — and a deployment with nothing to provision is still
/// a deployment the clock has to begin, so it owes its first step exactly as one with
/// environments does.
#[must_use]
pub fn started_deployment(domain: &Domain, profile_id: &str, due_ms: i64) -> ProjectDeployment {
    let environments: Vec<DeployedEnvironment> = domain
        .project_profiles
        .get(profile_id)
        .and_then(|profile| profile.environment_configurations.as_ref())
        .map(|configurations| {
            configurations
                .iter()
                .map(|configuration| DeployedEnvironment {
                    configuration_id: configuration
                        .id
                        .clone()
                        .unwrap_or_else(|| configuration.name.clone()),
                    name: configuration.name.clone(),
                    failure_reason: (!domain
                        .environment_blueprints
                        .contains_key(&configuration.environment_blueprint_id))
                    .then(|| ResourceKind::EnvironmentBlueprint.not_found_message()),
                    status: OVERALL_DEPLOYMENT_STATUS_PENDING_DEPLOYMENT.to_string(),
                })
                .collect()
        })
        .unwrap_or_default();
    ProjectDeployment {
        environments,
        // Recorded by the create and BEGUN by the clock: a caller reading the project the
        // instant the create answered sees a deployment that has not started.
        begun: false,
        status_due_ms: Some(due_ms),
    }
}

/// Move every project deployment of `domain` to where the clock already has it at `now`: a
/// recorded environment starts being provisioned (or fails the validation of its stored
/// configuration), and a provisioning one lands.
///
/// Writes exactly what was already owed at this instant whether or not anybody called, which
/// is what lets a reporting operation reach it. A deployment several spans behind catches up
/// in one pass, one step at a time, so the project a late reader sees is the project a
/// punctual one would have seen. Every environment of one deployment steps together: they are
/// configured independently of each other and the create starts them all, so the deployment
/// takes one span per step rather than one per environment.
pub fn settle_project_deployments(domain: &mut Domain, now: i64) {
    for project in domain.projects.values_mut() {
        let Some(deployment) = project.deployment.as_mut() else {
            continue;
        };
        while let Some(due_at) = deployment.status_due_ms.filter(|due| *due <= now) {
            // The step the clock owed: the deployment has begun, and every environment of it
            // moves on.
            deployment.begun = true;
            for environment in &mut deployment.environments {
                environment.status = next_environment_status(environment);
            }
            deployment.status_due_ms = deployment
                .environments
                .iter()
                .any(|environment| !is_terminal_status(&environment.status))
                .then_some(due_at + PROJECT_DEPLOYMENT_SETTLE_MS);
        }
    }
}

/// Where `environment` is once the step the clock owed it has happened.
fn next_environment_status(environment: &DeployedEnvironment) -> String {
    match environment.status.as_str() {
        // Deploying an environment VALIDATES the configuration it is deployed from first, so
        // one whose configuration could not be resolved fails there and is never provisioned.
        OVERALL_DEPLOYMENT_STATUS_PENDING_DEPLOYMENT => {
            if environment.failure_reason.is_some() {
                OVERALL_DEPLOYMENT_STATUS_FAILED_VALIDATION.to_string()
            } else {
                OVERALL_DEPLOYMENT_STATUS_IN_PROGRESS.to_string()
            }
        }
        OVERALL_DEPLOYMENT_STATUS_IN_PROGRESS => {
            OVERALL_DEPLOYMENT_STATUS_SUCCESSFUL.to_string()
        }
        // A terminal status owes the clock nothing, so the environment stays where it is.
        held => held.to_string(),
    }
}

/// Whether `status` is one an environment stops at: it has succeeded, or it has failed.
#[must_use]
pub fn is_terminal_status(status: &str) -> bool {
    status == OVERALL_DEPLOYMENT_STATUS_SUCCESSFUL || is_failed_status(status)
}

impl super::Project {
    /// The `environmentDeploymentDetails` every answer that reports this project carries.
    ///
    /// The ONE projection of the member, shared by the create, the read and the update, so no
    /// two of them can report one project's deployment differently. `None` for a project that
    /// holds no deployment — one created without a project profile, which configures no
    /// environments at all — so the member is reported for a profile-backed project and
    /// omitted for every other.
    #[must_use]
    pub fn environment_deployment_details(
        &self,
    ) -> Option<crate::ops::types::EnvironmentDeploymentDetails> {
        self.deployment
            .as_ref()
            .map(super::ProjectDeployment::details)
    }
}
