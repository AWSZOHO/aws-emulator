// SPDX-License-Identifier: CC0-1.0

//! How a tag map whose keys or values are outside their modelled lengths is REFUSED, and the
//! same for the list of keys a removal names.
//!
//! `TagMap` targets `TagKey` (`@length(min: 1, max: 128)`) for its keys and `TagValue`
//! (`@length(min: 0, max: 256)`) for its values. A map's KEYS are not reached by the
//! protocol's boundary validator — the walk treats a key as a path segment rather than as a
//! constrained leaf — and its VALUES are reported at the ENTRY the walk found them at
//! (`tags.<key>`) rather than at the member a map constraint belongs to, so the refusal this
//! service answers is worded here:
//!
//! ```text
//! <n> validation error(s) detected: Value '<the map>' at '<member>' failed to satisfy
//! constraint: Map keys|Map value must satisfy constraint: [<the bounds of that side>]
//! ```
//!
//! Every PART of that sentence is the shared one — the requirement sentences, the grouped
//! clause, the map's own rendering and the envelope all come from
//! [`::service_common::validation_message`] and [`::service_common::validation`] — so this
//! module decides only which side of which member broke, which is the half that needs the
//! request. One clause per SIDE whose constraint was broken: the constraint belongs to the
//! key or value shape rather than to one entry, so a map with several over-long keys broke one
//! constraint and states it once, which is also what keeps the sentence proportional to the
//! request.

use ::aws_smithy_schema_server::constraints::ViolationKind;
use ::service_common::validation::{rendered_list, rendered_map};
use ::service_common::validation_message::{
    collection_clause, element_set_requirement, envelope_over, map_key_set_requirement,
    map_value_set_requirement, requirement,
};

use super::{MAX_TAG_KEY_CHARS, MAX_TAG_VALUE_CHARS, MIN_TAG_KEY_CHARS, MIN_TAG_VALUE_CHARS};

/// The one `ValidationException` message a tag map outside those lengths is refused with, or
/// `None` for a map every entry of which is inside them.
pub fn tag_map_length_refusal<'a>(
    member: &str,
    entries: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Option<String> {
    envelope_over(&tag_map_length_clauses(member, entries))
}

/// The clause of each side of the map whose constraint was broken — the parts
/// [`tag_map_length_refusal`] states, for a caller that has clauses of its own to state
/// beside them. Keys first, which is the order the map declares its sides in.
pub fn tag_map_length_clauses<'a>(
    member: &str,
    entries: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Vec<String> {
    // Keyed, so one map is stated one way whatever order its entries arrived in.
    let entries: ::std::collections::BTreeMap<&str, &str> = entries.into_iter().collect();
    let broken_keys = entries.keys().any(|key| !key_length_is_legal(key));
    let broken_values = entries.values().any(|value| !value_length_is_legal(value));
    if !broken_keys && !broken_values {
        return Vec::new();
    }
    let rendered: Vec<(&str, &str)> = entries.into_iter().collect();
    let rendered = rendered_map(&rendered);
    [
        broken_keys.then(|| {
            collection_clause(
                member,
                Some(&rendered),
                &map_key_set_requirement(&length_requirements(
                    MIN_TAG_KEY_CHARS,
                    MAX_TAG_KEY_CHARS,
                )),
            )
        }),
        broken_values.then(|| {
            collection_clause(
                member,
                Some(&rendered),
                &map_value_set_requirement(&length_requirements(
                    MIN_TAG_VALUE_CHARS,
                    MAX_TAG_VALUE_CHARS,
                )),
            )
        }),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The refusal of a `TagKey` LIST carrying a key outside `TagKey`'s modelled length, or
/// `None` when every key is inside it.
///
/// A list member's own value is the LIST, so that is what the clause quotes — every key the
/// request carried, in the order it carried them — and the constraint named is the ELEMENT
/// shape's. One clause however many keys break it, for the reason a map states one per side.
pub fn tag_key_list_length_refusal<'a>(
    member: &str,
    keys: impl IntoIterator<Item = &'a str>,
) -> Option<String> {
    let keys: Vec<&str> = keys.into_iter().collect();
    if keys.iter().all(|key| key_length_is_legal(key)) {
        return None;
    }
    let clause = collection_clause(
        member,
        Some(&rendered_list(&keys)),
        &element_set_requirement(&length_requirements(MIN_TAG_KEY_CHARS, MAX_TAG_KEY_CHARS)),
    );
    envelope_over(&[clause])
}

/// Whether `key` is within `TagKey`'s modelled length. Counted in Unicode code points, as
/// Smithy `@length` counts a string.
pub fn key_length_is_legal(key: &str) -> bool {
    (MIN_TAG_KEY_CHARS..=MAX_TAG_KEY_CHARS).contains(&key.chars().count())
}

/// Whether `value` is within `TagValue`'s modelled length.
pub fn value_length_is_legal(value: &str) -> bool {
    (MIN_TAG_VALUE_CHARS..=MAX_TAG_VALUE_CHARS).contains(&value.chars().count())
}

/// What a value of that side has to satisfy, in the order a clause states the two halves of a
/// `@length`: the maximum, then the minimum. Each sentence is the framework's own
/// ([`requirement`]), so a bound this module lists cannot be worded differently from the one a
/// member the walk reported gets.
fn length_requirements(min_chars: usize, max_chars: usize) -> Vec<String> {
    [
        requirement(ViolationKind::MaxLength(max_chars as i64)),
        requirement(ViolationKind::MinLength(min_chars as i64)),
    ]
    .to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a tag map outside `TagKey`'s or `TagValue`'s modelled length is refused in the
    /// validator's envelope, naming the whole map as the member's value and the bounds of the
    /// side whose constraint was broken; a map inside both lengths is not refused at all.
    #[test]
    fn a_tag_length_violation_is_stated_in_the_validators_envelope() {
        /// (case, the map's entries, the message it is refused with)
        type Row<'a> = (&'a str, &'a [(&'a str, &'a str)], Option<String>);
        let over_key = "k".repeat(MAX_TAG_KEY_CHARS + 1);
        let over_value = "v".repeat(MAX_TAG_VALUE_CHARS + 1);
        let at_key = "k".repeat(MAX_TAG_KEY_CHARS);
        let at_value = "v".repeat(MAX_TAG_VALUE_CHARS);
        let key_entry: &[(&str, &str)] = &[(over_key.as_str(), "v")];
        let value_entry: &[(&str, &str)] = &[("k", over_value.as_str())];
        let at_bounds: &[(&str, &str)] = &[(at_key.as_str(), at_value.as_str())];
        let empty_key: &[(&str, &str)] = &[("", "v")];
        let both: &[(&str, &str)] = &[("a", over_value.as_str()), (over_key.as_str(), "v")];
        let rows: &[Row<'_>] = &[
            (
                "a key one character past its maximum",
                key_entry,
                Some(format!(
                    "1 validation error detected: Value '{{{over_key}=v}}' at 'tags' failed to \
                     satisfy constraint: Map keys must satisfy constraint: [Member must have \
                     length less than or equal to 128, Member must have length greater than or \
                     equal to 1]"
                )),
            ),
            (
                "a value one character past its maximum",
                value_entry,
                Some(format!(
                    "1 validation error detected: Value '{{k={over_value}}}' at 'tags' failed to \
                     satisfy constraint: Map value must satisfy constraint: [Member must have \
                     length less than or equal to 256, Member must have length greater than or \
                     equal to 0]"
                )),
            ),
            (
                "an empty key, below the key minimum",
                empty_key,
                Some(
                    "1 validation error detected: Value '{=v}' at 'tags' failed to satisfy \
                     constraint: Map keys must satisfy constraint: [Member must have length less \
                     than or equal to 128, Member must have length greater than or equal to 1]"
                        .to_string(),
                ),
            ),
            ("a key and a value at their maxima", at_bounds, None),
            ("an empty map", &[], None),
        ];
        for (case, entries, expected) in rows {
            let actual = tag_map_length_refusal("tags", entries.iter().copied());
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }

        // Two sides broken in one map are counted, and stated in the order the map declares
        // its sides.
        let actual = tag_map_length_refusal("tags", both.iter().copied());
        let message = actual.unwrap_or_default();
        assert!(
            message.starts_with("2 validation errors detected: ")
                && message.contains("Map value must satisfy constraint:")
                && message.contains("Map keys must satisfy constraint:"),
            "case \"two violations\": expected both clauses under a count of two, got {message:?}"
        );
        assert!(
            message.find("Map keys").unwrap_or_default()
                < message.find("Map value").unwrap_or_default(),
            "case \"two violations\": expected the key side stated first, got {message:?}"
        );

        // Several over-long keys break ONE constraint, so the sentence states it once.
        let many: &[(&str, &str)] = &[
            (over_key.as_str(), "v"),
            ("kk-another-over-long-key-....", "v"),
        ];
        let message = tag_map_length_refusal("tags", many.iter().copied()).unwrap_or_default();
        assert!(
            message.starts_with("1 validation error detected: "),
            "case \"two over-long keys\": expected one violation, got {message:?}"
        );
    }

    /// RULE: a list of tag keys carrying one outside `TagKey`'s length is refused with the
    /// whole LIST as the member's value and the element shape's bounds as the requirement.
    #[test]
    fn a_tag_key_list_refusal_quotes_the_whole_list() {
        let over_key = "k".repeat(MAX_TAG_KEY_CHARS + 1);
        let legal: &[&str] = &["env", "owner"];
        assert_eq!(
            tag_key_list_length_refusal("tagKeys", legal.iter().copied()),
            None,
            "case \"every key inside the bound\": expected no refusal"
        );
        let offending: &[&str] = &["env", over_key.as_str(), "owner"];
        let expected = format!(
            "1 validation error detected: Value '[env, {over_key}, owner]' at 'tagKeys' failed \
             to satisfy constraint: Member must satisfy constraint: [Member must have length \
             less than or equal to 128, Member must have length greater than or equal to 1]"
        );
        let actual = tag_key_list_length_refusal("tagKeys", offending.iter().copied());
        assert_eq!(
            actual,
            Some(expected.clone()),
            "case \"one key past the bound\": expected {expected:?}, got {actual:?}"
        );
    }
}
