// SPDX-License-Identifier: CC0-1.0

//! What a CIDR block a collection is asked to hold must BE, and the sentence one that is
//! not a block at all is refused with.
//!
//! A CIDR collection "contains authoritative IP information mapping blocks to one or
//! multiple locations" (`ChangeCidrCollection`), so every entry of a change's `CidrList`
//! names a BLOCK of the address space: an IPv4 or IPv6 network address, a `/`, and the
//! number of leading bits the block covers. The modelled `Cidr` string says only that it is
//! 1 to 50 non-blank characters (`smithy_query(query="shape",shape="Cidr")`), so what makes
//! those characters a block is checked here — a string that does not spell one names no part
//! of the address space, and nothing can be mapped to a location by it.
//!
//! Three things are therefore asked of an entry, and each of them is a way an entry can name
//! nothing. The notation itself is read by the maintained reader (`ipnet::IpNet`), which
//! parses the address and holds the mask to the family's own width; the third is asked of the
//! network it hands back:
//!
//! * the address parses as an IPv4 or IPv6 address, so an octet or a group past the width of
//!   its field names no address;
//! * the mask length is a decimal count no greater than the address family's width — 32 bits
//!   for IPv4 and 128 for IPv6 — so a longer one covers bits the address does not have;
//! * every bit BELOW the mask is zero, so the entry names the block itself rather than one
//!   host inside it.
//!
//! The rule is a property of the entry, so it is stated once here and asked of every entry a
//! change carries, whichever `Action` carries it: a block a `PUT` could not store is not one
//! a `DELETE_IF_EXISTS` could have stored either.

use crate::ops::types::shared_types::InvalidInput;

/// The FIXED text an entry that does not spell a CIDR block is refused with, before the
/// entry itself.
///
/// The one variable part is the entry the request sent, appended verbatim: the sentence
/// names what was expected of the value and the value that was not it, and claims nothing
/// about what the collection holds.
const INVALID_CIDR_PREFIX_FIXED_TEXT: &str = "Invalid CIDR Prefix: ";

/// Whether `block` spells a CIDR block: an IPv4 or IPv6 network address, a `/`, and a mask
/// length within that family's width, with every bit below the mask zero.
///
/// The notation is read by the maintained reader (`ipnet::IpNet`), which parses the address
/// and holds the mask to its own family's width; what is asked here beside it is that the
/// entry names the BLOCK rather than a host inside it, which is the parsed network answering
/// whether the address it carries is the network address.
pub fn is_cidr_prefix(block: &str) -> bool {
    let Some((_, length)) = block.split_once('/') else {
        // A bare address covers no block: the mask is what says how much of the space the
        // entry names. The reader refuses one too; splitting here is what the digit check
        // below needs.
        return false;
    };
    // A mask length is written as decimal digits and nothing else, so a sign or an empty
    // field is not one — the reader's own integer parse would accept a leading `+`.
    if length.is_empty() || !length.bytes().all(|digit| digit.is_ascii_digit()) {
        return false;
    }
    let Ok(network) = block.parse::<::ipnet::IpNet>() else {
        return false;
    };
    network.addr() == network.network()
}

/// The modelled `InvalidInput` (HTTP 400) for an entry of a `CidrList` that does not spell a
/// CIDR block.
///
/// The ONE place this service words that refusal, so every operation handed a block states
/// the same thing about one it cannot read. The message is REQUEST-DERIVED: it carries the
/// entry exactly as the request wrote it, which is what tells a caller WHICH entry of a
/// change carrying up to a thousand of them was the faulty one.
pub fn invalid_cidr_prefix(block: &str) -> InvalidInput {
    InvalidInput {
        message: Some(format!("{INVALID_CIDR_PREFIX_FIXED_TEXT}{block}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_is_read_by_its_address_its_mask_and_its_host_bits() {
        // The rows span each way an entry can fail to name a block and each way it can name
        // one: both address families, the published mask bounds (/0 and the family width)
        // and one past the width, an octet and a group past their field, a mask that is not
        // a count, a missing mask, and host bits set below masks that end on and inside an
        // octet boundary.
        let rows: &[(&str, bool)] = &[
            ("10.0.0.0/24", true),
            ("0.0.0.0/0", true),
            ("203.0.113.7/32", true),
            ("198.51.100.128/25", true),
            ("2001:db8::/32", true),
            ("::/0", true),
            ("2001:db8::1/128", true),
            ("::ffff:10.0.0.0/120", true),
            // Past the family's width.
            ("198.51.100.0/33", false),
            ("2001:db8::/129", false),
            // An octet and a group that name no address.
            ("198.51.100.300/24", false),
            ("10.0.0/24", false),
            ("10.0.0.0.0/24", false),
            ("2001:db8:::/32", false),
            ("2001:db8::zz/32", false),
            // Host bits below the mask.
            ("198.51.100.17/24", false),
            ("10.0.0.1/8", false),
            ("198.51.100.129/25", false),
            ("2001:db8::1/32", false),
            ("10.0.0.1/0", false),
            // A mask that is not a decimal count, or none at all.
            ("10.0.0.0/", false),
            ("10.0.0.0/+24", false),
            ("10.0.0.0/24 ", false),
            ("10.0.0.0/x", false),
            ("10.0.0.0/99999999999999999999", false),
            ("10.0.0.0", false),
            ("", false),
            ("/24", false),
        ];
        for (block, expected) in rows {
            assert_eq!(
                is_cidr_prefix(block),
                *expected,
                "case {block:?}: expected is_cidr_prefix {expected}, got {}",
                is_cidr_prefix(block)
            );
        }
    }

    #[test]
    fn the_refusal_names_the_entry_the_request_sent() {
        for block in ["198.51.100.0/33", "198.51.100.300/24", "not-a-block"] {
            let refusal = invalid_cidr_prefix(block);
            assert_eq!(
                refusal.message.as_deref(),
                Some(format!("Invalid CIDR Prefix: {block}").as_str()),
                "case {block:?}: got {:?}",
                refusal.message
            );
        }
    }
}
