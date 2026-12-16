// SPDX-License-Identifier: CC0-1.0

//! The MATCH GROUPS of a domain: the sets of its profiles the domain's configured matching
//! holds to be the same customer.
//!
//! A group is DERIVED, on every read, from the profiles the domain already holds and the
//! matching the domain is configured with — nothing is stored a second time, so a group
//! exists for exactly as long as the profiles that form it do, and reading one changes
//! nothing a later caller sees.
//!
//! Rule-based matching compares profiles by the domain's own `MatchingRules`: "Configures
//! how the rule-based matching process should match profiles", one `MatchingRule` per RULE
//! LEVEL, each a list of the profile attributes that must agree
//! (`smithy_query(query="shape", shape="MatchingRule")`). Two profiles that agree on every
//! attribute of a rule belong to one group, and a group's `RuleLevel` is the lowest level
//! that put any of its profiles together. A rule is only compared once the domain reports it
//! built, because "under this status, the system is evaluating the existing data"
//! ([`super::RULE_BASED_MATCHING_IN_PROGRESS`]) — until then the domain has no rule to match
//! by, and a caller polling for its group sees none.
//!
//! ML-based matching has no rule of its own on the wire; what a domain configures for it is
//! the consolidation of its auto-merging — "a list of matching criteria"
//! (`Consolidation$MatchingAttributesList`) — so that is what groups its profiles here, each
//! criterion read exactly as a matching rule's attribute list is. A domain whose `Matching`
//! is not enabled, or which configures no criteria, has nothing that says which of its
//! profiles are one customer, and reports no ML-based group rather than a guessed one.

use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

use crate::ops::types::{AttributeTypesSelector, Profile, RuleBasedMatchingRequest};

use super::{indexed_key_value, profile_attribute_value, Domain, KEY_PHONE};

/// `MatchType$RULE_BASED_MATCHING`: the matching a domain's own `MatchingRules` describe.
pub const MATCH_TYPE_RULE_BASED: &str = "RULE_BASED_MATCHING";

/// `MatchType$ML_BASED_MATCHING`: the matching a domain's `Matching` configuration
/// describes.
pub const MATCH_TYPE_ML_BASED: &str = "ML_BASED_MATCHING";

/// `AttributeTypesSelector$AttributeMatchingModel` value that compares an attribute type's
/// values ACROSS its sub-types: "the system can match attribute across the sub-types of an
/// attribute type. For example, if the value of the Email field of Profile A and the value
/// of BusinessEmail field of Profile B matches, the two profiles are matched on the Email
/// type" (`smithy_query(query="doc", shape="AttributeTypesSelector")`).
pub const ATTRIBUTE_MATCHING_MANY_TO_MANY: &str = "MANY_TO_MANY";

/// The most keys one profile is compared under for ONE rule.
///
/// A rule attribute that names an attribute TYPE is compared over every sub-type the
/// domain's `AttributeTypesSelector` selects (at most four), so a rule naming several such
/// attributes describes the product of their values. The model bounds neither that product
/// nor the rule's length beyond 15 attributes, so this is a CHOSEN protective cap on the
/// work one comparison costs; it is far above any real rule, which names a handful of
/// attributes carrying one value each. A rule whose product would pass it is compared on the
/// FIRST values of each attribute in their own ascending order, so which combinations survive
/// is a property of the values rather than of the order a set was built in.
const MAX_MATCH_KEYS_PER_RULE: usize = 64;

/// One match group: the profiles that belong to it, the id that names it, and what the
/// matching that formed it reports beside them.
#[derive(Debug, Clone)]
pub struct MatchGroup {
    /// `MatchId` — "the string matchId that the similar profiles belong to", derived from
    /// the group's own membership (see [`match_id`]).
    pub match_id: String,
    /// `ProfileIds` — "set of profileIds that belong to the same matching group", ascending
    /// by id, which is the order the domain holds its profiles in.
    pub profile_ids: Vec<String>,
    /// `RuleLevel` — "the integer rule level that the profiles matched on". Rule-based
    /// matching only: ML-based matching has no rule levels.
    pub rule_level: Option<i32>,
    /// `ConfidenceScore` — "a number between 0 and 1, where a higher score means higher
    /// similarity". ML-based matching only, as the member documents ("It only has value
    /// when the MatchType is ML_BASED_MATCHING"); see [`confidence_score`].
    pub confidence_score: Option<f64>,
}

/// Every match group `match_type`'s matching forms over the profiles of `domain` as of
/// `now`, ordered by the first profile id each group holds.
///
/// A group is a set of at least TWO profiles: one profile nothing else matches is not a
/// group of similar profiles, so it appears in none.
pub fn match_groups(domain: &Domain, match_type: &str, now: SystemTime) -> Vec<MatchGroup> {
    match match_type {
        MATCH_TYPE_RULE_BASED => rule_based_groups(domain, now),
        MATCH_TYPE_ML_BASED => ml_based_groups(domain),
        _ => Vec::new(),
    }
}

/// The groups the domain's rule-based matching forms: one comparison per rule level, in
/// level order, over the rules the configuration admits for MATCHING.
///
/// A configuration that is not enabled, or whose rule the domain has still to build, matches
/// nothing. `MaxAllowedRuleLevelForMatching` — "indicates the maximum allowed rule level" —
/// stops the comparison at that level, so a rule beyond it groups nobody.
fn rule_based_groups(domain: &Domain, now: SystemTime) -> Vec<MatchGroup> {
    let Some(config) = domain.rule_based_matching.as_ref() else {
        return Vec::new();
    };
    if config.enabled != Some(true) || !domain.rule_based_matching_work.is_due(now) {
        return Vec::new();
    }
    let rules = config.matching_rules.as_deref().unwrap_or_default();
    let highest = config
        .max_allowed_rule_level_for_matching
        .map_or(rules.len(), |max| {
            usize::try_from(max).unwrap_or_default().min(rules.len())
        });
    let selector = config.attribute_types_selector.as_ref();
    let mut grouping = Grouping::new(domain);
    for (position, rule) in rules.iter().take(highest).enumerate() {
        let level = i32::try_from(position + 1).unwrap_or(i32::MAX);
        grouping.compare(domain, &rule.rule, selector, Some(level));
    }
    grouping
        .finish()
        .into_iter()
        .map(|(profile_ids, rule_level)| MatchGroup {
            match_id: match_id(&profile_ids),
            rule_level,
            confidence_score: None,
            profile_ids,
        })
        .collect()
}

/// The groups the domain's ML-based matching forms: one comparison per consolidation
/// criterion, over the profiles of a domain whose `Matching` is enabled.
fn ml_based_groups(domain: &Domain) -> Vec<MatchGroup> {
    let Some(matching) = domain.matching.as_ref() else {
        return Vec::new();
    };
    if matching.enabled != Some(true) {
        return Vec::new();
    }
    let criteria = matching
        .auto_merging
        .as_ref()
        .and_then(|auto_merging| auto_merging.consolidation.as_ref())
        .map(|consolidation| consolidation.matching_attributes_list.as_slice())
        .unwrap_or_default();
    let mut grouping = Grouping::new(domain);
    for criterion in criteria {
        grouping.compare(domain, criterion, None, None);
    }
    grouping
        .finish()
        .into_iter()
        .map(|(profile_ids, _)| MatchGroup {
            match_id: match_id(&profile_ids),
            rule_level: None,
            confidence_score: Some(confidence_score(domain, &profile_ids)),
            profile_ids,
        })
        .collect()
}

/// The `MatchId` of the group holding exactly these profiles: a digest over the group's own
/// membership, rendered as the 32 hexadecimal characters this service's ids are written
/// with.
///
/// Derived from the membership rather than minted, so two reads of unchanged state report
/// one id for one group and no two groups of a domain share an id, and so no read has to
/// write anything to name a group it just computed.
fn match_id(profile_ids: &[String]) -> String {
    use ::sha2::Digest as _;
    let mut digest = ::sha2::Sha256::new();
    for profile_id in profile_ids {
        digest.update(profile_id.as_bytes());
        digest.update([0u8]);
    }
    ::hex::encode(&digest.finalize()[..MATCH_ID_BYTES])
}

/// How many bytes of the digest a `MatchId` is rendered from: sixteen, so the id reads as the
/// 32 hexadecimal characters this service's own ids are written with and stays well within
/// the member's modelled 1..255 characters.
const MATCH_ID_BYTES: usize = 16;

/// The `ConfidenceScore` of one ML-based group: the share of the identity attributes the
/// group's profiles carry that ALL of them agree on, "a number between 0 and 1, where a
/// higher score means higher similarity".
///
/// The attributes weighed are the ones the matching process compares
/// ([`MATCHING_ATTRIBUTES`]), each read and folded exactly as a matching rule reads and folds
/// it ([`attribute_values`]): an attribute no member of the group carries says nothing about
/// their similarity and is left out, one every member carries the same value for counts for
/// the group, and one they carry differing values for counts against it. A group whose
/// members carry none of them at all scores 0.
fn confidence_score(domain: &Domain, profile_ids: &[String]) -> f64 {
    let profiles: Vec<&Profile> = profile_ids
        .iter()
        .filter_map(|profile_id| domain.profiles.get(profile_id))
        .map(|stored| &stored.profile)
        .collect();
    let mut carried = 0usize;
    let mut agreed = 0usize;
    for attribute in MATCHING_ATTRIBUTES {
        // One entry per profile: the values that profile carries for the attribute, as the
        // matching compares them. One distinct entry across the group is agreement.
        let per_profile: BTreeSet<BTreeSet<String>> = profiles
            .iter()
            .map(|profile| {
                attribute_values(profile, attribute, None)
                    .into_iter()
                    .map(|(_, value)| value)
                    .collect()
            })
            .collect();
        if per_profile.iter().all(BTreeSet::is_empty) {
            continue;
        }
        carried += 1;
        if per_profile.len() == 1 {
            agreed += 1;
        }
    }
    if carried == 0 {
        return 0.0;
    }
    agreed as f64 / carried as f64
}

/// The profile attributes the matching process compares, as `MatchingRule` lists the
/// attributes a rule may be built from: "You can choose from the following attributes to
/// build the matching Rule" (`smithy_query(query="doc", shape="MatchingRule")`). A
/// profile's own custom attributes are the one part of that list no catalogue can name, so
/// they are not weighed here.
pub const MATCHING_ATTRIBUTES: [&str; 16] = [
    "AccountNumber",
    "Address.Address",
    "Address.City",
    "Address.Country",
    "Address.County",
    "Address.PostalCode",
    "Address.State",
    "Address.Province",
    "BirthDate",
    "BusinessName",
    "EmailAddress",
    "FirstName",
    "Gender",
    "LastName",
    "MiddleName",
    "PhoneNumber",
];

/// How a rule attribute names one of the profile's OWN attributes: the last entry of the
/// catalogue above is "Any customized profile attributes that start with the `Attributes`"
/// (`smithy_query(query="doc", shape="MatchingRule")`), and a custom attribute is addressed
/// as a member of that map everywhere else in this service
/// ([`super::profile_attribute_value`]), so this is the prefix such a name carries.
const CUSTOM_ATTRIBUTE_PREFIX: &str = "Attributes.";

/// Whether a rule-based matching rule may be built from this attribute: one of the
/// attributes the catalogue above names, or one of the profile's own custom attributes.
///
/// The catalogue is what the matching reads a rule by ([`MATCHING_ATTRIBUTES`]), so an
/// attribute outside it names nothing a rule could ever compare.
pub fn is_matching_rule_attribute(attribute: &str) -> bool {
    MATCHING_ATTRIBUTES.contains(&attribute)
        || attribute
            .strip_prefix(CUSTOM_ATTRIBUTE_PREFIX)
            .is_some_and(|name| !name.is_empty())
}

/// The FIRST attribute of a rule-based matching configuration that names nothing the
/// matching can compare, in the order the request states its rules and the attributes
/// within them — or `None` when every attribute of every rule is one a rule may be built
/// from ([`is_matching_rule_attribute`]).
///
/// Shared by the operations that take a `RuleBasedMatchingRequest`, so a configuration is
/// read the same way whichever of them submitted it.
pub fn unsupported_matching_rule_attribute(request: &RuleBasedMatchingRequest) -> Option<&str> {
    request
        .matching_rules
        .as_ref()?
        .iter()
        .flat_map(|rule| rule.rule.iter())
        .map(String::as_str)
        .find(|attribute| !is_matching_rule_attribute(attribute))
}

/// The `BadRequestException` message for a matching rule naming an attribute rule-based
/// matching cannot be built from, as the service words that refusal: the fixed text
/// `Invalid Rule: (` / `) is not a valid rule based matching attribute`, whose one variable
/// part is the offending attribute, taken from the request as it was written there.
pub fn invalid_matching_rule_attribute(attribute: &str) -> String {
    format!("Invalid Rule: ({attribute}) is not a valid rule based matching attribute")
}

/// The profiles of one domain, and which of them one comparison after another has put
/// together: a disjoint-set over the domain's profile ids, so profiles linked by different
/// rules end in ONE group, which is what makes a group the set of profiles the matching
/// holds to be one customer rather than one pair of them.
struct Grouping<'a> {
    /// The domain's profile ids, ascending — the order the domain holds them in.
    ids: Vec<&'a str>,
    /// The representative of each profile's group, by the profile's position in `ids`.
    parent: Vec<usize>,
    /// The lowest rule level that linked each representative's group, by position.
    level: Vec<Option<i32>>,
}

impl<'a> Grouping<'a> {
    /// A grouping in which every profile of `domain` is still on its own.
    fn new(domain: &'a Domain) -> Self {
        let ids: Vec<&str> = domain.profiles.keys().map(String::as_str).collect();
        Self {
            parent: (0..ids.len()).collect(),
            level: vec![None; ids.len()],
            ids,
        }
    }

    /// Put together every profile of `domain` that agrees with another on `rule` — one
    /// attribute list, compared at `level` when the matching that states it has rule levels.
    ///
    /// Profiles are compared by the KEYS the rule selects out of each of them
    /// ([`rule_keys`]), so one pass over the domain's profiles links every profile sharing a
    /// key rather than comparing each pair.
    fn compare(
        &mut self,
        domain: &Domain,
        rule: &[String],
        selector: Option<&AttributeTypesSelector>,
        level: Option<i32>,
    ) {
        let mut seen: BTreeMap<Vec<(String, String)>, usize> = BTreeMap::new();
        for position in 0..self.ids.len() {
            let Some(stored) = domain.profiles.get(self.ids[position]) else {
                continue;
            };
            for key in rule_keys(&stored.profile, rule, selector) {
                match seen.get(&key) {
                    Some(&other) => self.union(position, other, level),
                    None => {
                        seen.insert(key, position);
                    }
                }
            }
        }
    }

    /// The representative of the group `position` belongs to.
    fn root(&mut self, position: usize) -> usize {
        let mut current = position;
        while self.parent[current] != current {
            self.parent[current] = self.parent[self.parent[current]];
            current = self.parent[current];
        }
        current
    }

    /// Put the groups of these two profiles together, keeping the LOWEST rule level any
    /// comparison that formed the result matched on.
    fn union(&mut self, left: usize, right: usize, level: Option<i32>) {
        let left = self.root(left);
        let right = self.root(right);
        let merged = lowest(lowest(self.level[left], self.level[right]), level);
        if left == right {
            self.level[left] = merged;
            return;
        }
        self.parent[right] = left;
        self.level[left] = merged;
    }

    /// The groups this comparison formed: the members of each group ascending by profile
    /// id, beside the lowest rule level that formed it, and only the groups holding more
    /// than one profile.
    fn finish(mut self) -> Vec<(Vec<String>, Option<i32>)> {
        let mut members: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for position in 0..self.ids.len() {
            let root = self.root(position);
            members
                .entry(root)
                .or_default()
                .push(self.ids[position].to_string());
        }
        members
            .into_iter()
            .filter(|(_, profiles)| profiles.len() > 1)
            .map(|(root, profiles)| (profiles, self.level[root]))
            .collect()
    }
}

/// The lower of two rule levels, or whichever of them is stated.
fn lowest(left: Option<i32>, right: Option<i32>) -> Option<i32> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.min(right)),
        (left, right) => left.or(right),
    }
}

/// The keys `rule` selects out of `profile`: one key per combination of the values the
/// profile carries for the rule's attributes, each value tagged with the profile member it
/// came from unless the attribute types are compared across their sub-types.
///
/// Two profiles agree on the rule exactly when they share a key, so a profile carrying NO
/// value for one of the rule's attributes selects no key at all: a rule asks that every one
/// of its attributes agree, and an attribute with no value agrees with nothing.
fn rule_keys(
    profile: &Profile,
    rule: &[String],
    selector: Option<&AttributeTypesSelector>,
) -> BTreeSet<Vec<(String, String)>> {
    let across_sub_types = selector
        .is_some_and(|selector| selector.attribute_matching_model == ATTRIBUTE_MATCHING_MANY_TO_MANY);
    let mut keys: BTreeSet<Vec<(String, String)>> = [Vec::new()].into_iter().collect();
    for attribute in rule {
        // The components this attribute contributes, in their own ascending order: one
        // attribute TYPE compared across its sub-types matches whichever sub-type each
        // profile carries its value in, so the value travels alone; compared sub-type to
        // sub-type ("ONE_TO_ONE ... can only match if the sub-types are exact matches") the
        // member it came from is part of the key.
        let mut components: Vec<(String, String)> = attribute_values(profile, attribute, selector)
            .into_iter()
            .map(|(member, value)| {
                let tag = if across_sub_types { String::new() } else { member };
                (tag, value)
            })
            .collect();
        components.sort();
        components.dedup();
        // Keep the product within its cap by taking only as many of this attribute's
        // components as the keys built so far leave room for, which is at least one.
        components.truncate((MAX_MATCH_KEYS_PER_RULE / keys.len().max(1)).max(1));
        // A rule asks that every one of its attributes agree, and an attribute the profile
        // carries no value for agrees with nothing.
        if components.is_empty() {
            return BTreeSet::new();
        }
        keys = keys
            .iter()
            .flat_map(|key| {
                components.iter().map(|component| {
                    let mut key = key.clone();
                    key.push(component.clone());
                    key
                })
            })
            .collect();
    }
    keys
}

/// What `profile` carries for one rule attribute: one (member, value) pair per selected
/// profile member the profile carries a value for, each value folded as the matching
/// compares it ([`match_value`]).
///
/// The one place a rule attribute is turned into values, so a rule and the confidence score
/// beside it read the same attribute the same way.
fn attribute_values(
    profile: &Profile,
    attribute: &str,
    selector: Option<&AttributeTypesSelector>,
) -> Vec<(String, String)> {
    attribute_members(attribute, selector)
        .into_iter()
        .filter_map(|member| {
            let value = profile_attribute_value(profile, &member)?;
            (!value.is_empty()).then(|| {
                let folded = match_value(&member, &value);
                (member, folded)
            })
        })
        .collect()
}

/// The profile members one rule attribute is read from: the sub-types the domain's
/// `AttributeTypesSelector` selects for an attribute TYPE, and the member of that name for
/// every other attribute.
///
/// The three selectable types are `EmailAddress`, `PhoneNumber` and `Address`
/// (`smithy_query(query="shape", shape="AttributeTypesSelector")`), each selecting from its
/// own sub-types; a type the selector says nothing about is read from the base member alone,
/// which is the member the attribute itself names. An address attribute names a member of
/// the address (`Address.City`), so each selected address type is read at that member.
fn attribute_members(attribute: &str, selector: Option<&AttributeTypesSelector>) -> Vec<String> {
    let selected = |chosen: Option<&Vec<String>>, base: &str| -> Vec<String> {
        let chosen: Vec<String> = chosen
            .map(|chosen| chosen.iter().map(|name| sub_type_member(name)).collect())
            .unwrap_or_default();
        if chosen.is_empty() {
            vec![base.to_string()]
        } else {
            chosen
        }
    };
    if let Some(member) = attribute.strip_prefix("Address.") {
        // `Address.Address` names the address line the standard profile holds as
        // `Address1`; every other member of an address is named as the profile declares it.
        let member = if member == "Address" { "Address1" } else { member };
        return selected(selector.and_then(|selector| selector.address.as_ref()), "Address")
            .into_iter()
            .map(|address| format!("{address}.{member}"))
            .collect();
    }
    match attribute {
        "EmailAddress" => selected(
            selector.and_then(|selector| selector.email_address.as_ref()),
            "EmailAddress",
        ),
        "PhoneNumber" => selected(
            selector.and_then(|selector| selector.phone_number.as_ref()),
            "PhoneNumber",
        ),
        _ => vec![attribute.to_string()],
    }
}

/// The profile member one selected sub-type names.
///
/// The sub-types are written both as the standard profile's own member names
/// (`BusinessEmailAddress`, `HomePhoneNumber`) and in the shorter form the selector's
/// documentation spells them in (`BusinessEmail`, `HomePhone`), so the shorter form is read
/// as the member it names; `MaillingAddress` is the documented spelling of the profile's
/// `MailingAddress`. A name that is neither is read as the member of that name, which a
/// profile carrying no such member answers nothing for.
fn sub_type_member(sub_type: &str) -> String {
    match sub_type {
        "Email" => "EmailAddress".to_string(),
        "BusinessEmail" => "BusinessEmailAddress".to_string(),
        "PersonalEmail" => "PersonalEmailAddress".to_string(),
        "Phone" => "PhoneNumber".to_string(),
        "HomePhone" => "HomePhoneNumber".to_string(),
        "MobilePhone" => "MobilePhoneNumber".to_string(),
        "BusinessPhone" => "BusinessPhoneNumber".to_string(),
        "MaillingAddress" => "MailingAddress".to_string(),
        _ => sub_type.to_string(),
    }
}

/// The search key naming a match group by the id of a profile that belongs to it.
///
/// `GetSimilarProfiles` "returns a set of profiles that belong to the same matching group
/// using the matchId or profileId" (`smithy_query(query="operation",
/// operation="GetSimilarProfiles")`), so these two are the keys a group is addressed by.
pub const SEARCH_KEY_PROFILE_ID: &str = "profileId";

/// The search key naming a match group by its own `MatchId`.
pub const SEARCH_KEY_MATCH_ID: &str = "matchId";

/// Which of the two documented search keys a `GetSimilarProfiles` request names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimilarProfilesSearchKey {
    /// `profileId`: the group is the one holding the profile of that id.
    ProfileId,
    /// `matchId`: the group is the one of that id.
    MatchId,
}

/// The search key `search_key` names, or `None` for a name that is neither of the two.
///
/// A key is named as the API SPELLS it — the lower-camel form the operation documents
/// (`profileId`, `matchId`) or the member name a response reports it as (`ProfileId`,
/// `MatchId`) — and is matched exactly: the name is an identifier of a search key rather
/// than prose about one, so a spelling of it in another case names no key, and neither does
/// a profile search key ([`super::PREDEFINED_SEARCH_KEYS`]), which addresses a PROFILE
/// rather than a match group.
pub fn similar_profiles_search_key(search_key: &str) -> Option<SimilarProfilesSearchKey> {
    match search_key {
        SEARCH_KEY_PROFILE_ID | MEMBER_PROFILE_ID => Some(SimilarProfilesSearchKey::ProfileId),
        SEARCH_KEY_MATCH_ID | MEMBER_MATCH_ID => Some(SimilarProfilesSearchKey::MatchId),
        _ => None,
    }
}

/// `ProfileIds`' own member name, as a response reports a profile's id
/// (`Profile$ProfileId`): the other spelling a request addresses a group's profile by.
const MEMBER_PROFILE_ID: &str = "ProfileId";

/// `MatchId`'s own member name, as a response reports a group's id.
const MEMBER_MATCH_ID: &str = "MatchId";

/// The `BadRequestException` message for a domain whose rule-based matching is not enabled,
/// as the service words that refusal: this service's operation-named form
/// ([`super::failed_due_to`]) over the one fixed reason, whose only variable part is the
/// OPERATION's own name — the resource is named nowhere in it.
///
/// A domain that has not enabled rule-based matching has no rule-based matches to list —
/// "the flag that enables the rule-based matching process of duplicate profiles"
/// (`RuleBasedMatchingRequest$Enabled`) is what puts the process behind them in place — so
/// the listing of them is refused rather than answered as an empty page.
pub fn rule_based_matching_not_enabled(operation: &str) -> String {
    super::failed_due_to(operation, RULE_BASED_MATCHING_DISABLED)
}

/// The reason half of the refusal above, as the service spells that configuration flag in
/// its own prose.
const RULE_BASED_MATCHING_DISABLED: &str = "Rule Based Matching not enabled";

/// One value as the matching compares it: a telephone number without the punctuation a
/// number is grouped with, every other value exactly as the profile carries it.
///
/// The fold is the one this domain's own key index applies to a telephone number
/// ([`indexed_key_value`]), so `+1 555-0100` and `15550100` are one number here exactly as
/// they are one number to a search.
fn match_value(member: &str, value: &str) -> String {
    if member.ends_with("PhoneNumber") {
        indexed_key_value(KEY_PHONE, value)
    } else {
        value.to_string()
    }
}
