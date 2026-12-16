// SPDX-License-Identifier: CC0-1.0

//! The page boundary of ONE third-party firewall vendor's firewall policies: the
//! shape a `NextToken` of that page class has to decode to.
//!
//! A page boundary of this listing is a store key
//! ([`super::third_party_firewall_policy_key`]) — the vendor whose tenant holds
//! the policies, then the vendor's own `FirewallPolicyId` — so the vendor's
//! prefix alone does not make a value one: a key of this range also carries a
//! tail the model's `FirewallPolicyId` can hold, and nothing else is a key this
//! service minted a token for. The bare prefix is no boundary at all (it is
//! where the first page already starts), and a tail outside that member's shape
//! names a position between keys, which would silently drop every policy sorting
//! below it and report the remainder as a complete page.
//!
//! The check belongs here rather than in the handler because the key's WRITER
//! lives beside it: the decoded value is taken apart into the vendor and the
//! policy id it names and written back through that same writer, so the check
//! cannot drift from what a minted boundary looks like — the stance
//! [`super::decode_shield_attack_page_token`] takes for the other composite store
//! key this service pages.

use super::{
    decode_key_token, is_pattern_text, third_party_firewall_policy_key,
    third_party_firewall_policy_key_prefix,
};

/// The longest value the model's `com.amazonaws.fms#FirewallPolicyId` can carry
/// (length 1..1024), which is therefore the longest tail a key of one vendor's
/// firewall policies has.
const FIREWALL_POLICY_ID_MAX_LENGTH: usize = 1024;

/// Whether `value` can be carried by the model's `FirewallPolicyId`
/// (`com.amazonaws.fms#FirewallPolicyId`: length 1..1024, pattern
/// `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`) — the vendor's own id for a firewall
/// policy, which is the second segment of every key of that vendor's range.
///
/// The character classes are [`is_pattern_text`]'s, the one reading of that
/// pattern this crate makes.
pub fn is_firewall_policy_id(value: &str) -> bool {
    is_pattern_text(value, FIREWALL_POLICY_ID_MAX_LENGTH)
}

/// Whether `key` is a key [`super::third_party_firewall_policy_key`] writes for a
/// firewall policy held in `third_party_firewall`'s tenant.
///
/// The key's own FORM is what decides: the value is taken apart into the vendor
/// prefix and the `FirewallPolicyId` it names, that id is weighed against the
/// shape the model gives it ([`is_firewall_policy_id`] — which admits neither the
/// separator the writer joins with nor an empty id), and the pair is written back
/// through that same writer. Nothing else is a key of this vendor's range, and
/// the check cannot drift from the writer.
fn is_third_party_firewall_policy_key(third_party_firewall: &str, key: &str) -> bool {
    let Some(policy_id) =
        key.strip_prefix(&third_party_firewall_policy_key_prefix(third_party_firewall))
    else {
        return false;
    };
    is_firewall_policy_id(policy_id)
        && third_party_firewall_policy_key(third_party_firewall, policy_id) == key
}

/// Decode a `PaginationToken` produced by [`super::encode_key_token`] for a page
/// of `third_party_firewall`'s firewall policies, yielding the store key the next
/// page of that vendor's tenant resumes at.
///
/// `None` when the token was not produced by this service, or was produced for
/// ANOTHER vendor's page, or decodes to a value of no key's shape: the
/// token-to-key step is [`decode_key_token`]'s, like every other specialised
/// decoder of this store, and this adds the shape check the page class owes on
/// the decoded key ([`is_third_party_firewall_policy_key`]) — the key already
/// carries the collection it belongs to, so the vendor needs no separate stamp.
///
/// A value that is not a key of this vendor's range names no boundary in it: the
/// bare vendor prefix is where the first page starts rather than a boundary, and
/// a tail the vendor's id member cannot carry sorts somewhere between the keys,
/// so resuming from either would report a page the caller never asked to resume —
/// page one again, or the remainder above that position with the policies below
/// it silently dropped.
pub fn decode_third_party_firewall_policy_page_token(
    third_party_firewall: &str,
    token: &str,
) -> Option<String> {
    let decoded = decode_key_token(token)?;
    is_third_party_firewall_policy_key(third_party_firewall, &decoded).then_some(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::encode_key_token;

    /// The vendors the model's `ThirdPartyFirewall` enum declares, read from the
    /// generated catalog so the table covers every vendor rather than one.
    fn vendors() -> &'static [&'static str] {
        crate::ops::types::THIRD_PARTY_FIREWALL_VALUES
    }

    /// A key of one vendor's range round-trips through its own token, for every
    /// vendor and for ids spanning what `FirewallPolicyId` admits — both
    /// published length bounds and every character class of its pattern.
    #[test]
    fn a_key_of_a_vendors_range_round_trips_through_its_token() {
        let ids: Vec<String> = vec![
            "m".to_string(),
            "global-1".to_string(),
            "a_b.c:d/e=f+g-h@i".to_string(),
            "00000042".to_string(),
            "Zürich Außenstelle".to_string(),
            "x".repeat(FIREWALL_POLICY_ID_MAX_LENGTH),
        ];
        for vendor in vendors() {
            for id in &ids {
                let key = third_party_firewall_policy_key(vendor, id);
                let token = encode_key_token(&key);
                let decoded = decode_third_party_firewall_policy_page_token(vendor, &token);
                assert_eq!(
                    decoded.as_deref(),
                    Some(key.as_str()),
                    "case vendor={vendor:?} id={id:?}: a boundary of this vendor's own range \
                     must decode to its key, got {decoded:?}"
                );
            }
        }
    }

    /// A value of no key's shape names no boundary, however well its prefix
    /// fits: the rows differ in what makes them unshaped — nothing after the
    /// prefix, a separator the id cannot carry, a character the pattern excludes,
    /// a tail one past the published maximum length, and another vendor's range.
    #[test]
    fn a_value_of_no_keys_shape_names_no_boundary() {
        for vendor in vendors() {
            let other = vendors()
                .iter()
                .find(|candidate| *candidate != vendor)
                .expect("the model declares more than one ThirdPartyFirewall vendor");
            let prefix = third_party_firewall_policy_key_prefix(vendor);
            let cases: Vec<(&str, String)> = vec![
                ("the bare vendor prefix", prefix.clone()),
                ("the vendor without its separator", vendor.to_string()),
                (
                    "a tail carrying the key separator",
                    format!("{prefix}a#b"),
                ),
                (
                    "a tail outside the id's pattern",
                    format!("{prefix}%%%"),
                ),
                (
                    "a tail one past the id's maximum length",
                    format!("{prefix}{}", "x".repeat(FIREWALL_POLICY_ID_MAX_LENGTH + 1)),
                ),
                (
                    "a key of another vendor's range",
                    third_party_firewall_policy_key(other, "global-1"),
                ),
                ("a bare policy id", "global-1".to_string()),
            ];
            for (case, key) in cases {
                let token = encode_key_token(&key);
                let decoded = decode_third_party_firewall_policy_page_token(vendor, &token);
                assert_eq!(
                    decoded, None,
                    "case vendor={vendor:?} {case:?}: {key:?} is no key of this vendor's range \
                     and must name no boundary, got {decoded:?}"
                );
            }
        }
    }
}
