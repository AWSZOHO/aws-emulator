// SPDX-License-Identifier: CC0-1.0

//! Which ALIAS NAMES a `KeyId` member can name an alias by, and how a lookup that found
//! none of them is reported.
//!
//! # The rule
//!
//! An alias name is `AliasNameType`: `@length(1, 256)` over `@pattern(^[a-zA-Z0-9:/_-]+$)`
//! (`smithy_query(query="shape",shape="AliasNameType")`). The operations that take an
//! `AliasName` member have that constraint enforced for them at the boundary, so nothing
//! outside it ever reaches their handlers — but a `KeyId` member carries `KeyIdType`,
//! `@length(1, 2048)` with no pattern at all
//! (`smithy_query(query="shape",shape="KeyIdType")`), and `alias/<name>` is one of the
//! forms it accepts. So a `KeyId` can carry an `alias/…` value that is LONGER than any
//! alias name, or written with characters an alias name never carries: such a value names
//! no alias this service could ever have held, exactly as a value in no key-id form names
//! no key it ever issued ([`super::names_a_key_id`]).
//!
//! That is what separates the two refusals a failed `KeyId` lookup answers for an alias
//! identifier: an alias name this endpoint COULD hold is reported as a missing alias, by
//! the alias ARN it would have ([`super::alias_not_found_message`]), while a value that is
//! no alias name at all has no such ARN — there is nothing to build one from — so it is
//! reported as the invalid key identifier it is, echoing the value the request sent
//! ([`super::invalid_key_id_message`]).
//!
//! One concern of [`super`]'s store, in its own file: everything here is reached as
//! `crate::state::…`, because the parent re-exports it.

use super::*;

/// The most characters an alias name carries, from `AliasNameType`'s modelled
/// `@length(1, 256)` — counted over the whole `alias/<name>` value, which is what the
/// member holds.
pub const MAX_ALIAS_NAME_LEN: usize = 256;

/// Whether `alias_name` is a name an alias of this service could be held under: inside
/// `AliasNameType`'s modelled length and written with the characters its modelled pattern
/// admits.
///
/// It judges the FORM alone. Whether such an alias exists is the store's answer, and
/// whether a caller may CREATE one under that name is [`super::validate_alias_name`]'s —
/// the rules that govern the namespace rather than the name's shape.
#[must_use]
pub fn names_an_alias_name(alias_name: &str) -> bool {
    !alias_name.is_empty()
        && alias_name.chars().count() <= MAX_ALIAS_NAME_LEN
        && alias_name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '/' | '_' | '-'))
}

/// How a `KeyId` lookup that resolved to NO alias is reported, for an identifier that
/// named one.
///
/// `requested` is the identifier as the request wrote it, `alias` the `alias/<name>` it
/// names, and `given_as_arn` whether it was written as an alias ARN rather than as a bare
/// alias name — an ARN is reported as given, since the caller already named the resource
/// in full.
#[must_use]
pub fn alias_lookup_refusal(
    region: &str,
    requested: &str,
    alias: &str,
    given_as_arn: bool,
) -> String {
    if !names_an_alias_name(alias) {
        return invalid_key_id_message(requested);
    }
    if given_as_arn {
        return format!("Alias {requested} is not found.");
    }
    alias_not_found_message(region, alias)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The form an alias name takes, over values that differ in LENGTH and in the
    /// characters they are written with — each bound of the modelled length and one past
    /// it included.
    #[test]
    fn an_alias_name_is_the_form_the_model_states() {
        let longest = format!("alias/{}", "a".repeat(MAX_ALIAS_NAME_LEN - "alias/".len()));
        let past = format!("{longest}a");
        // (case, the value, whether it is a name an alias could be held under)
        let cases: Vec<(&str, String, bool)> = vec![
            ("a plain name", "alias/demo".to_string(), true),
            (
                "every character the pattern admits",
                "alias/Aa0:/_-".to_string(),
                true,
            ),
            ("one character, the modelled minimum", "a".to_string(), true),
            ("the modelled maximum", longest, true),
            ("one character past the maximum", past, false),
            ("the empty value, below the minimum", String::new(), false),
            ("a space, which the pattern excludes", "alias/a b".to_string(), false),
            ("a dot, which the pattern excludes", "alias/a.b".to_string(), false),
            ("an accent, which the pattern excludes", "alias/café".to_string(), false),
        ];
        for (case, value, expected) in cases {
            assert_eq!(
                names_an_alias_name(&value),
                expected,
                "case {case:?}: expected {expected} for a {}-character value",
                value.chars().count()
            );
        }
    }

    /// A lookup that found no alias is reported by the alias ARN when the name is one an
    /// alias could be held under, and as an invalid key identifier when it is not.
    #[test]
    fn a_name_no_alias_could_carry_is_reported_as_an_invalid_key_id() {
        let region = "us-west-2";
        let held = "alias/demo";
        assert_eq!(
            alias_lookup_refusal(region, held, held, false),
            format!("Alias {} is not found.", alias_arn(region, held)),
            "case a name an alias could carry: expected the alias ARN"
        );

        let over_long = format!("alias/{}", "edge".repeat(512));
        assert_eq!(
            alias_lookup_refusal(region, &over_long, &over_long, false),
            format!("Invalid keyId '{over_long}'"),
            "case a name past the modelled length: expected the identifier echoed in full"
        );
    }
}
