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
//!
//! WHICH attributes may be read is the declared set ([`profile_attribute_allowed`]): a
//! scalar attribute the standard profile declares, or a custom attribute the addressed
//! domain declares — one an object type of that domain maps a field onto, or one a profile of
//! the domain carries. A name outside it is an attribute of no profile of that domain, and is
//! refused ([`profile_attribute_not_allowed`]) rather than reported as carrying no values.

use std::collections::BTreeSet;

use crate::ops::types::Profile;

use super::{profile_member_value, Domain};

/// The names the standard profile of a customer declares a SCALAR attribute under, as the
/// model spells them: every member of `Profile` carrying one value, together with the
/// members the segmentation shape declares a profile has (`smithy_query(query="shape",
/// shape="Profile,ProfileAttributes")`). `ProfileId` is not one of them — it identifies a
/// profile rather than describing it — and neither is a member carrying a structure
/// ([`PROFILE_ADDRESS_CONTAINERS`]) or a map ([`super::ATTRIBUTES_CONTAINER`]), whose own
/// members are what carries a value.
pub const STANDARD_PROFILE_ATTRIBUTES: [&str; 19] = [
    "AccountNumber",
    "AdditionalInformation",
    "BirthDate",
    "BusinessEmailAddress",
    "BusinessName",
    "BusinessPhoneNumber",
    "EmailAddress",
    "FirstName",
    "Gender",
    "GenderString",
    "HomePhoneNumber",
    "LastName",
    "MiddleName",
    "MobilePhoneNumber",
    "PartyType",
    "PartyTypeString",
    "PersonalEmailAddress",
    "PhoneNumber",
    "ProfileType",
];

/// The members of `Profile` carrying one of its four addresses, each an `Address`
/// (`smithy_query(query="shape",shape="Profile")`). An address attribute is named by its
/// container and the address member it reads, as [`super::profile_member_value`] resolves
/// one and an object type field's `Target` writes one (`Address.City`).
pub const PROFILE_ADDRESS_CONTAINERS: [&str; 4] = [
    "Address",
    "ShippingAddress",
    "MailingAddress",
    "BillingAddress",
];

/// The members one of a profile's addresses carries a value under
/// (`smithy_query(query="shape",shape="Address")`).
pub const ADDRESS_ATTRIBUTES: [&str; 10] = [
    "Address1",
    "Address2",
    "Address3",
    "Address4",
    "City",
    "County",
    "State",
    "Province",
    "Country",
    "PostalCode",
];

/// Whether `attribute_name` names an attribute the profiles of `domain` can be aggregated
/// by: a scalar attribute the standard profile DECLARES, or a custom attribute that domain
/// declares.
///
/// A standard attribute is declared by the API itself ([`STANDARD_PROFILE_ATTRIBUTES`], and
/// a member of one of the four addresses under its container), so it is an attribute of
/// every domain's profiles whether or not a profile carries a value for it. A CUSTOM
/// attribute is declared by the DOMAIN: by an object type of that domain mapping a field
/// onto it (`Target` "_profile.Attributes.<key>"), or by a profile of the domain carrying it
/// in its own `Attributes` map — the two places this service learns such a name from. Any
/// other name is an attribute of no profile of that domain, which is what
/// [`profile_attribute_not_allowed`] refuses.
pub fn profile_attribute_allowed(domain: &Domain, attribute_name: &str) -> bool {
    if let Some((container, member)) = attribute_name.split_once('.') {
        // "A key value pair of attributes of a customer profile" sits under one container,
        // which is the name an object type field's `Target` and the handlebar notation spell
        // a custom attribute with ([`super::ATTRIBUTES_CONTAINER`]).
        if container == super::ATTRIBUTES_CONTAINER {
            return domain_declares_custom_attribute(domain, member);
        }
        return PROFILE_ADDRESS_CONTAINERS.contains(&container)
            && ADDRESS_ATTRIBUTES.contains(&member);
    }
    STANDARD_PROFILE_ATTRIBUTES.contains(&attribute_name)
        || domain_declares_custom_attribute(domain, attribute_name)
}

/// Whether `domain` declares the custom attribute `key`: an object type maps a field onto it,
/// or a profile carries it in its own `Attributes` map.
fn domain_declares_custom_attribute(domain: &Domain, key: &str) -> bool {
    let mapped = format!(
        "{}{}.{key}",
        super::PROFILE_TARGET_PREFIX,
        super::ATTRIBUTES_CONTAINER
    );
    let declared_by_a_mapping = domain.object_types.values().any(|object_type| {
        object_type
            .fields
            .iter()
            .flatten()
            .any(|(_, field)| field.target.as_deref() == Some(mapped.as_str()))
    });
    declared_by_a_mapping
        || domain.profiles.values().any(|stored| {
            stored
                .profile
                .attributes
                .as_ref()
                .is_some_and(|attributes| attributes.contains_key(key))
        })
}

/// The `BadRequestException` message for a request naming an attribute the values of a
/// domain's profiles cannot be read for, as the service words that refusal: one fixed
/// sentence whose ONLY variable part is the `AttributeName` the request's URI label
/// carried, reported back verbatim.
pub fn profile_attribute_not_allowed(attribute_name: &str) -> String {
    format!("{attribute_name} is not an allowed attribute.")
}

/// The `ResourceNotFoundException` message this surface words an absent domain with: the
/// stop-ended "with name … could not be found." sentence
/// ([`super::domain_with_name_could_not_be_found_stopped`]), closed with the full stop this
/// surface ends its refusals with ([`profile_attribute_not_allowed`]) — the one difference
/// from the sentence the upload-job and segment-stream surfaces report that absence in
/// ([`super::domain_with_name_could_not_be_found`]), which carries no stop. Its ONLY variable
/// part is the `DomainName` the request's URI label carried.
pub fn profile_attribute_domain_not_found(domain_name: &str) -> String {
    super::domain_with_name_could_not_be_found_stopped(domain_name)
}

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

    /// Every name the catalogs declare is a name a profile really carries a value under: the
    /// declared attributes and the declared member paths of the four addresses all resolve
    /// against a profile carrying every one of them ([`super::super::profile_member_value`],
    /// the walk the values are read by), so the allowed set and the walk cannot drift apart.
    #[test]
    fn every_declared_attribute_names_a_member_a_profile_carries() {
        let address = Address {
            address1: Some("1 First".to_string()),
            address2: Some("2 Second".to_string()),
            address3: Some("3 Third".to_string()),
            address4: Some("4 Fourth".to_string()),
            city: Some("Seattle".to_string()),
            county: Some("King".to_string()),
            state: Some("WA".to_string()),
            province: Some("BC".to_string()),
            country: Some("US".to_string()),
            postal_code: Some("98101".to_string()),
        };
        let carrying_everything = Profile {
            profile_id: Some("f".repeat(32)),
            account_number: Some("acct-1".to_string()),
            additional_information: Some("more".to_string()),
            party_type: Some("INDIVIDUAL".to_string()),
            business_name: Some("Analysis Co".to_string()),
            first_name: Some("Ada".to_string()),
            middle_name: Some("Augusta".to_string()),
            last_name: Some("Lovelace".to_string()),
            birth_date: Some("1815-12-10".to_string()),
            gender: Some("FEMALE".to_string()),
            phone_number: Some("+15550100".to_string()),
            mobile_phone_number: Some("+15550101".to_string()),
            home_phone_number: Some("+15550102".to_string()),
            business_phone_number: Some("+15550103".to_string()),
            email_address: Some("ada@example.com".to_string()),
            personal_email_address: Some("ada@personal.example.com".to_string()),
            business_email_address: Some("ada@business.example.com".to_string()),
            address: Some(address.clone()),
            shipping_address: Some(address.clone()),
            mailing_address: Some(address.clone()),
            billing_address: Some(address),
            attributes: Some(
                [("loyaltyTier".to_string(), "gold".to_string())]
                    .into_iter()
                    .collect(),
            ),
            found_by_items: None,
            party_type_string: Some("INDIVIDUAL".to_string()),
            gender_string: Some("FEMALE".to_string()),
            profile_type: Some("ACCOUNT_PROFILE".to_string()),
            engagement_preferences: None,
        };

        let mut declared: Vec<String> = STANDARD_PROFILE_ATTRIBUTES
            .iter()
            .map(|name| (*name).to_string())
            .collect();
        for container in PROFILE_ADDRESS_CONTAINERS {
            for member in ADDRESS_ATTRIBUTES {
                declared.push(format!("{container}.{member}"));
            }
        }
        declared.push(format!(
            "{}.loyaltyTier",
            crate::state::ATTRIBUTES_CONTAINER
        ));

        for name in declared {
            let resolved = profile_attribute_value(&carrying_everything, &name);
            assert!(
                resolved.is_some(),
                "case {name:?}: a declared attribute resolves against a profile carrying \
                 every member, got {resolved:?}"
            );
        }
    }

    /// Which attributes a domain's profiles may be aggregated by: the names the standard
    /// profile declares, whether or not a profile carries a value for them, and the custom
    /// attributes that domain's own profiles carry — over a table spanning a declared member,
    /// a declared member nothing carries, a declared address member, a custom attribute by
    /// its key and under its container, a nested member named without its container, a
    /// container named on its own, the profile identifier, a mis-cased declaration and a name
    /// nothing carries.
    #[test]
    fn the_allowed_attributes_are_the_declared_ones_and_the_domains_own_custom_keys() {
        let domain = domain_with_profiles();
        let empty = Domain::new("emptydom".to_string(), 90, SystemTime::now());

        let rows: Vec<(&str, &Domain, &str, bool)> = vec![
            ("a declared member the profiles carry", &domain, "FirstName", true),
            ("a declared member nothing carries", &domain, "MiddleName", true),
            ("a declared member of a domain with no profiles", &empty, "FirstName", true),
            ("a declared address member", &domain, "BillingAddress.PostalCode", true),
            ("a custom attribute the profiles carry", &domain, "loyaltyTier", true),
            (
                "that custom attribute under its container",
                &domain,
                "Attributes.loyaltyTier",
                true,
            ),
            ("an address member without its container", &domain, "City", false),
            ("an address container on its own", &domain, "Address", false),
            ("the custom attribute container on its own", &domain, "Attributes", false),
            ("the identifier of a profile", &domain, "ProfileId", false),
            ("a declared member whose case differs", &domain, "firstname", false),
            ("a name no profile carries", &domain, "neverWritten", false),
            (
                "a custom attribute of a domain holding no profiles",
                &empty,
                "loyaltyTier",
                false,
            ),
        ];

        for (case, domain, attribute, expected) in rows {
            let allowed = profile_attribute_allowed(domain, attribute);
            assert_eq!(
                allowed, expected,
                "case {case:?}: expected {attribute} to be allowed={expected}, got {allowed}"
            );
        }
    }
}
