// SPDX-License-Identifier: CC0-1.0

//! The numbers that are available to request, and the digit pattern a request selects one
//! of them with.
//!
//! `ListAvailablePhoneNumbers` "retrieves a list of phone numbers that are available to
//! request" and `RequestPhoneNumber` leases one of them, both optionally narrowed by a
//! `NumberPreference` — "an optional selection preference used to return only phone numbers
//! that match a specific digit pattern, such as numbers that start with, end with, or
//! contain a particular sequence".
//!
//! Both read the ONE inventory described here, so what a search reports is what a lease can
//! take: a number this account already holds is in neither, and a number it leases out of
//! the inventory leaves the inventory until it is released. A lease for a kind of number
//! the inventory holds none of ([`inventory_holds`]) takes none of its numbers, and a lease
//! that names no preference and asks for a kind it has none left of is handed a synthetic
//! number instead
//! ([`ComAmazonawsPinpointsmsvoicev2Pinpointsmsvoicev2State::lease_phone_number`]), drawn
//! from a range this inventory deliberately does not overlap, so no two leases can be
//! handed the same number.
//!
//! The inventory itself is this emulator's own — no numbering plan is available to it — so
//! it is drawn from the line range the North American Numbering Plan reserves for fictional
//! use, and no number it offers can be a real subscriber's.

use std::collections::HashSet;

use super::ComAmazonawsPinpointsmsvoicev2Pinpointsmsvoicev2State;
use crate::ops::types::NumberPreferenceItem;

/// The one country the inventory holds numbers in: `ListAvailablePhoneNumbers`
/// "currently supports only `US`", so a search of any other country finds nothing rather
/// than numbers this emulator made up for it.
pub const INVENTORY_ISO_COUNTRY_CODE: &str = "US";

/// The one `NumberType` the inventory holds, which is also the only value
/// `SearchableNumberType` declares: "this operation currently supports only TEN_DLC
/// number types".
pub const INVENTORY_NUMBER_TYPE: &str = "TEN_DLC";

/// The `NumberCapability` values a number in the inventory supports, so a search that asks
/// for one it does not finds nothing.
///
/// A 10DLC number is a standard local long code, which carries the text and voice
/// capabilities of one; `RCS` is carried by an RCS agent — its own origination identity in
/// this service, created by `CreateRcsAgent` — and not by a phone-number lease, so no
/// number the inventory offers supports it.
pub const INVENTORY_NUMBER_CAPABILITIES: &[&str] = &["MMS", "SMS", "VOICE"];

/// The area codes the inventory holds numbers in. Ten of them, so a pattern search has
/// something to narrow: a number's area code is the part a `StartsWith` preference selects
/// on.
const INVENTORY_AREA_CODES: &[&str] = &[
    "202", "206", "212", "312", "415", "425", "512", "646", "702", "737",
];

/// The central office code every number in the inventory carries, and the first of the line
/// numbers behind it.
///
/// `555-0100` through `555-0199` is the block the North American Numbering Plan reserves
/// for fictional use, so a number the inventory offers reaches no real subscriber.
const INVENTORY_CENTRAL_OFFICE_CODE: &str = "555";

/// The first line number of the reserved block (see [`INVENTORY_CENTRAL_OFFICE_CODE`]).
const INVENTORY_FIRST_LINE_NUMBER: u32 = 100;

/// How many line numbers of the reserved block each area code contributes. The block holds
/// a hundred; half of it is far more than the ten one page may report, and keeps the whole
/// inventory small enough to walk on every search.
const INVENTORY_LINE_NUMBERS_PER_AREA_CODE: u32 = 50;

/// Every number the inventory is drawn from, in E.164, in ascending order — the order a
/// search reports and pages through.
pub fn inventory() -> Vec<String> {
    let mut numbers = Vec::with_capacity(
        INVENTORY_AREA_CODES.len() * INVENTORY_LINE_NUMBERS_PER_AREA_CODE as usize,
    );
    for area_code in INVENTORY_AREA_CODES {
        for offset in 0..INVENTORY_LINE_NUMBERS_PER_AREA_CODE {
            let line_number = INVENTORY_FIRST_LINE_NUMBER + offset;
            numbers.push(format!(
                "+1{area_code}{INVENTORY_CENTRAL_OFFICE_CODE}{line_number:04}"
            ));
        }
    }
    numbers
}

/// The `PreferenceType` that selects numbers beginning with the filter value.
pub const PREFERENCE_STARTS_WITH: &str = "StartsWith";
/// The `PreferenceType` that selects numbers ending with the filter value.
pub const PREFERENCE_ENDS_WITH: &str = "EndsWith";
/// The `PreferenceType` that selects numbers containing the filter value.
pub const PREFERENCE_CONTAINS: &str = "Contains";
/// The `PreferenceType` that selects the number equal to the filter value.
pub const PREFERENCE_EXACT_MATCH: &str = "ExactMatch";

/// How many filter values a PATTERN preference may name.
///
/// `NumberFilterList` carries up to ten values, of which "max 1 [is] for pattern types
/// (StartsWith/EndsWith/Contains), max 10 for ExactMatch": one digit pattern describes one
/// shape of number, while an exact match may name each number it would accept.
pub const MAX_PATTERN_FILTER_VALUES: usize = 1;

/// The input member a refused `NumberPreference` names in `ValidationException$Fields`.
pub const NUMBER_PREFERENCE_FIELD: &str = "NumberPreference";

/// The digits of a phone number or of a filter value: both are written with an optional
/// leading `+` (`PhoneNumber` is `^\+?[1-9][0-9]{1,18}$` and `NumberFilterValue`
/// `^\+?[0-9]{1,15}$`), so a pattern matches the same numbers however the caller wrote it.
fn number_digits(value: &str) -> &str {
    value.strip_prefix('+').unwrap_or(value)
}

/// What one `NumberPreference` asks for: the match type and the digit patterns to match
/// with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumberPreference<'a> {
    /// A `PreferenceType`.
    pub preference_type: &'a str,
    /// The `NumberFilterValue`s a number has to match one of.
    pub filters: &'a [String],
}

impl NumberPreference<'_> {
    /// Whether `number` is one this preference selects: its digits match ANY of the filter
    /// values, in the way the preference's match type names.
    pub fn matches(&self, number: &str) -> bool {
        let digits = number_digits(number);
        self.filters.iter().any(|filter| {
            let filter = number_digits(filter);
            match self.preference_type {
                PREFERENCE_STARTS_WITH => digits.starts_with(filter),
                PREFERENCE_ENDS_WITH => digits.ends_with(filter),
                PREFERENCE_CONTAINS => digits.contains(filter),
                PREFERENCE_EXACT_MATCH => digits == filter,
                // A `PreferenceType` the model does not declare cannot reach here: the
                // enum's values are refused at the boundary, before any handler runs.
                _ => false,
            }
        })
    }
}

/// Why a `NumberPreference` was refused: the wording the operation that read it lifts into
/// its own modelled `ValidationException`, as the exception's `Message` and as its
/// `NumberPreference` field entry's message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberPreferenceRejection {
    /// The exception's `Message`.
    pub message: String,
    /// The `ValidationExceptionField$Message` for [`NUMBER_PREFERENCE_FIELD`].
    pub field_message: String,
}

/// The selection a request's `NumberPreference` member asks for: `None` when it names
/// none, or the refusal of a preference no number can be selected by.
///
/// The ONE reading of the member, so the search and the lease narrow their inventory by
/// exactly the same rule.
pub fn read_number_preference(
    items: Option<&[NumberPreferenceItem]>,
) -> Result<Option<NumberPreference<'_>>, NumberPreferenceRejection> {
    // `NumberPreferenceList` and `PreferenceTypeList` both hold exactly one entry, which
    // the boundary walk has already enforced; a request that somehow carries neither asks
    // for no selection at all rather than for one that matches nothing.
    let Some(item) = items.and_then(<[NumberPreferenceItem]>::first) else {
        return Ok(None);
    };
    let Some(preference_type) = item.preference_type.first() else {
        return Ok(None);
    };
    let preference = NumberPreference {
        preference_type,
        filters: &item.filter,
    };
    if preference_type != PREFERENCE_EXACT_MATCH
        && preference.filters.len() > MAX_PATTERN_FILTER_VALUES
    {
        return Err(NumberPreferenceRejection {
            message: super::invalid_parameters_message(&[NUMBER_PREFERENCE_FIELD]),
            field_message: format!(
                "{preference_type} accepts at most {MAX_PATTERN_FILTER_VALUES} filter value, \
                 but {} were provided",
                preference.filters.len()
            ),
        });
    }
    Ok(Some(preference))
}

/// Whether the inventory holds numbers of the kind a request asks for: its country, its
/// `NumberType`, and capabilities a number of that type supports.
///
/// The ONE rule the search and the lease both apply, so neither can select a number the
/// other would not: a request outside it is a request for a kind of number the inventory
/// offers none of, whatever digit pattern it names.
pub fn inventory_holds(
    iso_country_code: &str,
    number_type: &str,
    number_capabilities: &[String],
) -> bool {
    iso_country_code == INVENTORY_ISO_COUNTRY_CODE
        && number_type == INVENTORY_NUMBER_TYPE
        && number_capabilities
            .iter()
            .all(|capability| INVENTORY_NUMBER_CAPABILITIES.contains(&capability.as_str()))
}

impl ComAmazonawsPinpointsmsvoicev2Pinpointsmsvoicev2State {
    /// The numbers of [`inventory`] this account can still request, in ascending order:
    /// every one it does not already hold, narrowed by `preference` when the request names
    /// one.
    ///
    /// Reading it writes nothing: which numbers are available follows from the leases the
    /// store already holds.
    pub fn available_phone_numbers(&self, preference: Option<NumberPreference<'_>>) -> Vec<String> {
        let leased: HashSet<&str> = self
            .phone_numbers
            .values()
            .map(|record| record.phone_number.as_str())
            .collect();
        inventory()
            .into_iter()
            .filter(|number| !leased.contains(number.as_str()))
            .filter(|number| preference.is_none_or(|preference| preference.matches(number)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    //! The inventory a search reports out of, and the digit-pattern rule it is narrowed by.

    use super::*;
    use crate::ops::types::{NUMBER_CAPABILITY_VALUES, PREFERENCE_TYPE_VALUES};

    /// One preference over `filters`, as a handler reads it off a request.
    fn preference(preference_type: &str, filters: &[&str]) -> NumberPreferenceItem {
        NumberPreferenceItem {
            preference_type: vec![preference_type.to_string()],
            filter: filters.iter().map(|value| (*value).to_string()).collect(),
        }
    }

    /// Every number the inventory offers is an E.164 number of the reserved fictional
    /// block, and no two of them are the same.
    #[test]
    fn the_inventory_holds_distinct_reserved_numbers() {
        let numbers = inventory();
        assert_eq!(
            numbers.len(),
            INVENTORY_AREA_CODES.len() * INVENTORY_LINE_NUMBERS_PER_AREA_CODE as usize,
            "case \"inventory size\": expected one number per area code and line number, got \
             {}",
            numbers.len()
        );
        let distinct: HashSet<&String> = numbers.iter().collect();
        assert_eq!(
            distinct.len(),
            numbers.len(),
            "case \"distinct numbers\": expected no number twice, got {} of {}",
            distinct.len(),
            numbers.len()
        );
        for number in &numbers {
            let digits = number_digits(number);
            assert!(
                digits.len() == 11
                    && digits.starts_with('1')
                    && digits.chars().all(|digit| digit.is_ascii_digit()),
                "case {number:?}: expected an E.164 US number, got {number:?}"
            );
            let line_number: u32 = digits[7..].parse().unwrap_or_default();
            assert!(
                digits[4..7] == *INVENTORY_CENTRAL_OFFICE_CODE
                    && (INVENTORY_FIRST_LINE_NUMBER
                        ..INVENTORY_FIRST_LINE_NUMBER + INVENTORY_LINE_NUMBERS_PER_AREA_CODE)
                        .contains(&line_number),
                "case {number:?}: expected a number of the reserved fictional block, got \
                 {number:?}"
            );
        }
    }

    /// Each `PreferenceType` matches the digits of a number in its own way, and a filter
    /// value written with or without the leading `+` matches the same numbers.
    #[test]
    fn each_preference_type_matches_the_numbers_its_pattern_describes() {
        // (case, preference type, filter values, number, matches?)
        let cases: &[(&str, &str, &[&str], &str, bool)] = &[
            ("a prefix the number carries", PREFERENCE_STARTS_WITH, &["+1202"], "+12025550100", true),
            ("a prefix written without the plus", PREFERENCE_STARTS_WITH, &["1202"], "+12025550100", true),
            ("a prefix another area code carries", PREFERENCE_STARTS_WITH, &["+1206"], "+12025550100", false),
            ("a suffix the number ends with", PREFERENCE_ENDS_WITH, &["0100"], "+12025550100", true),
            ("a suffix the number does not end with", PREFERENCE_ENDS_WITH, &["0199"], "+12025550100", false),
            ("a sequence inside the number", PREFERENCE_CONTAINS, &["5550"], "+12025550100", true),
            ("a sequence the number does not carry", PREFERENCE_CONTAINS, &["4321"], "+12025550100", false),
            ("the number itself", PREFERENCE_EXACT_MATCH, &["+12025550100"], "+12025550100", true),
            ("the number itself without the plus", PREFERENCE_EXACT_MATCH, &["12025550100"], "+12025550100", true),
            ("a prefix of the number, exactly matched", PREFERENCE_EXACT_MATCH, &["+1202555"], "+12025550100", false),
            (
                "one of several exactly matched numbers",
                PREFERENCE_EXACT_MATCH,
                &["+12025550199", "+12025550100"],
                "+12025550100",
                true,
            ),
        ];
        for (case, preference_type, filters, number, expected) in cases {
            let item = preference(preference_type, filters);
            let read = read_number_preference(Some(std::slice::from_ref(&item)))
                .unwrap_or_else(|rejection| panic!("case {case:?}: expected a preference, got {rejection:?}"))
                .unwrap_or_else(|| panic!("case {case:?}: expected a preference, got none"));
            let matched = read.matches(number);
            assert_eq!(
                matched, *expected,
                "case {case:?}: expected {number:?} to match {preference_type} {filters:?} = \
                 {expected}, got {matched}"
            );
        }
        // Every declared `PreferenceType` is one this rule matches by, so none of them
        // silently selects nothing.
        for preference_type in PREFERENCE_TYPE_VALUES {
            let item = preference(preference_type, &["12025550100"]);
            let read = read_number_preference(Some(std::slice::from_ref(&item)))
                .ok()
                .flatten()
                .unwrap_or_else(|| panic!("case {preference_type:?}: expected a preference"));
            assert!(
                read.matches("+12025550100"),
                "case {preference_type:?}: every declared PreferenceType matches the number its \
                 filter names"
            );
        }
    }

    /// A pattern preference names ONE digit pattern; an exact match may name up to the ten
    /// numbers `NumberFilterList` holds.
    #[test]
    fn a_pattern_preference_takes_one_filter_value() {
        let several = ["12025550100".to_string(), "12025550101".to_string()];
        for preference_type in PREFERENCE_TYPE_VALUES {
            let item = preference(
                preference_type,
                &several.iter().map(String::as_str).collect::<Vec<&str>>(),
            );
            let read = read_number_preference(Some(std::slice::from_ref(&item)));
            if **preference_type == *PREFERENCE_EXACT_MATCH {
                assert!(
                    read.is_ok(),
                    "case {preference_type:?}: an exact match may name several numbers, got \
                     {read:?}"
                );
            } else {
                assert!(
                    read.is_err(),
                    "case {preference_type:?}: a pattern preference takes one filter value, got \
                     {read:?}"
                );
            }
        }
    }

    /// A number the account already holds is not available, and a search asking for a
    /// capability a 10DLC number does not carry is a search of an inventory with none.
    #[test]
    fn a_leased_number_is_no_longer_available() {
        let mut state = ComAmazonawsPinpointsmsvoicev2Pinpointsmsvoicev2State::default();
        let available = state.available_phone_numbers(None);
        let first = available
            .first()
            .cloned()
            .expect("the inventory offers a number");
        state.lease_phone_number(
            super::super::DEFAULT_REGION,
            super::super::RequestedNumber {
                iso_country_code: INVENTORY_ISO_COUNTRY_CODE.to_string(),
                message_type: "TRANSACTIONAL".to_string(),
                number_capabilities: vec!["SMS".to_string()],
                number_type: INVENTORY_NUMBER_TYPE.to_string(),
                selected: Some(first.clone()),
            },
            std::time::SystemTime::UNIX_EPOCH,
        );
        let after = state.available_phone_numbers(None);
        assert!(
            !after.contains(&first),
            "case \"a leased number\": expected {first:?} to leave the inventory, got {} numbers \
             still holding it",
            after.len()
        );
        assert_eq!(
            after.len(),
            available.len() - 1,
            "case \"a leased number\": expected exactly one number fewer, got {} of {}",
            after.len(),
            available.len()
        );
        // The capabilities the inventory offers are a subset of the ones the model
        // declares, and `RCS` is not one of them.
        for capability in INVENTORY_NUMBER_CAPABILITIES {
            assert!(
                NUMBER_CAPABILITY_VALUES.contains(capability),
                "case {capability:?}: the inventory offers only declared NumberCapability values"
            );
        }
        assert!(
            !INVENTORY_NUMBER_CAPABILITIES.contains(&"RCS"),
            "case \"RCS\": an RCS agent carries that capability, not a phone-number lease"
        );
    }

    /// The inventory holds numbers of ONE kind: the country, the number type and the
    /// capabilities a number of that type supports.
    #[test]
    fn only_one_kind_of_number_is_held() {
        // (case, country, number type, capabilities, held?)
        let cases: &[(&str, &str, &str, &[&str], bool)] = &[
            ("the kind the inventory holds", "US", "TEN_DLC", &["SMS"], true),
            (
                "every capability a 10DLC number carries",
                "US",
                "TEN_DLC",
                INVENTORY_NUMBER_CAPABILITIES,
                true,
            ),
            ("another country", "GB", "TEN_DLC", &["SMS"], false),
            ("another number type", "US", "TOLL_FREE", &["SMS"], false),
            ("a capability it does not carry", "US", "TEN_DLC", &["RCS"], false),
            (
                "a capability set one of whose entries it does not carry",
                "US",
                "TEN_DLC",
                &["SMS", "RCS"],
                false,
            ),
        ];
        for (case, country, number_type, capabilities, expected) in cases {
            let capabilities: Vec<String> = capabilities
                .iter()
                .map(|capability| (*capability).to_string())
                .collect();
            let held = inventory_holds(country, number_type, &capabilities);
            assert_eq!(
                held, *expected,
                "case {case:?}: expected the inventory to hold that kind = {expected}, got {held}"
            );
        }
    }
}
