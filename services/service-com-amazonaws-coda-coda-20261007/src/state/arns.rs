// SPDX-License-Identifier: CC0-1.0

//! The ARNs this service mints, and the resource types its errors name.
//!
//! Every ARN comes from the one builder below, so all four create paths agree on the
//! partition, the namespace, the Region segment and the account the emulator presents.

/// This service's ARN namespace (`OPERATIONS.md`: "ARN namespace: `coda`").
pub const ARN_SERVICE: &str = "coda";

/// IAM CODA ARNs carry no Region segment: every modelled ARN pattern of this service is
/// `^arn:aws[a-z0-9-]*:coda::…`, with nothing between the two colons that follow the
/// namespace.
const ARN_REGION: &str = "";

/// `ResourceType$CAPABILITY`, for the errors that name a capability.
pub const RESOURCE_TYPE_CAPABILITY: &str = "CAPABILITY";

/// `ResourceType$PACKAGE`, for the errors that name a package.
pub const RESOURCE_TYPE_PACKAGE: &str = "PACKAGE";

/// `ResourceType$ACCESS_GROUP`, for the errors that name an access group.
pub const RESOURCE_TYPE_ACCESS_GROUP: &str = "ACCESS_GROUP";

/// `ResourceType$DELEGATION`, for the errors that name a delegation.
pub const RESOURCE_TYPE_DELEGATION: &str = "DELEGATION";

/// The `ServiceQuotaExceededException$ServiceCode` of this service's quotas — its
/// endpoint prefix, the code Service Quotas keys a service by.
pub const SERVICE_CODE: &str = "coda";

/// The resource-id segment of a minted ARN, for the `sequence`th resource of this store.
///
/// Every ARN pattern of this service ends in `[a-z0-9]{1,64}`, so the id is lowercase
/// hexadecimal: 16 digits, which no sequence this store can reach overflows.
pub fn resource_id(sequence: u64) -> String {
    format!("{sequence:016x}")
}

/// The one ARN builder every create path mints through.
///
/// `resource_kind` is the resource segment the modelled pattern names (`capability`,
/// `package`, `access-group`, `delegation`); the account segment is the single canonical
/// one every emulated ARN carries ([`::engine::emulator_arn`]).
fn coda_arn(resource_kind: &str, sequence: u64) -> String {
    ::engine::emulator_arn(
        ARN_SERVICE,
        ARN_REGION,
        &format!("{resource_kind}/{}", resource_id(sequence)),
    )
}

/// The `CapabilityArn` of the `sequence`th minted resource.
pub fn capability_arn(sequence: u64) -> String {
    coda_arn("capability", sequence)
}

/// The `PackageArn` of the `sequence`th minted resource.
pub fn package_arn(sequence: u64) -> String {
    coda_arn("package", sequence)
}

/// The `AccessGroupArn` of the `sequence`th minted resource.
pub fn access_group_arn(sequence: u64) -> String {
    coda_arn("access-group", sequence)
}

/// The `DelegationArn` of the `sequence`th minted resource.
pub fn delegation_arn(sequence: u64) -> String {
    coda_arn("delegation", sequence)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::ComAmazonawsCodaCoda20261007State;

    /// One resource family: the resource segment its pattern names, and the minter.
    type Family = (&'static str, fn(u64) -> String);

    /// Whether `arn` satisfies `^arn:aws[a-z0-9-]*:coda::(aws|[0-9]{12}):<kind>/[a-z0-9]{1,64}$`,
    /// the shape every one of this service's ARN patterns takes.
    fn matches_pattern(arn: &str, kind: &str) -> bool {
        let Some(rest) = arn.strip_prefix("arn:aws") else {
            return false;
        };
        let Some((partition_suffix, rest)) = rest.split_once(":coda::") else {
            return false;
        };
        let partition_ok = partition_suffix
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        let Some((account, resource)) = rest.split_once(':') else {
            return false;
        };
        let account_ok =
            account == "aws" || (account.len() == 12 && account.bytes().all(|b| b.is_ascii_digit()));
        let Some(id) = resource.strip_prefix(&format!("{kind}/")) else {
            return false;
        };
        let id_ok = (1..=64).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
        partition_ok && account_ok && id_ok
    }

    /// Every minted ARN satisfies its own modelled pattern, over a span of sequence
    /// numbers rather than the first one only.
    #[test]
    fn minted_arns_match_their_modelled_patterns() {
        let families: [Family; 4] = [
            ("capability", capability_arn),
            ("package", package_arn),
            ("access-group", access_group_arn),
            ("delegation", delegation_arn),
        ];
        for sequence in [1_u64, 2, 15, 256, 1_000_000, u64::MAX] {
            for (kind, mint) in families {
                let arn = mint(sequence);
                assert!(
                    matches_pattern(&arn, kind),
                    "case {kind} #{sequence}: expected an ARN matching the modelled \
                     pattern, got {arn:?}"
                );
            }
        }
    }

    /// Distinct sequence numbers mint distinct ARNs, so no two resources of one family
    /// collide.
    #[test]
    fn distinct_sequences_mint_distinct_arns() {
        let mut store = ComAmazonawsCodaCoda20261007State::default();
        let first = store.next_sequence();
        let second = store.next_sequence();
        assert_ne!(
            capability_arn(first),
            capability_arn(second),
            "case consecutive: two creates must not mint the same CapabilityArn"
        );
    }
}
