// SPDX-License-Identifier: CC0-1.0

//! The rule an alias NAME satisfies beyond the character class its modelled `@pattern`
//! declares: a name that reads as a NUMBER is refused.
//!
//! # The rule
//!
//! A state machine alias is addressed by a qualified ARN whose qualifier is either the
//! alias's name or a published VERSION number (`…:stateMachine:<name>:<qualifier>`), so a
//! name that reads as a number would name the same resource as a version does. The member's
//! own documentation states it — "to avoid conflict with version ARNs, don't use an integer
//! in the name of the alias"
//! (`smithy_query(query="doc",shape="CreateStateMachineAliasInput",member="name")`) — and
//! the service enforces it: a create whose name reads as a number is refused with the
//! modelled `InvalidName` ("The provided name is not valid",
//! `smithy_query(query="shape",shape="InvalidName")`).
//!
//! The modelled `@pattern` does not cover it. `^(?=.*[a-zA-Z_\-\.])[a-zA-Z0-9_\-\.]+$`
//! requires one character that is not a digit, so a name of DIGITS alone is already outside
//! it ([`super::alias_name_matches_pattern`], whose clause the constraint envelope states);
//! but the characters that satisfy the lookahead include the ones a number is written with
//! beside its digits — a sign, a decimal point, an exponent's `e` — so names like `-1`,
//! `1.5` and `1e3` satisfy the expression and still read as numbers. Those are what this
//! rule refuses, and it is asked of the name AFTER the pattern, because a name outside the
//! character class is refused by the constraint the model declares.
//!
//! What a NUMBER is here is the DECIMAL form a caller writes one in — digits with an
//! optional sign, decimal point and exponent — read through Rust's own parser rather than by
//! a grammar written here, over the characters that form one; a name carrying any other
//! character is not a number however the parser would read it, which is what keeps the
//! words a floating-point parser also accepts (`inf`, `NaN`) names rather than numbers.

/// The characters a DECIMAL number is written with: its digits, the sign, the decimal point
/// and the exponent's marker.
///
/// A name carrying any character outside this set is not a number, whatever a parser that
/// also accepts the spelled-out non-finite values (`inf`, `infinity`, `NaN`) would read it
/// as — those are names, not numbers, and the character screen is what tells them apart.
const NUMERIC_CHARACTERS: [char; 5] = ['.', '-', '+', 'e', 'E'];

/// Whether `name` reads as a NUMBER, and so cannot name an alias (see the module docs).
///
/// Asked of the whole name: a name that is a number only in part (`1-2`, `1.2.3`, `e`) reads
/// as none, and is a name like any other.
#[must_use]
pub fn names_a_number(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|held| held.is_ascii_digit() || NUMERIC_CHARACTERS.contains(&held))
        && name.parse::<f64>().is_ok()
}

/// What the modelled `InvalidName` states about an alias name that reads as a number: the
/// fixed sentence, with the rejected name as the request submitted it.
///
/// RECORDED text. The name is the one variable part — it is the caller's own value, echoed
/// so the caller is told WHICH name was refused — and the rest of the sentence is the same
/// for every such name.
#[must_use]
pub fn numeric_alias_name_message(name: &str) -> String {
    format!("Failed to create alias because the name {name} is numeric.")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a name reads as a number exactly when its whole text is a decimal number — so
    /// the forms a number is written in are refused and everything else is a name.
    ///
    /// The rows span what the rule generalises over: the form the number is written in (a
    /// whole number, a signed one, a fraction, an exponent, a leading or trailing point),
    /// how large it is, and the near-misses — text that is a number only in part, the
    /// spelled-out non-finite values a floating-point parser accepts, and names that merely
    /// carry digits.
    #[test]
    fn a_name_reads_as_a_number_only_when_its_whole_text_is_one() {
        // (case, the name, whether it reads as a number)
        for (case, name, expected) in [
            ("a negative whole number", "-1", true),
            ("a fraction", "1.5", true),
            ("an exponent", "1e3", true),
            ("an upper-case exponent", "2E8", true),
            ("a negative exponent", "1e-3", true),
            ("a signed fraction", "-0.25", true),
            ("a leading point", ".5", true),
            ("a trailing point", "1.", true),
            ("a number past a float's range", "1e999", true),
            ("a long whole number", "1234567890123456789012", true),
            ("digits alone", "123", true),
            // Not numbers: text a parser cannot read as one at all.
            ("a number only in part", "1-2", false),
            ("two decimal points", "1.2.3", false),
            ("an exponent with no digits", "e", false),
            ("a bare point", ".", false),
            ("a bare sign", "-", false),
            // The spelled-out non-finite values a floating-point parser accepts.
            ("the infinite value", "inf", false),
            ("the spelled-out infinite value", "infinity", false),
            ("the not-a-number value", "NaN", false),
            // Names that carry digits, which is what the rule must not refuse.
            ("a name ending in a version-like suffix", "live-1.0", false),
            ("a name opening on digits", "1prod", false),
            ("a name of letters", "PROD", false),
            ("a dotted name", "blue.green", false),
            ("the empty name", "", false),
        ] {
            let reads = names_a_number(name);
            assert_eq!(
                reads, expected,
                "case {case:?}: expected names_a_number({name:?}) to be {expected}, got {reads}"
            );
        }
    }

    /// The refusal states the fixed sentence with the submitted name in it, whichever name
    /// that is.
    #[test]
    fn the_refusal_echoes_the_name_it_refused() {
        for name in ["-1", "1.5", "1e3", ".5"] {
            let stated = numeric_alias_name_message(name);
            let expected = format!("Failed to create alias because the name {name} is numeric.");
            assert_eq!(
                stated, expected,
                "case {name:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
