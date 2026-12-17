// SPDX-License-Identifier: CC0-1.0

//! The resource a `ResourceArn` names, and the tags that resource carries.
//!
//! Part of [`crate::state`] — the records themselves live there, each already holding the
//! `Tags` its create recorded, and this module holds the one question every tag operation
//! asks first: WHICH stored resource does a caller-supplied ARN name? Resolving it here
//! rather than in a handler is what keeps a tag read and a tag write from disagreeing about
//! which resource an ARN addresses, or about how a value that addresses none is refused.
//!
//! # The rule
//!
//! A resource of this service is addressed by the ARN this service minted for it, so an ARN
//! names a resource exactly when some stored record carries that ARN: the resource segment
//! says which kind and which key, and the partition, Region and account say which endpoint
//! and account hold it. A value that is not an ARN of this service's own namespace can name
//! no resource of this API at all, so it is refused as bad INPUT before any lookup; an ARN
//! of this namespace that no stored record carries names a resource the account does not
//! hold, so it is refused as missing — in the very words the kind's own reader refuses a
//! missing one with, so one resource reads the same whichever operation addressed it.
//!
//! The ARN itself is read by the workspace's one caller-supplied-ARN parse,
//! [`::service_common::arn`], so this service does not decide for itself what an ARN is.
//! What belongs here is only what is its own: which vendor its ARNs carry, which stored
//! resources a tag call can reach, and how each refusal is worded.

use super::*;

/// A stored resource that carries tags, as a `ResourceArn` resolves to it.
///
/// One variant per resource kind this service mints an ARN for, each holding that
/// resource's own store key, so the tags are read off the one stored record rather than off
/// a copy taken while the ARN was being resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaggedResource {
    /// A destination, by its `Name`.
    Destination(String),
    /// A wireless device, by its `Id`.
    WirelessDevice(String),
    /// A wireless gateway, by its `Id`.
    WirelessGateway(String),
    /// A device profile, by its `Id`.
    DeviceProfile(String),
    /// A service profile, by its `Id`.
    ServiceProfile(String),
    /// A multicast group, by its `Id`.
    MulticastGroup(String),
    /// A FUOTA task, by its `Id`.
    FuotaTask(String),
    /// A wireless gateway task definition, by its `Id`.
    WirelessGatewayTaskDefinition(String),
    /// A network analyzer configuration, by its `Name`.
    NetworkAnalyzerConfiguration(String),
}

/// Why a `ResourceArn` a request gave reaches no stored resource, as the refusal the
/// operation that named it answers with.
///
/// The distinction is the client-visible one: a value that can address no resource of this
/// API at all is a bad request, which no later state can make good, while an ARN of this
/// service naming no stored record is a resource the account does not hold — which creating
/// it would make good.
#[derive(Debug)]
pub enum UnreachableTaggedResource {
    /// The value is not an ARN of this service's namespace, so it addresses nothing this
    /// API can reach. `ValidationException`, HTTP 400.
    Invalid(ValidationException),
    /// An ARN of this service that no stored record carries. `ResourceNotFoundException`,
    /// HTTP 404.
    NotFound(ResourceNotFoundException),
}

/// The `ResourceType` a device profile's refusals name, as the resource segment of its ARN
/// spells the kind ([`device_profile_arn`]).
pub const DEVICE_PROFILE_RESOURCE_TYPE: &str = "DeviceProfile";

/// The `ResourceType` a service profile's refusals name, as the resource segment of its ARN
/// spells the kind ([`service_profile_arn`]).
pub const SERVICE_PROFILE_RESOURCE_TYPE: &str = "ServiceProfile";

/// The `ResourceType` a wireless gateway task definition's refusals name, as the resource
/// segment of its ARN spells the kind ([`wireless_gateway_task_definition_arn`]).
pub const WIRELESS_GATEWAY_TASK_DEFINITION_RESOURCE_TYPE: &str = "WirelessGatewayTaskDefinition";

/// Every resource kind of this service a `ResourceArn` can address, spelled as the resource
/// segment of that kind's ARN spells it.
///
/// One list, so a tag operation reaches exactly the kinds this service mints an ARN for —
/// and no caller of it has to restate them.
pub const TAGGABLE_RESOURCE_TYPES: &[&str] = &[
    DESTINATION_RESOURCE_TYPE,
    WIRELESS_DEVICE_RESOURCE_TYPE,
    WIRELESS_GATEWAY_RESOURCE_TYPE,
    DEVICE_PROFILE_RESOURCE_TYPE,
    SERVICE_PROFILE_RESOURCE_TYPE,
    MULTICAST_GROUP_RESOURCE_TYPE,
    FUOTA_TASK_RESOURCE_TYPE,
    WIRELESS_GATEWAY_TASK_DEFINITION_RESOURCE_TYPE,
    NETWORK_ANALYZER_CONFIGURATION_RESOURCE_TYPE,
];

/// The `ValidationException` body for a `ResourceArn` that is not an ARN of a resource this
/// service's API can address: not a well-formed ARN at all, one naming another vendor, or
/// one naming no resource kind this service mints.
///
/// The sentence is [`MALFORMED_IDENTIFIER_MESSAGE`] — the one text this service refuses a
/// request value whose FORM it could not read with — rather than a second wording of the
/// same error class, and it interpolates nothing: the refusal is of the request, so it
/// discloses neither the value nor which resources exist.
#[must_use]
pub fn invalid_resource_arn() -> ValidationException {
    ValidationException {
        message: Some(MALFORMED_IDENTIFIER_MESSAGE.to_string()),
    }
}

/// The `ResourceNotFoundException` body for an ARN of this service naming a resource of
/// kind `resource_type`, keyed `resource_id`, that the account does not hold.
///
/// Each kind's own refusal, so a resource a tag call cannot resolve is refused in exactly
/// the words that kind's reader refuses a missing one with; a kind outside
/// [`TAGGABLE_RESOURCE_TYPES`] never reaches here (it is refused as invalid input), and the
/// fallback words it the way this service words the class generally.
#[must_use]
pub fn tagged_resource_not_found(
    resource_type: &str,
    resource_id: &str,
) -> ResourceNotFoundException {
    match resource_type {
        DESTINATION_RESOURCE_TYPE => destination_not_found(),
        WIRELESS_DEVICE_RESOURCE_TYPE => wireless_device_not_found(resource_id),
        WIRELESS_GATEWAY_RESOURCE_TYPE => wireless_gateway_not_found(),
        DEVICE_PROFILE_RESOURCE_TYPE => device_profile_not_found(resource_id),
        MULTICAST_GROUP_RESOURCE_TYPE => multicast_group_not_found(resource_id),
        FUOTA_TASK_RESOURCE_TYPE => fuota_task_not_found(resource_id),
        WIRELESS_GATEWAY_TASK_DEFINITION_RESOURCE_TYPE => {
            wireless_gateway_task_definition_not_found(resource_id)
        }
        NETWORK_ANALYZER_CONFIGURATION_RESOURCE_TYPE => {
            network_analyzer_configuration_not_found(resource_id)
        }
        // A service profile's refusal is the type-and-id sentence itself, as its own reader
        // words it; stated here rather than left to the fallback so every listed kind names
        // its own wording and the fallback stays unreachable.
        SERVICE_PROFILE_RESOURCE_TYPE => {
            resource_not_found(SERVICE_PROFILE_RESOURCE_TYPE, resource_id)
        }
        other => resource_not_found(other, resource_id),
    }
}

impl ComAmazonawsIotwirelessIotwirelessState {
    /// The stored resource whose tags `resource_arn` names.
    ///
    /// The ARN is read through the workspace's one caller-supplied-ARN parse, narrowed to
    /// this service's own vendor: a value that is not such an ARN, or whose resource segment
    /// names no kind this service mints, addresses nothing this API can reach and is refused
    /// as invalid input. An ARN that does name one is resolved against the store that holds
    /// that kind, and accepted only where the record it finds carries THAT ARN — so an ARN
    /// of another Region, partition or account, which this service never minted for the
    /// record, names no resource of this account either.
    pub fn resolve_tagged_resource(
        &self,
        resource_arn: &str,
    ) -> Result<TaggedResource, UnreachableTaggedResource> {
        let Some(arn) = ::service_common::arn::parse_of(resource_arn, ARN_SERVICE) else {
            return Err(UnreachableTaggedResource::Invalid(invalid_resource_arn()));
        };
        let resource_type = arn.resource_type();
        if !TAGGABLE_RESOURCE_TYPES.contains(&resource_type) {
            return Err(UnreachableTaggedResource::Invalid(invalid_resource_arn()));
        }
        // The resource's own key: everything the resource segment carries after the kind.
        // An ARN naming a kind but no key at all resolves to nothing, like any other key the
        // store does not hold.
        let key = ::service_common::arn::resource_id_of_type(resource_arn, resource_type)
            .unwrap_or_default();
        // The candidate the kind's own store holds under that key, paired with the ARN that
        // record carries.
        let candidate: Option<(&str, TaggedResource)> = match resource_type {
            DESTINATION_RESOURCE_TYPE => self
                .destinations
                .get(key)
                .map(|r| (r.arn.as_str(), TaggedResource::Destination(key.to_string()))),
            WIRELESS_DEVICE_RESOURCE_TYPE => self
                .wireless_devices
                .get(key)
                .map(|r| (r.arn.as_str(), TaggedResource::WirelessDevice(key.to_string()))),
            WIRELESS_GATEWAY_RESOURCE_TYPE => self
                .wireless_gateways
                .get(key)
                .map(|r| (r.arn.as_str(), TaggedResource::WirelessGateway(key.to_string()))),
            DEVICE_PROFILE_RESOURCE_TYPE => self
                .device_profiles
                .get(key)
                .map(|r| (r.arn.as_str(), TaggedResource::DeviceProfile(key.to_string()))),
            SERVICE_PROFILE_RESOURCE_TYPE => self
                .service_profiles
                .get(key)
                .map(|r| (r.arn.as_str(), TaggedResource::ServiceProfile(key.to_string()))),
            MULTICAST_GROUP_RESOURCE_TYPE => self
                .multicast_groups
                .get(key)
                .map(|r| (r.arn.as_str(), TaggedResource::MulticastGroup(key.to_string()))),
            FUOTA_TASK_RESOURCE_TYPE => self
                .fuota_tasks
                .get(key)
                .map(|r| (r.arn.as_str(), TaggedResource::FuotaTask(key.to_string()))),
            WIRELESS_GATEWAY_TASK_DEFINITION_RESOURCE_TYPE => {
                self.wireless_gateway_task_definitions.get(key).map(|r| {
                    (
                        r.arn.as_str(),
                        TaggedResource::WirelessGatewayTaskDefinition(key.to_string()),
                    )
                })
            }
            NETWORK_ANALYZER_CONFIGURATION_RESOURCE_TYPE => {
                self.network_analyzer_configurations.get(key).map(|r| {
                    (
                        r.arn.as_str(),
                        TaggedResource::NetworkAnalyzerConfiguration(key.to_string()),
                    )
                })
            }
            // Unreachable: a kind outside the list above was refused as invalid input.
            _ => None,
        };
        candidate
            // The whole ARN — not just its kind and key — identifies the resource, so a
            // record is the one addressed only where it carries the ARN the request gave.
            .filter(|(stored, _)| *stored == resource_arn)
            .map(|(_, resolved)| resolved)
            .ok_or_else(|| {
                UnreachableTaggedResource::NotFound(tagged_resource_not_found(resource_type, key))
            })
    }

    /// The tags stored on `resource`, in the order they were recorded, or `None` for a
    /// resource this store no longer holds — which a caller that resolved `resource` under
    /// the same lock never sees.
    ///
    /// The one place a tag read reaches, so the tags an operation reports are the ones the
    /// resource's own record carries rather than a second copy beside it.
    #[must_use]
    pub fn tags_of(&self, resource: &TaggedResource) -> Option<&[Tag]> {
        match resource {
            TaggedResource::Destination(name) => {
                self.destinations.get(name).map(|r| r.tags.as_slice())
            }
            TaggedResource::WirelessDevice(id) => {
                self.wireless_devices.get(id).map(|r| r.tags.as_slice())
            }
            TaggedResource::WirelessGateway(id) => {
                self.wireless_gateways.get(id).map(|r| r.tags.as_slice())
            }
            TaggedResource::DeviceProfile(id) => {
                self.device_profiles.get(id).map(|r| r.tags.as_slice())
            }
            TaggedResource::ServiceProfile(id) => {
                self.service_profiles.get(id).map(|r| r.tags.as_slice())
            }
            TaggedResource::MulticastGroup(id) => {
                self.multicast_groups.get(id).map(|r| r.tags.as_slice())
            }
            TaggedResource::FuotaTask(id) => self.fuota_tasks.get(id).map(|r| r.tags.as_slice()),
            TaggedResource::WirelessGatewayTaskDefinition(id) => self
                .wireless_gateway_task_definitions
                .get(id)
                .map(|r| r.tags.as_slice()),
            TaggedResource::NetworkAnalyzerConfiguration(name) => self
                .network_analyzer_configurations
                .get(name)
                .map(|r| r.tags.as_slice()),
        }
    }

    /// The tags the resource `resource_arn` names carries, in the order they were recorded,
    /// or the refusal that ARN earns.
    ///
    /// What a tag READ asks: the resolution and the read in one call, under one borrow of the
    /// store, so a resolved resource cannot be absent by the time its tags are read. A tag
    /// WRITE resolves through [`Self::resolve_tagged_resource`] instead, because it needs the
    /// resource itself rather than a borrow of its tags.
    pub fn tags_for_resource_arn(
        &self,
        resource_arn: &str,
    ) -> Result<&[Tag], UnreachableTaggedResource> {
        let resource = self.resolve_tagged_resource(resource_arn)?;
        // The resolution above found the record in this same borrow, so its tags are there.
        Ok(self.tags_of(&resource).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the kinds a `ResourceArn` can address are exactly the kinds this service mints
    /// an ARN for, spelled the same way — so the resource segment of every ARN this service
    /// hands out is one [`TAGGABLE_RESOURCE_TYPES`] names.
    ///
    /// Asserted against the minters themselves rather than against a second list of literals,
    /// so a kind whose ARN segment is ever respelled cannot silently stop resolving.
    #[test]
    fn every_minted_arn_names_a_taggable_resource_type() {
        let region = "eu-west-1";
        let key = "Resource1";
        let minted: Vec<(&str, String)> = vec![
            ("destination", destination_arn(region, key)),
            ("wireless device", wireless_device_arn(region, key)),
            ("wireless gateway", wireless_gateway_arn(region, key)),
            ("device profile", device_profile_arn(region, key)),
            ("service profile", service_profile_arn(region, key)),
            ("multicast group", multicast_group_arn(region, key)),
            ("fuota task", fuota_task_arn(region, key)),
            (
                "wireless gateway task definition",
                wireless_gateway_task_definition_arn(region, key),
            ),
            (
                "network analyzer configuration",
                network_analyzer_configuration_arn(region, key),
            ),
        ];
        assert_eq!(
            minted.len(),
            TAGGABLE_RESOURCE_TYPES.len(),
            "every taggable kind must be covered: {TAGGABLE_RESOURCE_TYPES:?}"
        );

        for (case, arn) in minted {
            let parsed = ::service_common::arn::parse_of(&arn, ARN_SERVICE)
                .unwrap_or_else(|| panic!("case {case:?}: {arn} must parse as an ARN of this service"));
            assert!(
                TAGGABLE_RESOURCE_TYPES.contains(&parsed.resource_type()),
                "case {case:?}: expected a kind in {TAGGABLE_RESOURCE_TYPES:?}, got {:?}",
                parsed.resource_type()
            );
            assert_eq!(
                ::service_common::arn::resource_id_of_type(&arn, parsed.resource_type()),
                Some(key),
                "case {case:?}: expected the resource key {key:?} back out of {arn}"
            );
        }
    }

    /// RULE: a value that is no ARN of this service's namespace addresses nothing this API
    /// can reach, so it is refused as invalid input — whatever the store holds.
    ///
    /// The rows span what the rule generalises over: no ARN at all, too few fields, another
    /// vendor, and an ARN of this service naming a kind it mints nothing of.
    #[test]
    fn a_value_that_is_no_resource_arn_of_this_service_is_invalid_input() {
        let store = ComAmazonawsIotwirelessIotwirelessState::default();
        let cases = [
            ("empty", String::new()),
            ("not an arn", "Destination/Dest1".to_string()),
            ("too few fields", "arn:aws:iotwireless:us-east-1".to_string()),
            (
                "another vendor",
                format!("arn:aws:iot:us-east-1:{}:thing/Dest1", ::engine::emulator_account_id()),
            ),
            (
                "a kind this service mints nothing of",
                ::engine::emulator_arn(ARN_SERVICE, "us-east-1", "Thing/Dest1"),
            ),
        ];

        for (case, arn) in cases {
            match store.resolve_tagged_resource(&arn) {
                Err(UnreachableTaggedResource::Invalid(refusal)) => assert_eq!(
                    refusal.message.as_deref(),
                    Some(MALFORMED_IDENTIFIER_MESSAGE),
                    "case {case:?}: expected this service's own validation sentence, got {refusal:?}"
                ),
                other => panic!("case {case:?}: expected invalid input for {arn:?}, got {other:?}"),
            }
        }
    }
}
