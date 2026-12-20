// SPDX-License-Identifier: CC0-1.0

//! The `AwsTagMap` constraints no boundary walk applies: the ones a tag KEY has to satisfy.
//!
//! The validating walk in front of every handler treats a map's key as a path SEGMENT rather
//! than as a value of the key shape, so a request is held to `TagKey`'s own `@length` and
//! `@pattern` nowhere before a handler runs, while a tag's VALUE — reached as a value of the
//! map — is already checked against `TagValue`'s. This module closes that gap for every
//! operation of this service that takes an `AwsTagMap`, so one map is judged the same way
//! whichever operation carried it.
//!
//! The clause is the shared one
//! (`service_common::validation_message::map_key_refusal_quoting`): the framework's own
//! envelope, stated at the MAP member, listing what a key has to satisfy — so a request
//! refused for its key reads exactly like one refused for its value, and the requirements are
//! the framework's sentences rather than this crate's.

use super::*;

/// The member path a clause about a `Tags` member names: the lowerCamel spelling the
/// validating walk reports a violation of a top-level member at.
pub const TAGS_MEMBER_PATH: &str = "tags";

/// The fewest characters a tag key carries: `AwsTagMap`'s key target `TagKey` is
/// `@length(min: 1, max: 128)`
/// (`smithy_query(query="shape",shape="TagKey")`).
const TAG_KEY_MIN_LENGTH: i64 = 1;

/// The most characters a tag key carries. See [`TAG_KEY_MIN_LENGTH`].
const TAG_KEY_MAX_LENGTH: i64 = 128;

/// The expression a tag key has to satisfy, as `TagKey` declares it
/// (`smithy_query(query="shape",shape="TagKey")`).
const TAG_KEY_PATTERN: &str = r"^[\p{L}\p{Z}\p{N}_.:/=+\-@]*$";

/// How many tags one `AwsTagMap` carries, as the shape's own `@length(max: 200)` publishes it
/// — the bound the validating walk in front of every handler already applies, so nothing here
/// counts entries.
pub const MAX_TAGS: usize = 200;

/// How a tag assignment whose KEYS do not all satisfy `TagKey`'s declared constraints is
/// refused, and `None` when every key of `tags` satisfies them.
///
/// `member_path` is the map member as a clause names it, so a clause about a key names the
/// member a clause about a value names.
///
/// ONE clause however many keys are at fault: it names the member and what a key has to
/// satisfy, which is the same sentence for every offending key, so one offending map is one
/// validation error. The clause states NO value — a map has no scalar rendering to quote,
/// which is the half this service's refusals drop for every constraint it reports — and the
/// expression is quoted the way AWS quotes one, without the pair anchoring the whole value.
#[must_use]
pub fn tag_key_refusal(
    member_path: &str,
    tags: &BTreeMap<String, String>,
) -> Option<crate::ops::types::ValidationException> {
    if !tags.keys().any(|key| tag_key_is_outside_its_constraints(key)) {
        return None;
    }
    // AWS quotes a `@pattern` requirement without the pair that anchors a whole-value
    // expression, which is the one rendering a service chooses here
    // (`service_common::validation::unanchored`).
    let quoted_pattern = ::service_common::validation::unanchored(TAG_KEY_PATTERN);
    Some(crate::ops::types::ValidationException {
        message: ::service_common::validation_message::map_key_refusal_quoting(
            member_path,
            None,
            TAG_KEY_MIN_LENGTH,
            TAG_KEY_MAX_LENGTH,
            Some(&quoted_pattern),
        ),
    })
}

/// Whether `key` breaks one of the constraints `TagKey` declares: its `@length` bounds,
/// counted in CHARACTERS the way `@length` counts a string, or its `@pattern`.
///
/// The expression is applied by the one engine every `@pattern` of this tree is applied by
/// (`service_common::unapplied_patterns::modelled_pattern_admits`), so a key is held to it
/// exactly as a member the walk itself reports is.
#[must_use]
fn tag_key_is_outside_its_constraints(key: &str) -> bool {
    let length = i64::try_from(key.chars().count()).unwrap_or(i64::MAX);
    !(TAG_KEY_MIN_LENGTH..=TAG_KEY_MAX_LENGTH).contains(&length)
        || !::service_common::unapplied_patterns::modelled_pattern_admits(TAG_KEY_PATTERN, key)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The clause the refusal carries, built once here so every row asserts the same text.
    fn expected_clause() -> String {
        "1 validation error detected: Value at 'tags' failed to satisfy constraint: Map keys \
         must satisfy constraint: [Member must have length less than or equal to 128, Member \
         must have length greater than or equal to 1, Member must satisfy regular expression \
         pattern: [\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*]"
            .to_string()
    }

    /// RULE: a tag key outside `TagKey`'s declared `@length` or `@pattern` is refused, and one
    /// inside both is not.
    ///
    /// The rows differ along what the constraints generalise over: each published length bound
    /// and one past it, keys of multi-byte characters (which `@length` counts as the characters
    /// they are), and characters inside and outside the declared charset.
    #[test]
    fn a_key_outside_the_declared_constraints_is_refused_and_one_inside_them_is_not() {
        // (case, the key, whether it is refused).
        let rows: Vec<(&str, String, bool)> = vec![
            ("a key at the length minimum", "k".to_string(), false),
            ("a key at the length maximum", "k".repeat(128), false),
            ("a key one past the length maximum", "k".repeat(129), true),
            ("an empty key, one short of the minimum", String::new(), true),
            (
                "a multi-byte key at the maximum, counted in characters",
                "é".repeat(128),
                false,
            ),
            (
                "a multi-byte key one past the maximum",
                "é".repeat(129),
                true,
            ),
            (
                "every character class the charset admits",
                "team:a/b=c+d-e@f.g h_1".to_string(),
                false,
            ),
            ("a key carrying a hash", "team#a".to_string(), true),
            ("a key carrying a comma", "team,a".to_string(), true),
            ("a key carrying a quote", "team\"a".to_string(), true),
            ("a key carrying a backslash", "team\\a".to_string(), true),
        ];

        for (case, key, refused) in rows {
            let tags = BTreeMap::from([(key.clone(), "v".to_string())]);
            let stated = tag_key_refusal(TAGS_MEMBER_PATH, &tags);
            assert_eq!(
                stated.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {stated:?}"
            );
            if let Some(exception) = stated {
                assert_eq!(
                    exception.message,
                    expected_clause(),
                    "case {case:?}: expected the map-keys clause"
                );
            }
        }
    }

    /// RULE: the refusal is ONE clause quoting nothing of the request, whichever of a map's
    /// keys is at fault and however many of them are.
    #[test]
    fn the_refusal_states_one_clause_and_no_value() {
        let overlong = "k".repeat(129);
        let tags = BTreeMap::from([
            ("sim2real".to_string(), "x".to_string()),
            ("team#a".to_string(), "x".to_string()),
            (overlong.clone(), "x".to_string()),
        ]);
        let exception = tag_key_refusal(TAGS_MEMBER_PATH, &tags)
            .expect("two keys outside the declared constraints are refused");
        assert_eq!(
            exception.message,
            expected_clause(),
            "expected one clause over the member, got {:?}",
            exception.message
        );
        for key in tags.keys() {
            assert!(
                !exception.message.contains(key.as_str()),
                "the refusal interpolates nothing of the request, got {:?} for {key:?}",
                exception.message
            );
        }
    }

    /// RULE: a map carrying only well-formed keys is refused nothing, whatever its values
    /// hold — a tag's VALUE is held to `TagValue`'s own constraints by the validating walk,
    /// not here.
    #[test]
    fn a_well_formed_key_set_is_refused_nothing() {
        let tags = BTreeMap::from([
            ("sim2real".to_string(), "x".to_string()),
            ("team:a/b=c+d-e@f.g h".to_string(), String::new()),
            ("é".repeat(128), "v".repeat(256)),
        ]);
        let stated = tag_key_refusal(TAGS_MEMBER_PATH, &tags);
        assert!(
            stated.is_none(),
            "expected no refusal for well-formed keys, got {stated:?}"
        );
    }
}
