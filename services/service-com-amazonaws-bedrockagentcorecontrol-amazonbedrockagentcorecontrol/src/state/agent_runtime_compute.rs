// SPDX-License-Identifier: CC0-1.0

//! The COMPUTE a stored agent-runtime version runs on, as the service resolves it.
//!
//! `GetAgentRuntimeResponse` reports `cpuConfigurations`, `metadataConfiguration` and
//! `platformVersion` while `CreateAgentRuntimeRequest` declares no `metadataConfiguration`
//! at all and leaves the other two optional (`smithy_query(query="operation",
//! operation="CreateAgentRuntime,UpdateAgentRuntime,GetAgentRuntime")`), so the compute a
//! response reports is the caller's REQUEST COMPLETED BY the service's own defaults. Those
//! defaults are resolved once, here, at the moment a version is stored — by the create and
//! by the update alike, each of which stores a WHOLE configuration as a new version — so
//! every read of that version reports the same resolved compute and no reader has to
//! default a member of its own.
//!
//! The managed compute a runtime runs on is the service's: no operation of this API takes a
//! member naming it, so the version a stored runtime reports for it is the one the service
//! provisions ([`MANAGED_COMPUTE_VERSION`]).

use super::*;

/// The CPU architecture a runtime created without a `cpuConfigurations` of its own runs on.
/// `AgentRuntimeArchitecture`'s full value list is `ARM64 | X86_64`
/// (`smithy_query shape=AgentRuntimeArchitecture`), whose `X86_64` "is supported only with
/// Runtime platform version V2" (`smithy_query doc shape=AgentRuntimeArchitecture`), so the
/// other one is what a runtime on the default platform version resolves to.
pub const DEFAULT_AGENT_RUNTIME_ARCHITECTURE: &str = "ARM64";

/// The runtime platform a runtime created without a `platformVersion` of its own runs on.
/// `PlatformVersion` is a free string (len 1..128, pattern `^[^\s]+$`), so the value is the
/// service's own rather than one the model enumerates.
pub const DEFAULT_RUNTIME_PLATFORM_VERSION: &str = "V1";

/// Whether the microVM metadata service of a runtime stored without a
/// `metadataConfiguration` of its own requires MMDSv2. Set, so a runtime "will only accept
/// MMDSv2 requests" (`smithy_query doc shape=RuntimeMetadataConfiguration
/// member=requireMMDSV2`) unless a caller asks otherwise.
pub const DEFAULT_REQUIRE_MMDS_V2: bool = true;

/// The version of the service-managed compute an agent runtime runs on. No operation of
/// this API takes a member naming it, so every stored version carries this one.
pub const MANAGED_COMPUTE_VERSION: &str = "V1";

/// The CPU configuration to store for a request: the caller's list, or the one entry the
/// service resolves for a request that names none.
///
/// An EMPTY list is the caller's own — `CpuConfigurations` constrains only the maximum
/// (`@length max 1`) — so only an absent member takes the default.
pub fn effective_cpu_configurations(
    requested: Option<Vec<CpuConfiguration>>,
) -> Vec<CpuConfiguration> {
    requested.unwrap_or_else(|| {
        vec![CpuConfiguration {
            architecture: DEFAULT_AGENT_RUNTIME_ARCHITECTURE.to_string(),
        }]
    })
}

/// The runtime platform version to store for a request: the caller's, or the service's own.
pub fn effective_platform_version(requested: Option<String>) -> Option<String> {
    Some(requested.unwrap_or_else(|| DEFAULT_RUNTIME_PLATFORM_VERSION.to_string()))
}

/// The metadata-service configuration to store for a request: the caller's, or the one the
/// service resolves for a request that names none.
pub fn effective_metadata_configuration(
    requested: Option<RuntimeMetadataConfiguration>,
) -> Option<RuntimeMetadataConfiguration> {
    Some(requested.unwrap_or(RuntimeMetadataConfiguration {
        require_mmdsv2: DEFAULT_REQUIRE_MMDS_V2,
    }))
}
