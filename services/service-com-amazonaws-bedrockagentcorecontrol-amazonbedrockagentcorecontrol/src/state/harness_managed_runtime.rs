// SPDX-License-Identifier: CC0-1.0

//! The AgentCore RUNTIME a harness runs on: the runtime resource the service creates for
//! a harness, and what the harness's own deletion does to it.
//!
//! A harness reports the runtime it runs on
//! (`HarnessAgentCoreRuntimeEnvironment$agentRuntimeId` / `agentRuntimeArn`, both
//! `@required`, `smithy_query(query="shape",shape="HarnessAgentCoreRuntimeEnvironment")`),
//! and the caller never names it: the service names it
//! ([`harness_managed_runtime_name`]) and mints its identity 1:1 with the harness. So the
//! id a harness advertises has to BE a runtime of this account — `GetAgentRuntime`
//! resolves it, a listing reports it — exactly as the ARN a harness advertises under
//! `managedMemoryConfiguration` is a memory this account holds
//! ([`super::harness_managed_memory`]). A reported id nothing is registered under is a
//! reference a client cannot follow.
//!
//! Kept beside the runtime record rather than in either handler, so the create of the
//! managed runtime and the harness's deletion of it cannot drift apart.

use super::*;
use crate::ops::types::ContainerConfiguration;
use crate::ops::types_local::harness_types::HarnessEnvironmentArtifact;

/// The image the SERVICE runs a harness's agent loop from, for a harness that supplied no
/// `environmentArtifact` of its own.
///
/// `AgentRuntimeArtifact` is `@required` on every version of a runtime, and the harness's
/// runtime is the service's to provision, so a harness that named no container of its own
/// runs the one the service publishes for the agent loop. `RuntimeContainerUri` admits the
/// public registry's host (`^(…|public\.ecr\.aws)/…$`,
/// `smithy_query(query="shape",shape="ContainerConfiguration")`).
pub const HARNESS_MANAGED_RUNTIME_IMAGE: &str = "public.ecr.aws/bedrock-agentcore/harness:1";

impl ComAmazonawsBedrockagentcorecontrolAmazonbedrockagentcorecontrolState {
    /// Create the AgentCore Runtime the harness `harness` runs on, under the id, the name
    /// and the ARN that harness's own environment reports for it.
    ///
    /// The runtime is a resource of this account like any other — its first version, the
    /// endpoint the service establishes on it, the workload identity it runs under — so a
    /// client that follows the harness's reference finds the runtime the harness says it
    /// runs on. It is NOT given a fresh id: the id is the one the harness advertises
    /// ([`harness_runtime_environment`]), which is what makes the two agree. Everything
    /// else it carries is the harness's own — the role it runs as, the artifact it runs,
    /// the environment variables it is given and the tag set the one create persisted.
    ///
    /// It settles when the HARNESS does (`HarnessRecord::settles_at`): the harness is ready
    /// only once the runtime it runs on is, and the service starts both with the one call,
    /// so the pair comes to rest together.
    ///
    /// `false` when this account already holds [`MAX_AGENT_RUNTIMES`] runtimes — the
    /// runtime store is bounded whoever grows it — or when the id is already taken, in
    /// which case the runtime the harness names is already there and nothing is written
    /// over it.
    pub fn create_harness_managed_runtime(
        &mut self,
        region: &str,
        harness: &HarnessRecord,
        now: SystemTime,
    ) -> bool {
        let environment = &harness.environment;
        if self.agent_runtimes.len() >= MAX_AGENT_RUNTIMES {
            return false;
        }
        let agent_runtime_id = environment.agent_runtime_id.clone();
        if self.agent_runtimes.contains_key(&agent_runtime_id) {
            return false;
        }
        let version = AgentRuntimeVersionRecord {
            version: 1,
            // Created, not ready: the transition is the clock's, and it comes due when the
            // harness this runtime was provisioned for comes to rest.
            transient_status: STATUS_CREATING.to_string(),
            settled_status: STATUS_READY.to_string(),
            settles_at: harness.settles_at,
            last_updated_at: now,
            // The runtime runs as the role the harness runs as: one call created both.
            role_arn: harness.execution_role_arn.clone(),
            description: None,
            agent_runtime_artifact: match harness.environment_artifact.as_ref() {
                Some(HarnessEnvironmentArtifact::containerConfiguration(container)) => {
                    AgentRuntimeArtifact::containerConfiguration(container.clone())
                }
                None => AgentRuntimeArtifact::containerConfiguration(ContainerConfiguration {
                    container_uri: HARNESS_MANAGED_RUNTIME_IMAGE.to_string(),
                }),
            },
            // The network, lifecycle and filesystem configuration the harness's own
            // environment reports for this runtime, so the two report one configuration.
            network_configuration: Some(environment.network_configuration.clone()),
            protocol_configuration: None,
            authorizer_configuration: None,
            request_header_configuration: None,
            metadata_configuration: effective_metadata_configuration(None),
            lifecycle_configuration: environment.lifecycle_configuration.clone(),
            environment_variables: harness.environment_variables.clone(),
            filesystem_configurations: environment
                .filesystem_configurations
                .clone()
                .unwrap_or_default(),
            capacity_provider_configuration: None,
            platform_version: effective_platform_version(None),
            hooks_configuration: None,
            cpu_configurations: effective_cpu_configurations(None),
            managed_compute_version: MANAGED_COMPUTE_VERSION.to_string(),
            allowed_ports: Vec::new(),
            resource_configurations: Vec::new(),
            workload_identity_template_arn: None,
            failure_reason: None,
        };
        let endpoint_id =
            self.mint_runtime_endpoint_id(&agent_runtime_id, DEFAULT_RUNTIME_ENDPOINT, now);
        let default_endpoint = managed_default_endpoint(
            region,
            &agent_runtime_id,
            endpoint_id,
            &version,
            harness.tags.clone(),
            now,
        );
        let workload_identity_details =
            Some(self.materialise_workload_identity(region, &agent_runtime_id, now));
        let record = AgentRuntimeRecord {
            agent_runtime_id: agent_runtime_id.clone(),
            agent_runtime_arn: environment.agent_runtime_arn.clone(),
            agent_runtime_name: environment.agent_runtime_name.clone(),
            created_at: now,
            latest_version: version.version,
            highest_version_published: version.version,
            versions: [(version.version, version)].into_iter().collect(),
            endpoints: [(default_endpoint.endpoint_name.clone(), default_endpoint)]
                .into_iter()
                .collect(),
            // The runtime carries the tag set the harness was created with: one call
            // created both, and each resource's map is its own from then on
            // (`crate::state::tags`).
            tags: harness.tags.clone(),
            workload_identity_details,
            // Nobody has deleted this runtime, so the clock owes no removal.
            removal_due_at: None,
        };
        // The name index is the runtime plane's own: a name a runtime of this account
        // already holds is left pointing at that runtime, exactly as the managed memory's
        // name is ([`super::harness_managed_memory`]). What the index decides is only
        // which runtime `CreateAgentRuntime` refuses a duplicate name for.
        self.runtime_names
            .entry(record.agent_runtime_name.clone())
            .or_insert_with(|| agent_runtime_id.clone());
        self.agent_runtimes.insert(agent_runtime_id, record);
        true
    }

    /// What the deletion of a harness does to the runtime the harness ran on: the runtime
    /// the service provisioned FOR the harness goes with it, the way an accepted
    /// `DeleteAgentRuntime` takes one — the runtime reports `DELETING` and the clock owes
    /// its removal.
    ///
    /// Nothing happens for a harness whose runtime this account no longer holds, or whose
    /// deletion has already been accepted.
    pub fn release_harness_managed_runtime(&mut self, agent_runtime_id: &str, now: SystemTime) {
        let Some(record) = self.agent_runtimes.get_mut(agent_runtime_id) else {
            return;
        };
        if record.is_deleting() {
            return;
        }
        record.begin_deleting(now);
    }
}
