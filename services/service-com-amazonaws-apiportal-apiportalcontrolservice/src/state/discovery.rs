// SPDX-License-Identifier: CC0-1.0

//! The discovery configuration: the singleton `PutDiscoveryConfiguration` writes and
//! `GetDiscoveryConfiguration` reads.
//!
//! `GetDiscoveryConfiguration` "retrieves the discovery configuration for the account and
//! region" (`smithy_query(query="doc", shape="GetDiscoveryConfiguration")`), and
//! `DiscoveryConfigurationData` is "an account-level discovery configuration"
//! (`smithy_query(query="doc", shape="DiscoveryConfigurationData")`), so there is at most
//! ONE of them in this store: the ARN carries no id segment
//! (`...:discoveryconfiguration`), nothing mints one, and the configuration exists only
//! from the first put onward. Every answer about it — the data a read reports, the status
//! it carries, the refusal when none was ever written — is computed from the one record
//! this module defines.

use std::collections::{BTreeMap, HashMap};

use crate::ops::types::DiscoveryConfigurationData;

/// The `ResourceNotFoundException` message for an account whose discovery configuration
/// was never written.
///
/// The whole sentence is fixed text: the configuration is a singleton of the account the
/// request was signed for, so there is no id or name to name in it. The shape's own
/// documentation ("The requested resource does not exist, or you do not have access to
/// it.") describes the error CLASS and is not the wire message.
pub const DISCOVERY_CONFIGURATION_NOT_FOUND_MESSAGE: &str =
    "No discovery configuration exists for account.";

/// `ENABLED` — the status of a configuration that has at least one discovery source, so
/// discovery runs for it.
///
/// `DiscoveryConfigurationStatus` is `DISABLED | ENABLED | UPDATING`
/// (`smithy_query(query="shape", shape="DiscoveryConfigurationStatus")`) and
/// `discoverySources` is documented as "the sources to discover APIs from. Omitting it
/// removes all sources, which stops discovery for this configuration."
/// (`smithy_query(query="doc", shape="PutDiscoveryConfigurationRequest",
/// member="discoverySources")`), so whether the configuration has a source is exactly
/// what decides between running and stopped.
pub const DISCOVERY_CONFIGURATION_STATUS_ENABLED: &str = "ENABLED";

/// `DISABLED` — the status of a configuration with no discovery source, per the same
/// documented sentence: with every source removed, discovery is stopped for it.
pub const DISCOVERY_CONFIGURATION_STATUS_DISABLED: &str = "DISABLED";

/// The `arn` of the account's discovery configuration in `region`.
///
/// `DiscoveryConfigurationArn`'s pattern is
/// `^arn:aws[a-z\-]*:apiportal:[a-z0-9\-]*:[0-9]{12}:discoveryconfiguration$`
/// (`smithy_query(query="shape", shape="DiscoveryConfigurationArn")`), so the resource
/// portion is the bare collection name with no id segment — the ARN form of a singleton.
pub fn discovery_configuration_arn(region: &str) -> String {
    ::engine::emulator_arn("apiportal", region, "discoveryconfiguration")
}

/// The account's discovery configuration, as the store holds it.
#[derive(Debug, Clone, Default)]
pub struct DiscoveryConfiguration {
    /// The `DiscoveryConfigurationArn`, minted by [`discovery_configuration_arn`] when
    /// the first put created the configuration and unchanged by every later put: the
    /// resource is the same singleton.
    pub arn: String,
    /// The `DiscoverySource` values discovery reads from. A put REPLACES the whole list,
    /// and a put that supplies none leaves it empty, which is what stops discovery.
    pub discovery_sources: Vec<String>,
    /// The `ResourceArn`s "to leave out of discovery", replaced by each put the same way.
    pub excluded_resources: Vec<String>,
    /// The `DiscoveryFeature` values enabled, replaced by each put: "omitting it disables
    /// all of them, as with the other fields".
    pub features: Vec<String>,
    /// When the put that created the configuration ran. A later put updates the
    /// configuration rather than replacing the resource, so this never moves again.
    pub created_at_millis: i64,
    /// When the last put wrote it.
    pub updated_at_millis: i64,
    /// The tags the configuration carries, which the put and the read both report.
    pub tags: BTreeMap<String, String>,
}

impl DiscoveryConfiguration {
    /// The configuration as the first put creates it: no sources, no exclusions, no
    /// features and no tags until that same put applies the ones it carried.
    pub fn new(arn: String, now_millis: i64) -> Self {
        Self {
            arn,
            discovery_sources: Vec::new(),
            excluded_resources: Vec::new(),
            features: Vec::new(),
            created_at_millis: now_millis,
            updated_at_millis: now_millis,
            tags: BTreeMap::new(),
        }
    }

    /// Replace the members a put supplied, dropping every one it omitted, and bump
    /// `updatedAt`.
    ///
    /// A put "creates or updates the discovery configuration"
    /// (`smithy_query(query="doc", shape="PutDiscoveryConfiguration")`) and each of its
    /// collection members is documented as removed by omission, so the configuration a
    /// put leaves behind is exactly the one it described — repeating the same put stores
    /// the same configuration. Tags are not one of those members: removing a tag is
    /// `UntagResource`'s job, so they are merged by the caller.
    pub fn apply_put(
        &mut self,
        discovery_sources: Vec<String>,
        excluded_resources: Vec<String>,
        features: Vec<String>,
        now_millis: i64,
    ) {
        self.discovery_sources = discovery_sources;
        self.excluded_resources = excluded_resources;
        self.features = features;
        self.updated_at_millis = now_millis;
    }

    /// The `DiscoveryConfigurationStatus` this configuration reports: see
    /// [`DISCOVERY_CONFIGURATION_STATUS_ENABLED`] and its `DISABLED` counterpart.
    pub fn status(&self) -> String {
        if self.discovery_sources.is_empty() {
            DISCOVERY_CONFIGURATION_STATUS_DISABLED.to_string()
        } else {
            DISCOVERY_CONFIGURATION_STATUS_ENABLED.to_string()
        }
    }

    /// This configuration as the `discoveryConfiguration` member of a response.
    ///
    /// `DiscoverySourceList`, `ResourceArnList` and `DiscoveryFeatureList` all admit the
    /// empty list (`ResourceArnList` carries `@length(min: 0, max: 50)` and the other two
    /// carry no bound at all), so "nothing configured" is reported as `[]` — a member
    /// that is present and empty — and a client walking any of them reads a list either
    /// way.
    pub fn data(&self) -> DiscoveryConfigurationData {
        DiscoveryConfigurationData {
            arn: self.arn.clone(),
            status: Some(self.status()),
            discovery_sources: Some(self.discovery_sources.clone()),
            excluded_resources: Some(self.excluded_resources.clone()),
            features: Some(self.features.clone()),
            created_at: Some(::aws_smithy_types::DateTime::from_millis(
                self.created_at_millis,
            )),
            updated_at: Some(::aws_smithy_types::DateTime::from_millis(
                self.updated_at_millis,
            )),
        }
    }

    /// `tags`, or `None` when the configuration carries none: `Tags` is
    /// `@length(min: 1, max: 50)`, so an empty map is not a value the shape admits.
    pub fn tags(&self) -> Option<HashMap<String, String>> {
        super::tags_or_none(&self.tags)
    }
}
