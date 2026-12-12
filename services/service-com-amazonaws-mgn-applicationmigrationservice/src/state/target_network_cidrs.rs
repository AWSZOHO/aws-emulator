// SPDX-License-Identifier: CC0-1.0

//! The target-network subnets the SERVICE provisions, and the range it provisions them
//! from.
//!
//! A target network's `inboundCidr` is the caller's own addressing — the block its traffic
//! arrives on — and nothing the service can choose for it. The `outboundCidr` and the
//! `inspectionCidr` are the blocks the subnets the SERVICE creates for the migration live
//! in, so a definition whose create named none is provisioned them here, out of the shared
//! address space ([`SERVICE_PROVISIONED_SPACE`]) that exists for addressing a provider
//! assigns rather than a customer: a block out of it cannot collide with the caller's own
//! plan.
//!
//! The blocks are handed out in order, the lowest free one first, so no two definitions of
//! one account are provisioned the same block and a definition reads back the block it was
//! given. Which blocks are free is read off the definitions the account holds, so the
//! allocation needs no counter beside them and a removed definition releases its blocks.

use std::collections::BTreeSet;

use super::*;

/// The shared address space the service provisions a target network's own subnets from,
/// as a CIDR: `100.64.0.0/10`, the range reserved for addressing assigned by the provider
/// rather than by the customer (RFC 6598).
pub const SERVICE_PROVISIONED_SPACE: &str = "100.64.0.0/10";

/// The first octet of [`SERVICE_PROVISIONED_SPACE`], and the range its second octet covers:
/// `100.64.0.0` through `100.127.255.255`.
const SPACE_FIRST_OCTET: u32 = 100;
const SPACE_SECOND_OCTET_FIRST: u32 = 64;
const SPACE_SECOND_OCTET_LAST: u32 = 127;

/// The prefix length of one provisioned block. A `/24` is the smallest block the modelled
/// `Cidr` pattern admits at the narrow end of its range (`smithy_query(query="shape",
/// shape="Cidr")`: the pattern's prefix group is `1[6-9]|2[0-8]`), and one subnet's worth
/// of addresses.
const BLOCK_PREFIX: u32 = 24;

/// How many `/24` blocks [`SERVICE_PROVISIONED_SPACE`] holds: the space is a `/10`, so
/// `2^(24-10)`.
const BLOCK_COUNT: u32 = 1 << (BLOCK_PREFIX - 10);

/// The first block the service hands out. Block 0 is the space's own first block
/// (`100.64.0.0/24`), which is left to the network itself rather than handed to a
/// definition.
const FIRST_BLOCK: u32 = 1;

/// The `Cidr` of the block at `index` of [`SERVICE_PROVISIONED_SPACE`]: the space's base
/// address advanced by `index` blocks of [`BLOCK_PREFIX`].
fn block(index: u32) -> String {
    let second = SPACE_SECOND_OCTET_FIRST + index / 256;
    let third = index % 256;
    format!("{SPACE_FIRST_OCTET}.{second}.{third}.0/{BLOCK_PREFIX}")
}

/// The index of the block `cidr` names, or `None` when `cidr` is not a `/24` block of
/// [`SERVICE_PROVISIONED_SPACE`] — a CIDR of the caller's own addressing, one of this space
/// at another prefix length, or text that is no dotted-quad CIDR at all.
///
/// Every octet is read as the `u8` an octet is, so a value outside `0..=255` is no octet and
/// the text it came from names no block: the index arithmetic below is then bounded by the
/// space's own size ([`BLOCK_COUNT`]) whatever a request carries.
fn block_index(cidr: &str) -> Option<u32> {
    let (address, prefix) = cidr.split_once('/')?;
    if prefix.parse::<u32>().ok()? != BLOCK_PREFIX {
        return None;
    }
    let mut octets = address.split('.');
    let first = u32::from(octets.next()?.parse::<u8>().ok()?);
    let second = u32::from(octets.next()?.parse::<u8>().ok()?);
    let third = u32::from(octets.next()?.parse::<u8>().ok()?);
    let fourth = u32::from(octets.next()?.parse::<u8>().ok()?);
    if octets.next().is_some() || first != SPACE_FIRST_OCTET || fourth != 0 {
        return None;
    }
    if !(SPACE_SECOND_OCTET_FIRST..=SPACE_SECOND_OCTET_LAST).contains(&second) {
        return None;
    }
    Some((second - SPACE_SECOND_OCTET_FIRST) * 256 + third)
}

/// Whether `cidr` is a block of the space the service provisions from — what tells a block
/// the SERVICE gave a definition from a CIDR the caller named itself.
pub fn is_service_provisioned_cidr(cidr: &str) -> bool {
    block_index(cidr).is_some()
}

impl ComAmazonawsMgnApplicationmigrationserviceState {
    /// Provision the target-network blocks `configuration` names none for, in the order
    /// the service hands them out: the inspection subnet, then the outbound one.
    ///
    /// Each takes the lowest block of [`SERVICE_PROVISIONED_SPACE`] no definition of
    /// `account_id` holds and this configuration does not name itself, so two definitions
    /// of one account are never provisioned the same block. A member the caller named is
    /// left exactly as it named it, and `inboundCidr` — the caller's own addressing — is
    /// never provisioned.
    ///
    /// Called where a definition is CREATED, so the blocks are part of the stored record
    /// every later read reports, rather than a value computed per read.
    pub fn provision_target_network_cidrs(
        &self,
        account_id: &str,
        configuration: &mut NetworkMigrationDefinitionConfiguration,
    ) {
        let mut taken: BTreeSet<u32> = self
            .network_migration_definitions_of(account_id)
            .into_iter()
            .flat_map(|definition| {
                let network = &definition.configuration.target_network;
                [
                    network.inbound_cidr.clone(),
                    network.outbound_cidr.clone(),
                    network.inspection_cidr.clone(),
                ]
            })
            .flatten()
            .filter_map(|cidr| block_index(&cidr))
            .collect();
        // The plan this request carries holds its own blocks: a caller that named a block
        // of this space is not handed it a second time.
        for named in [
            configuration.target_network.inbound_cidr.as_deref(),
            configuration.target_network.outbound_cidr.as_deref(),
            configuration.target_network.inspection_cidr.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if let Some(index) = block_index(named) {
                taken.insert(index);
            }
        }

        for provisioned in [
            &mut configuration.target_network.inspection_cidr,
            &mut configuration.target_network.outbound_cidr,
        ] {
            if provisioned.is_some() {
                continue;
            }
            // A space with no block left provisions none rather than handing out one it
            // cannot address: the store is bounded far below that, so nothing reaches it.
            let Some(index) = (FIRST_BLOCK..BLOCK_COUNT).find(|index| !taken.contains(index))
            else {
                continue;
            };
            taken.insert(index);
            *provisioned = Some(block(index));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a block of the provisioned space reads back as the index it was rendered
    /// from, and a CIDR outside that space — the caller's own addressing, or a block of
    /// the space at another prefix length — is no block of it at all.
    ///
    /// The rows span what the reading generalises over: the first block handed out, one
    /// inside the first 256, the first block of the next second-octet step, the last block
    /// of the space, the space's own first block, and the forms that are not blocks.
    #[test]
    fn a_block_reads_back_as_the_index_it_was_rendered_from() {
        for (case, index, rendered) in [
            ("the first block handed out", FIRST_BLOCK, "100.64.1.0/24"),
            ("the block after it", 2, "100.64.2.0/24"),
            ("the last block of one second octet", 255, "100.64.255.0/24"),
            ("the first block of the next", 256, "100.65.0.0/24"),
            ("the last block of the space", BLOCK_COUNT - 1, "100.127.255.0/24"),
            ("the space's own first block", 0, "100.64.0.0/24"),
        ] {
            assert_eq!(
                block(index),
                rendered,
                "case {case:?}: expected block {index} to render as {rendered}"
            );
            assert_eq!(
                block_index(rendered),
                Some(index),
                "case {case:?}: expected {rendered} to read back as block {index}"
            );
            assert!(
                is_service_provisioned_cidr(rendered),
                "case {case:?}: {rendered} is a block of the provisioned space"
            );
        }

        for (case, outside) in [
            ("a caller's own plan", "10.96.0.0/24"),
            ("another provider range", "192.168.1.0/24"),
            ("the space at another prefix length", "100.64.1.0/28"),
            ("an address inside a block", "100.64.1.7/24"),
            ("the octet below the space", "100.63.1.0/24"),
            ("the octet above it", "100.128.1.0/24"),
            ("an octet above 255", "100.65.256.0/24"),
            ("an octet past what an octet can hold", "100.65.4294967290.0/24"),
            ("an octet that would overflow the index", "100.4294967295.4294967295.0/24"),
            ("a negative octet", "100.64.-1.0/24"),
            ("not a CIDR at all", "100.64.1.0"),
            ("too many octets", "100.64.1.0.0/24"),
            ("too few octets", "100.64.1/24"),
            ("no prefix length a number names", "100.64.1.0/twenty-four"),
        ] {
            assert_eq!(
                block_index(outside),
                None,
                "case {case:?}: {outside} is no block of the provisioned space"
            );
            assert!(
                !is_service_provisioned_cidr(outside),
                "case {case:?}: {outside} is no block of the provisioned space"
            );
        }
    }
}
