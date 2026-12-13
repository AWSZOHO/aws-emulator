// SPDX-License-Identifier: CC0-1.0

//! The ATTRIBUTE VALUES of a domain's customer profiles: the values the profiles one domain
//! holds carry for one attribute of the standard profile.
//!
//! A profile attribute is a member of the standard profile — "the standard profile of a
//! customer" ([`Profile`]) — or an entry of that profile's own `Attributes` map ("a key value
//! pair of attributes of a customer profile"), named exactly as the rest of this API names
//! one: the member's own name, a nested member of one of the four addresses (`Address.City`),
//! or an entry of the attributes map, by its key alone or under the container the handlebar
//! notation and an object type field's `Target` spell it with (`Attributes.loyaltyTier`).
//! Resolving one name is [`super::profile_member_value`], the same walk a segment dimension
//! and a profile-object mapping read a profile member by, so a value is read here exactly
//! where it is written there.
//!
//! Nothing is stored a second time: an attribute's values are derived, on every read, from
//! the profiles the domain already holds, so a value exists for exactly as long as a profile
//! carrying it does — and only within the domain holding that profile, because a domain is
//! "a container for all customer data" and the profiles of another domain are another
//! container's data.

use std::collections::BTreeSet;

use crate::ops::types::Profile;

use super::{profile_member_value, Domain};

/// Every DISTINCT value the profiles of `domain` carry for the attribute `attribute_name`,
/// in ascending order.
///
/// One value is reported once however many profiles carry it: the answer is the set of
/// values the attribute takes across the domain, not one row per profile. The order is the
/// values' own, so two calls over unchanged state report one order, and an attribute no
/// profile of the domain carries a value for reports none — which is also what a domain
/// holding no profiles reports, because a profile carries whichever attributes it was
/// written with and no schema declares the set in advance.
///
/// The response this feeds is unpaginated, as the model leaves it: what bounds its size is
/// the state it is read from, since one profile contributes at most one value and a domain
/// holds at most [`super::MAX_PROFILES_PER_DOMAIN`] profiles.
pub fn profile_attribute_values(domain: &Domain, attribute_name: &str) -> Vec<String> {
    let values: BTreeSet<String> = domain
        .profiles
        .values()
        .filter_map(|stored| profile_attribute_value(&stored.profile, attribute_name))
        .collect();
    values.into_iter().collect()
}

/// What `profile` carries for the attribute `attribute_name`, or `None` when it carries no
/// value for it.
///
/// A name the standard profile declares a member for ([`super::profile_member_value`])
/// resolves to that member; any other name is looked for among the entries of the profile's
/// own `Attributes` map, which is where a custom attribute of a profile lives and the one
/// part of a profile whose names the service does not declare.
pub fn profile_attribute_value(profile: &Profile, attribute_name: &str) -> Option<String> {
    profile_member_value(profile, attribute_name).or_else(|| {
        profile
            .attributes
            .as_ref()
            .and_then(|attributes| attributes.get(attribute_name))
            .cloned()
    })
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::*;
    use crate::ops::types::Address;
    use crate::state::StoredProfile;

    /// Store `profile` in `domain` under a profile id of its own.
    fn store(domain: &mut Domain, id: &str, profile: Profile) {
        let now = SystemTime::now();
        domain.profiles.insert(
            id.to_string(),
            StoredProfile {
                profile,
                created_at: now,
                last_updated_at: now,
            },
        );
    }

    /// Two profiles sharing one city and carrying their own names, one of them with a custom
    /// attribute the other does not carry.
    fn domain_with_profiles() -> Domain {
        let mut domain = Domain::new("valuedom".to_string(), 90, SystemTime::now());
        store(
            &mut domain,
            "a".repeat(32).as_str(),
            Profile {
                first_name: Some("Ada".to_string()),
                last_name: Some("Lovelace".to_string()),
                address: Some(Address {
                    city: Some("Seattle".to_string()),
                    ..Address::default()
                }),
                attributes: Some(
                    [("loyaltyTier".to_string(), "gold".to_string())]
                        .into_iter()
                        .collect(),
                ),
                ..Profile::default()
            },
        );
        store(
            &mut domain,
            "b".repeat(32).as_str(),
            Profile {
                first_name: Some("Grace".to_string()),
                address: Some(Address {
                    city: Some("Seattle".to_string()),
                    ..Address::default()
                }),
                attributes: Some(
                    [("loyaltyTier".to_string(), "silver".to_string())]
                        .into_iter()
                        .collect(),
                ),
                ..Profile::default()
            },
        );
        domain
    }

    /// An attribute's values are the DISTINCT values the domain's profiles carry for it,
    /// whichever part of a profile the attribute names — over a table spanning a top-level
    /// member, a member only one profile carries, a nested address member two profiles share,
    /// a custom attribute named by its key and under its container, and a name no profile
    /// carries a value for.
    #[test]
    fn an_attribute_reports_each_value_its_profiles_carry_once() {
        let domain = domain_with_profiles();
        let rows: Vec<(&str, &str, Vec<&str>)> = vec![
            ("a member every profile carries", "FirstName", vec!["Ada", "Grace"]),
            ("a member one profile carries", "LastName", vec!["Lovelace"]),
            ("a nested address member two profiles share", "Address.City", vec!["Seattle"]),
            (
                "a custom attribute named by its key",
                "loyaltyTier",
                vec!["gold", "silver"],
            ),
            (
                "the same custom attribute under its container",
                "Attributes.loyaltyTier",
                vec!["gold", "silver"],
            ),
            ("a member no profile carries", "BusinessName", vec![]),
            ("a name that is no attribute at all", "NotAnAttribute", vec![]),
        ];
        for (case, attribute, expected) in rows {
            let reported = profile_attribute_values(&domain, attribute);
            let wanted: Vec<String> = expected.iter().map(|value| (*value).to_string()).collect();
            assert_eq!(
                reported, wanted,
                "case {case:?}: expected the values {wanted:?} for {attribute}, got {reported:?}"
            );
        }
    }

    /// The values of one domain's profiles are that domain's: a second domain holding its own
    /// profiles reports its own values, and a domain holding none reports none.
    #[test]
    fn one_domain_reports_only_the_values_its_own_profiles_carry() {
        let first = domain_with_profiles();
        let mut second = Domain::new("otherdom".to_string(), 90, SystemTime::now());
        store(
            &mut second,
            "c".repeat(32).as_str(),
            Profile {
                first_name: Some("Katherine".to_string()),
                ..Profile::default()
            },
        );
        let empty = Domain::new("emptydom".to_string(), 90, SystemTime::now());

        let rows: Vec<(&str, &Domain, Vec<&str>)> = vec![
            ("the domain the profiles were stored in", &first, vec!["Ada", "Grace"]),
            ("another domain with its own profile", &second, vec!["Katherine"]),
            ("a domain holding no profiles", &empty, vec![]),
        ];
        for (case, domain, expected) in rows {
            let reported = profile_attribute_values(domain, "FirstName");
            let wanted: Vec<String> = expected.iter().map(|value| (*value).to_string()).collect();
            assert_eq!(
                reported, wanted,
                "case {case:?}: expected {wanted:?}, got {reported:?}"
            );
        }
    }
}
