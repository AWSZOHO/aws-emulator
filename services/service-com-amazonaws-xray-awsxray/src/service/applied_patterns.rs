// SPDX-License-Identifier: CC0-1.0

//! The REQUIREMENT a modelled `@pattern` of this model states where the engine the
//! framework's boundary applies it with reads its text more widely than the
//! validator in front of this service does.
//!
//! ## The rule
//!
//! A member's `@pattern` is a rule about the REQUEST: a value the expression does
//! not admit is refused in the input-validation plane — the constraint envelope
//! naming the member and quoting the expression — before anything the request
//! names is resolved and before any handler is asked. A Smithy `@pattern` is an
//! ECMA-262 regular expression, and there the shorthand class `\w` is the ASCII
//! set `[A-Za-z0-9_]`: a letter of another script is outside it, however much of
//! a letter it is.
//!
//! ## Why a class and not the expression's text
//!
//! The framework's constraint walk compiles a `@pattern` with the `regex` crate,
//! whose `\w` is the UNICODE word set (`pattern_matches` in
//! `vendor/smithy-schema-server/src/constraints.rs`, read-only from here), so a
//! value carrying a non-ASCII letter satisfies an expression whose `\w` had to
//! match it, travels past the boundary and is answered from a state lookup — a
//! different error class, a different body member, and a diagnostic saying the
//! resource is absent where the value could never have named one.
//!
//! So the requirement such an expression states is applied as the class it is — a
//! pass over the value ([`AdmittedValues`]) — through the shared entry point for a
//! requirement a validator applies and a published expression leaves unenforced
//! ([`::service_common::unapplied_patterns::violations_outside_the_applied_class`],
//! driven for every request by [`super::request_layer`]). Nothing about the
//! refusal is this module's: the clause quotes the member's DECLARED expression,
//! and the envelope, the error code and the status stay the framework's.
//!
//! ## Which expressions are here
//!
//! The ones this model writes a shorthand class in, and only those. `PolicyName`
//! (`smithy_query(query="shape",shape="PolicyName")`) is the one such shape —
//! carried by `PutResourcePolicy$PolicyName`, `DeleteResourcePolicy$PolicyName`
//! and the `ResourcePolicy$PolicyName` a read answers — and its `\w` is the only
//! atom of its class that could admit a character outside ASCII: every other atom
//! of it is a literal. Every other expression this model declares names its
//! characters outright (`InsightId`'s UUID form, the sampling rule's ARN prefix),
//! so the engines that compile it read exactly the class the model wrote.

use ::service_common::unapplied_patterns::AdmittedValues;

/// The expression the name of a resource policy declares: one or more characters
/// of the word class, `+`, `=`, `,`, `.`, `@` or `-`.
///
/// Declared by `PolicyName` (`smithy_query(query="shape",shape="PolicyName")`),
/// so one entry covers every member of this model that targets it.
const POLICY_NAME: &str = r"^[\w+=,.@-]+$";

/// The characters [`POLICY_NAME`]'s class admits BESIDE the word class: the
/// literals the model lists inside the same character class.
const POLICY_NAME_LITERALS: &[u8] = b"+=,.@-";

/// Which values the requirement `declared` states admits, or `None` for an
/// expression this service leaves to the engines that compile it.
///
/// Keyed by the expression's own text, so the class answered for a member is the
/// one its model declares and a member whose expression is not among these is
/// untouched.
pub(super) fn applied_class(declared: &str) -> Option<AdmittedValues> {
    match declared {
        POLICY_NAME => Some(is_ascii_word_name),
        _ => None,
    }
}

/// Whether `value` satisfies [`POLICY_NAME`] read as the validator in front of
/// this service reads it: its `\w` the ASCII word set ECMA-262 means by it.
///
/// The expression is anchored at both ends and is one repeated character class,
/// so the class it states is a pass over the value: every character of it is an
/// ASCII letter, an ASCII digit, an underscore, or one of
/// [`POLICY_NAME_LITERALS`], and there is at least one. A multi-byte character is
/// outside the set by that same pass, each of its bytes being no ASCII character
/// at all.
fn is_ascii_word_name(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || POLICY_NAME_LITERALS.contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the class answered for the policy-name expression is that expression
    /// with its `\w` the ASCII word set — so a value is admitted exactly when
    /// every character of it is an ASCII word character or one of the literals
    /// the class lists beside it.
    ///
    /// Rows span the character classes the expression names (letter, digit,
    /// underscore and each literal), the lengths either end of "one or more", and
    /// the ways a value reaches outside ASCII (a letter of another script, an
    /// accented letter, a combining mark, a digit of another script) — each
    /// carried where a character can sit: as the whole value, at the end, and
    /// inside.
    #[test]
    fn the_policy_name_class_admits_ascii_word_characters_alone() {
        let mut rows: Vec<(String, String, bool)> = vec![
            ("a plain name".to_string(), "team-policy".to_string(), true),
            ("one character".to_string(), "p".to_string(), true),
            ("no character at all".to_string(), String::new(), false),
            (
                "every literal the class lists".to_string(),
                "a_b+c=d,e.f@g-h".to_string(),
                true,
            ),
            (
                "digits alone".to_string(),
                "0123456789".to_string(),
                true,
            ),
            (
                "upper and lower case".to_string(),
                "PolicyName".to_string(),
                true,
            ),
            (
                "a character the class does not list".to_string(),
                "team policy".to_string(),
                false,
            ),
            (
                "a character the class does not list, at the end".to_string(),
                "team-policy!".to_string(),
                false,
            ),
        ];
        // Every way of reaching outside ASCII, in every place a character can sit
        // in a value the class would otherwise admit.
        for (name, outside) in [
            ("a letter of another script", '\u{30c8}'),
            ("an accented letter", 'é'),
            ("a combining mark", '\u{0301}'),
            ("a digit of another script", '\u{0661}'),
        ] {
            for (place, value) in [
                ("as the whole value", outside.to_string()),
                ("at the end", format!("team-policy{outside}")),
                ("inside", format!("team{outside}policy")),
            ] {
                rows.push((format!("{name} {place}"), value, false));
            }
        }

        for (case, value, expected) in rows {
            let class = applied_class(POLICY_NAME)
                .unwrap_or_else(|| panic!("case {case:?}: the expression must state a class"));
            let admitted = class(&value);
            assert_eq!(
                admitted, expected,
                "case {case:?}: expected the class to admit {value:?} {expected}, got {admitted}"
            );
        }
    }

    /// RULE: a class is answered for the expressions this model writes a shorthand
    /// class in and for no other, so an expression naming its characters outright
    /// keeps being read by the engines that compile it.
    #[test]
    fn an_expression_naming_its_characters_states_no_class_of_its_own() {
        for declared in [
            // `InsightId`'s UUID form and the sampling rule's ARN prefix: every
            // atom of each names the characters it admits.
            "^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[1-5][0-9a-fA-F]{3}-[89abAB][0-9a-fA-F]{3}-[0-9a-fA-F]{12}$",
            "^arn:",
        ] {
            assert!(
                applied_class(declared).is_none(),
                "expression {declared:?}: expected no class of this service's own"
            );
        }
    }
}
