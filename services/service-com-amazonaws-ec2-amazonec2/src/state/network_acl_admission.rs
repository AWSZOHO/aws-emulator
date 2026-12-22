// SPDX-License-Identifier: CC0-1.0

//! Whether the NETWORK ACL of a subnet admits one packet crossing that subnet's boundary.
//!
//! A network ACL is a filter on a SUBNET rather than on an interface: "a network ACL allows or
//! denies specific inbound or outbound traffic at the subnet level" (Amazon VPC User Guide,
//! "Control subnet traffic with network access control lists"). Three things follow, and they
//! are what this module is:
//!
//! * the entries are NUMBERED and the first match decides — "we evaluate the rules in order,
//!   starting with the lowest numbered rule … as soon as a rule matches traffic, it's applied
//!   regardless of any higher-numbered rule that might contradict it" — so a packet is decided
//!   by one entry and never by the sum of them, which is the opposite of how a security group's
//!   permissive rules add up ([`super::security_group_admission`]);
//! * a packet no entry matches is denied, every ACL ending with the catch-all deny this crate
//!   writes onto one ([`super::DEFAULT_NETWORK_ACL_DENY_RULE_NUMBER`]);
//! * each DIRECTION is a set of its own ("each network ACL has a set of numbered ingress rules
//!   and a separate set of numbered egress rules", `CreateNetworkAclEntry`), and the two are
//!   read independently of each other — a network ACL is STATELESS, so a reply is decided by the
//!   entries its own direction holds and not by the entry that let the request through.
//!
//! This is the ONE place this crate decides that question, so the admission a packet of a
//! guest's own program meets ([`super::guest_network_paths`]) and the one a path analysis
//! reports ([`super::reachability_trace`]) read one ACL the same way.
//!
//! Which ACL decides is a fact of the SUBNET: the ACL whose associations name it, and failing
//! that the default ACL of its VPC, which is what a subnet no caller has associated with an ACL
//! of its own is associated with ([`ComAmazonawsEc2Amazonec2State::insert_subnet`] records that
//! association). A subnet this store holds no ACL for at all is filtered by nothing: there is no
//! ACL to read, which is not the same thing as an ACL that denies.

use super::{
    cidr_block_contains_address, ComAmazonawsEc2Amazonec2State, ALL_IP_PROTOCOLS, MAX_PORT,
    RULE_ACTION_ALLOW,
};
use crate::ops::types::{NetworkAcl, NetworkAclEntry};

/// The entry of `entries` that decides a packet of `protocol` to `port` whose other end is
/// covered by `peer_covered_by`, in the direction `egress` — the FIRST match in rule-number
/// order, and `None` when the ACL holds no entry matching the packet at all.
///
/// `protocol` is the word a packet's protocol is named by (`tcp`, `udp`), which an entry names
/// as a number — "the protocol number. A value of `-1` means all protocols"
/// (`NetworkAclEntry$Protocol`) — so the two are compared through the one reading of that
/// number this crate has ([`super::protocol_number`]). `port` is the packet's destination port,
/// and `None` leaves the port unconstrained, which is what a question about every port of a
/// protocol is.
///
/// `peer_covered_by` answers whether one entry's own range ("the IPv4 network range to allow or
/// deny, in CIDR notation", `$CidrBlock`) covers the other end of the packet: ONE address for a
/// packet between two interfaces, a range for an end that is a gateway. An entry carrying no
/// range at all matches nothing, the range being what says whose traffic the rule is about.
#[must_use]
pub fn first_matching_network_acl_entry<'a>(
    entries: &'a [NetworkAclEntry],
    egress: bool,
    protocol: &str,
    port: Option<i32>,
    peer_covered_by: &dyn Fn(&str) -> bool,
) -> Option<&'a NetworkAclEntry> {
    let mut numbered: Vec<&NetworkAclEntry> = entries
        .iter()
        .filter(|entry| entry.egress.unwrap_or(false) == egress)
        .collect();
    numbered.sort_by_key(|entry| entry.rule_number.unwrap_or(i32::MAX));
    numbered
        .into_iter()
        .find(|entry| entry_matches(entry, protocol, port, peer_covered_by))
}

/// Whether the entry that decided is one that ADMITS the packet: the `allow` of the modelled
/// `RuleAction`, every other answer — a `deny` entry and no entry at all — denying it.
#[must_use]
pub fn network_acl_entry_admits(entry: Option<&NetworkAclEntry>) -> bool {
    entry.is_some_and(|entry| entry.rule_action.as_deref() == Some(RULE_ACTION_ALLOW))
}

/// Whether `entries` admit a packet of `protocol` to `port` whose other end is the ADDRESS
/// `peer_address`, in the direction `egress`.
///
/// [`first_matching_network_acl_entry`] for the case every packet between two interfaces of this
/// account is: one address at the other end, compared against each entry's range through the one
/// reading of that question this crate has ([`cidr_block_contains_address`]).
#[must_use]
pub fn network_acl_admits(
    entries: &[NetworkAclEntry],
    egress: bool,
    protocol: &str,
    peer_address: &str,
    port: u16,
) -> bool {
    network_acl_entry_admits(first_matching_network_acl_entry(
        entries,
        egress,
        protocol,
        Some(i32::from(port)),
        &|block| cidr_block_contains_address(block, peer_address),
    ))
}

/// Does ONE entry match the packet: its protocol, its port and the other end's address all
/// named by that same entry?
fn entry_matches(
    entry: &NetworkAclEntry,
    protocol: &str,
    port: Option<i32>,
    peer_covered_by: &dyn Fn(&str) -> bool,
) -> bool {
    let stated = entry.protocol.as_deref().unwrap_or(ALL_IP_PROTOCOLS);
    if stated != ALL_IP_PROTOCOLS
        && Some(stated)
            != super::protocol_number(protocol)
                .map(|number| number.to_string())
                .as_deref()
    {
        return false;
    }
    if let (Some(port), Some(range)) = (port, entry.port_range.as_ref()) {
        // "The range of ports the rule applies to" (`$PortRange`): a rule that states only one
        // end of the range applies from there to the end of the port space, and one that states
        // no range at all — which every rule over all protocols is — applies to every port.
        let from = range.from.unwrap_or(0);
        let to = range.to.unwrap_or(MAX_PORT);
        if !(from..=to).contains(&port) {
            return false;
        }
    }
    entry.cidr_block.as_deref().is_some_and(peer_covered_by)
}

impl ComAmazonawsEc2Amazonec2State {
    /// The network ACL in force on the subnet `subnet_id` of the VPC `vpc_id`, as
    /// `(NetworkAclId, the ACL)` — the ACL whose associations name that subnet, and failing
    /// that the VPC's own default ACL (see the module docs).
    ///
    /// A READ: a subnet this store holds no ACL for is given none here, and answers `None` —
    /// nothing then filters its traffic.
    #[must_use]
    pub fn subnet_network_acl(
        &self,
        subnet_id: &str,
        vpc_id: &str,
    ) -> Option<(&String, &NetworkAcl)> {
        self.network_acls
            .iter()
            .find(|(_, network_acl)| {
                network_acl
                    .associations
                    .iter()
                    .flatten()
                    .any(|association| association.subnet_id.as_deref() == Some(subnet_id))
            })
            .or_else(|| {
                self.network_acls.iter().find(|(_, network_acl)| {
                    network_acl.vpc_id.as_deref() == Some(vpc_id)
                        && network_acl.is_default == Some(true)
                })
            })
    }

    /// The ENTRIES of that ACL, taken off the store for a caller that decides packets with this
    /// store's guard given up ([`super::guest_network_paths::GuestNetworkView`] is read before a
    /// guest's own program runs).
    ///
    /// `None` for a subnet this store holds no ACL for, which is filtered by nothing.
    #[must_use]
    pub fn subnet_network_acl_entries(
        &self,
        subnet_id: &str,
        vpc_id: &str,
    ) -> Option<Vec<NetworkAclEntry>> {
        let (_, network_acl) = self.subnet_network_acl(subnet_id, vpc_id)?;
        Some(network_acl.entries.clone().unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::PortRange;

    /// One caller-written entry.
    fn entry(
        rule_number: i32,
        egress: bool,
        protocol: &str,
        action: &str,
        cidr: &str,
        ports: Option<(i32, i32)>,
    ) -> NetworkAclEntry {
        NetworkAclEntry {
            cidr_block: Some(cidr.to_string()),
            egress: Some(egress),
            icmp_type_code: None,
            ipv6_cidr_block: None,
            port_range: ports.map(|(from, to)| PortRange {
                from: Some(from),
                to: Some(to),
            }),
            protocol: Some(protocol.to_string()),
            rule_action: Some(action.to_string()),
            rule_number: Some(rule_number),
        }
    }

    /// RULE: the entry that decides is the FIRST match in rule-number order, lowest first,
    /// whatever order the entries are held in — and a packet no entry matches is denied.
    ///
    /// The rows differ along what the rule generalises over: which of two contradicting entries
    /// carries the lower number, whether the matching entry allows or denies, and an ACL with no
    /// entry for the packet at all.
    #[test]
    fn the_lowest_numbered_matching_entry_decides() {
        let deny_first = vec![
            entry(200, true, "6", RULE_ACTION_ALLOW, "0.0.0.0/0", Some((0, 65_535))),
            entry(100, true, "6", "deny", "10.71.11.0/24", Some((8_080, 8_080))),
        ];
        let allow_first = vec![
            entry(100, true, "6", RULE_ACTION_ALLOW, "0.0.0.0/0", Some((0, 65_535))),
            entry(200, true, "6", "deny", "10.71.11.0/24", Some((8_080, 8_080))),
        ];
        // (case, the entries, the peer, the port, whether the packet is admitted)
        let rows: [(&str, &Vec<NetworkAclEntry>, &str, u16, bool); 5] = [
            ("a deny below the allow", &deny_first, "10.71.11.10", 8_080, false),
            ("an allow below the deny", &allow_first, "10.71.11.10", 8_080, true),
            (
                "an address the lower deny does not cover",
                &deny_first,
                "10.71.12.10",
                8_080,
                true,
            ),
            (
                "a port the lower deny does not cover",
                &deny_first,
                "10.71.11.10",
                443,
                true,
            ),
            (
                "an ACL holding no entry for the direction at all",
                &Vec::new(),
                "10.71.11.10",
                8_080,
                false,
            ),
        ];
        for (case, entries, peer, port, admitted) in rows {
            let answered = network_acl_admits(entries, true, "tcp", peer, port);
            assert_eq!(
                answered, admitted,
                "case {case:?}: expected the ACL to admit={admitted}, got {answered}"
            );
        }
    }

    /// RULE: each direction is a set of its own, so an entry written for one direction decides
    /// nothing about the other.
    #[test]
    fn each_direction_holds_its_own_entries() {
        let entries = vec![
            entry(100, false, "6", RULE_ACTION_ALLOW, "0.0.0.0/0", Some((0, 65_535))),
            entry(100, true, "6", "deny", "0.0.0.0/0", Some((0, 65_535))),
        ];
        for (case, egress, admitted) in [
            ("the ingress set, which allows", false, true),
            ("the egress set, which denies", true, false),
        ] {
            let answered = network_acl_admits(&entries, egress, "tcp", "10.71.11.10", 8_080);
            assert_eq!(
                answered, admitted,
                "case {case:?}: expected the ACL to admit={admitted}, got {answered}"
            );
        }
    }

    /// RULE: an entry applies to the protocol it names — the number of that protocol, or the
    /// `-1` that stands for every one of them.
    #[test]
    fn an_entry_applies_to_the_protocol_it_names() {
        // (case, the protocol the entry names, whether a TCP packet is denied by it)
        let rows: [(&str, &str, bool); 3] = [
            ("the packet's own protocol", "6", true),
            ("another protocol", "17", false),
            ("every protocol", ALL_IP_PROTOCOLS, true),
        ];
        for (case, protocol, denied) in rows {
            // The deny on that protocol, with the catch-all allow BENEATH it, so each case reads
            // whether the deny applies to a TCP packet rather than what an ACL holding no
            // matching entry does.
            let entries = vec![
                entry(
                    100,
                    true,
                    protocol,
                    "deny",
                    "0.0.0.0/0",
                    (protocol != ALL_IP_PROTOCOLS).then_some((0, 65_535)),
                ),
                entry(200, true, ALL_IP_PROTOCOLS, RULE_ACTION_ALLOW, "0.0.0.0/0", None),
            ];
            let answered = network_acl_admits(&entries, true, "tcp", "10.71.11.10", 8_080);
            assert_eq!(
                answered, !denied,
                "case {case:?}: expected the ACL to admit={}, got {answered}",
                !denied
            );
        }
    }
}
