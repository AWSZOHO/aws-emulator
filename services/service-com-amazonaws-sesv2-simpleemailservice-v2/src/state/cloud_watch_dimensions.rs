// SPDX-License-Identifier: CC0-1.0

//! The rules a CloudWatch event destination's dimension configurations are held to, and
//! the wording a destination outside them is refused with.
//!
//! A `CloudWatchDestination` carries "an array of objects that define the dimensions to
//! use when you send email events to Amazon CloudWatch", each naming the dimension it
//! publishes (`DimensionName`) and the value it publishes when a send supplies none
//! (`DefaultDimensionValue`). Both members state what they may hold —
//! `DimensionName` "can only contain ASCII letters (a-z, A-Z), numbers (0-9),
//! underscores (_), or dashes (-)" and "can contain no more than 255 characters", and
//! `DefaultDimensionValue` states the same two criteria — and a destination may declare
//! only so many dimensions at all, so a definition outside any of those is a dimension
//! set no metric could ever be published under.
//!
//! Split out of the state module root so this one concern lives in its own file; every
//! item is re-exported from [`crate::state`], so a caller still reaches it as
//! `crate::state::…`. The rules are read by
//! [`crate::state::checked_event_destination_definition`], the one check every operation
//! that takes an `EventDestinationDefinition` runs, so the create of a destination and an
//! update of the same destination hold it to exactly the same rules, and a destination
//! outside them is refused before anything is written.

/// How many dimensions ONE CloudWatch destination may declare.
///
/// A service-side ceiling rather than a modelled one: a destination carrying more is
/// refused naming this number, and the refusal names no other value
/// ([`cloud_watch_dimension_count_exceeded`]).
pub const MAX_CLOUD_WATCH_DIMENSIONS: usize = 10;

/// The longest an Amazon CloudWatch dimension NAME may be, from
/// `CloudWatchDimensionConfiguration$DimensionName`'s own documentation: it "can contain
/// no more than 255 characters".
pub const MAX_DIMENSION_NAME_LEN: usize = 255;

/// The longest the DEFAULT VALUE of an Amazon CloudWatch dimension may be, from
/// `CloudWatchDimensionConfiguration$DefaultDimensionValue`'s own documentation: it "can
/// contain no more than 255 characters".
pub const MAX_DEFAULT_DIMENSION_VALUE_LEN: usize = 255;

/// Whether every character of `value` is one a dimension NAME is built from: a 7-bit
/// ASCII letter or digit, an underscore, a dash or a colon. The empty string carries
/// none of them, so it is no name either.
///
/// The colon is admitted beyond the member's own prose because the dimension names SES
/// itself publishes a send under are spelled with one (`ses:configuration-set`, the tag
/// SES applies to every send made through a configuration set), and a destination
/// declaring one of those is accepted.
fn is_dimension_name_text(value: &str) -> bool {
    !value.is_empty()
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | ':')
        })
}

/// Whether every character of `value` is one a dimension's DEFAULT VALUE is built from: a
/// 7-bit ASCII letter or digit, an underscore, a dash, an at sign or a period. The empty
/// string carries none of them, so it is no such value.
///
/// The at sign and the period are admitted beyond the member's own prose because the
/// refusal SES answers for a default value outside the set names them as allowed.
fn is_default_dimension_value_text(value: &str) -> bool {
    !value.is_empty()
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '@' | '.')
        })
}

/// How this service words the refusal of a destination declaring more dimensions than one
/// may: entirely fixed text naming the ceiling, carrying no value of the request.
pub fn cloud_watch_dimension_count_exceeded() -> String {
    format!(
        "CloudWatch destinations cannot have more than {MAX_CLOUD_WATCH_DIMENSIONS} dimensions."
    )
}

/// How this service words the refusal of a dimension NAME outside the character set
/// ([`is_dimension_name_text`]): the fixed text `Invalid dimension name <`, `>: only
/// alphanumeric ASCII characters, "_", and "-" are allowed.`, with the refused name as
/// the request spelled it.
pub fn invalid_dimension_name(name: &str) -> String {
    format!(
        "Invalid dimension name <{name}>: only alphanumeric ASCII characters, \"_\", and \"-\" \
         are allowed."
    )
}

/// How this service words the refusal of a dimension NAME past its ceiling: the fixed text
/// `Dimension name <`, `> exceeds the maximum length <`, `>.`, with the refused name as the
/// request spelled it and the ceiling it is held to.
pub fn dimension_name_too_long(name: &str) -> String {
    format!("Dimension name <{name}> exceeds the maximum length <{MAX_DIMENSION_NAME_LEN}>.")
}

/// How this service words the refusal of a dimension's DEFAULT VALUE outside the character
/// set ([`is_default_dimension_value_text`]): the fixed text `Invalid default value <`, `>
/// for dimension <`, `>: only alphanumeric ASCII characters, "_", "@", ".", and "-" are
/// allowed.`, with the refused value and the dimension it belongs to as the request spelled
/// them.
pub fn invalid_default_dimension_value(name: &str, value: &str) -> String {
    format!(
        "Invalid default value <{value}> for dimension <{name}>: only alphanumeric ASCII \
         characters, \"_\", \"@\", \".\", and \"-\" are allowed."
    )
}

/// How this service words the refusal of a dimension's DEFAULT VALUE past its ceiling: the
/// fixed text `Default value <`, `> for dimension <`, `> exceeds the maximum length <`,
/// `>.`, with the refused value and the dimension it belongs to as the request spelled them
/// and the ceiling it is held to.
pub fn default_dimension_value_too_long(name: &str, value: &str) -> String {
    format!(
        "Default value <{value}> for dimension <{name}> exceeds the maximum length \
         <{MAX_DEFAULT_DIMENSION_VALUE_LEN}>."
    )
}

/// `Ok(())` when `dimensions` is a dimension set a CloudWatch destination may publish
/// under, and the refusal wording otherwise.
///
/// The count is read first, because it is a fault of the DESTINATION rather than of one
/// member's value; each configuration is then read for what its own two members have to
/// hold, in the order the request listed them, so the fault a caller is told about is the
/// first one the destination carries.
pub fn checked_cloud_watch_dimensions(
    dimensions: &[crate::ops::types::CloudWatchDimensionConfiguration],
) -> Result<(), String> {
    if dimensions.len() > MAX_CLOUD_WATCH_DIMENSIONS {
        return Err(cloud_watch_dimension_count_exceeded());
    }
    for dimension in dimensions {
        let name = &dimension.dimension_name;
        if !is_dimension_name_text(name) {
            return Err(invalid_dimension_name(name));
        }
        if name.chars().count() > MAX_DIMENSION_NAME_LEN {
            return Err(dimension_name_too_long(name));
        }
        let value = &dimension.default_dimension_value;
        if !is_default_dimension_value_text(value) {
            return Err(invalid_default_dimension_value(name, value));
        }
        if value.chars().count() > MAX_DEFAULT_DIMENSION_VALUE_LEN {
            return Err(default_dimension_value_too_long(name, value));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One dimension configuration, with the name and default value a case supplies.
    fn dimension(name: &str, value: &str) -> crate::ops::types::CloudWatchDimensionConfiguration {
        crate::ops::types::CloudWatchDimensionConfiguration {
            dimension_name: name.to_string(),
            dimension_value_source: "MESSAGE_TAG".to_string(),
            default_dimension_value: value.to_string(),
        }
    }

    #[test]
    fn the_dimension_count_is_read_before_any_members_value() {
        // A destination one past the ceiling is refused for its COUNT even where every
        // configuration in it is legal, and the refusal names no value of the request.
        let dimensions: Vec<_> = (0..=MAX_CLOUD_WATCH_DIMENSIONS)
            .map(|index| dimension(&format!("d{index:02}"), "none"))
            .collect();
        assert_eq!(
            checked_cloud_watch_dimensions(&dimensions),
            Err(cloud_watch_dimension_count_exceeded()),
            "case {:?} dimensions: expected the count refusal, got {:?}",
            dimensions.len(),
            checked_cloud_watch_dimensions(&dimensions)
        );
        assert_eq!(
            checked_cloud_watch_dimensions(&dimensions[..MAX_CLOUD_WATCH_DIMENSIONS]),
            Ok(()),
            "case {MAX_CLOUD_WATCH_DIMENSIONS:?} dimensions: expected the ceiling itself to be \
             admitted, got {:?}",
            checked_cloud_watch_dimensions(&dimensions[..MAX_CLOUD_WATCH_DIMENSIONS])
        );
    }

    #[test]
    fn each_members_character_set_and_ceiling_is_read_in_member_order() {
        let past_the_name = "N".repeat(MAX_DIMENSION_NAME_LEN + 1);
        let past_the_value = "v".repeat(MAX_DEFAULT_DIMENSION_VALUE_LEN + 1);
        let cases: [(&str, &str, Result<(), String>); 7] = [
            ("ses:configuration-set", "none", Ok(())),
            ("team-id_9", "user@example.com", Ok(())),
            (
                "team.id",
                "none",
                Err(invalid_dimension_name("team.id")),
            ),
            (
                &past_the_name,
                "none",
                Err(dimension_name_too_long(&past_the_name)),
            ),
            (
                "campaign",
                "spring sale",
                Err(invalid_default_dimension_value("campaign", "spring sale")),
            ),
            (
                "campaign",
                &past_the_value,
                Err(default_dimension_value_too_long("campaign", &past_the_value)),
            ),
            // The NAME is read before the default value, so a configuration breaking both
            // is refused for its name.
            (
                "team.id",
                "spring sale",
                Err(invalid_dimension_name("team.id")),
            ),
        ];
        for (name, value, expected) in cases {
            let actual = checked_cloud_watch_dimensions(&[dimension(name, value)]);
            assert_eq!(
                actual, expected,
                "case name {name:?} value {value:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    #[test]
    fn each_members_ceiling_admits_exactly_its_own_length() {
        // The published bounds themselves, and one character past each.
        for (member, name, value) in [
            (
                "DimensionName",
                "N".repeat(MAX_DIMENSION_NAME_LEN),
                "none".to_string(),
            ),
            (
                "DefaultDimensionValue",
                "campaign".to_string(),
                "v".repeat(MAX_DEFAULT_DIMENSION_VALUE_LEN),
            ),
        ] {
            let actual = checked_cloud_watch_dimensions(&[dimension(&name, &value)]);
            assert_eq!(
                actual,
                Ok(()),
                "case {member:?} at its ceiling: expected it to be admitted, got {actual:?}"
            );
        }
    }
}
