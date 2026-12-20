// SPDX-License-Identifier: CC0-1.0

//! The ALPHABET a tag VALUE may be drawn from, judged wherever a call submits one.
//!
//! `TagMap`'s value targets `TagValue`, `@length` 0..256 with
//! `@pattern "^[\s\w+-=\.:/@]*$"` (`smithy_query(query="shape", shape="TagMap,TagValue")`),
//! and AppSync states the alphabet that expression stands for as one sentence of its own:
//! letters, numbers, spaces and `_ . : / = + - @` ([`super::INVALID_TAG_VALUE_MESSAGE`]) —
//! the same sentence a tag KEY outside its own alphabet takes, because it is one rule about
//! what a tag may hold however the offending text reached the service.
//!
//! The expression is not that alphabet read character by character: its `+-=` run is a regex
//! RANGE — `+` through `=`, which also covers `,`, `;` and `<` — so a value carrying one of
//! those three satisfies the expression while standing outside the set the service admits. A
//! walk that reads the pattern alone therefore admits values AppSync refuses, and the
//! judgement below is over the ALPHABET the service states rather than over the expression's
//! incidental span.
//!
//! The value's `@length` is not re-read here: the request boundary walks a map's VALUES and
//! reports a value outside those bounds at the member AppSync names the added tags by
//! ([`super::added_tags_value_report`]), so a value past the ceiling never reaches this
//! judgement. What the boundary cannot serve is the alphabet, for the reason above.
//!
//! Shared by every operation that submits a tag value — the creates that carry a `TagMap`
//! beside the resource they mint ([`super::added_tags_refusal`]) and the tagging surface's
//! own write — so one unusable value is refused one way whichever call carried it.

/// The characters a tag may hold beside letters, numbers and whitespace.
///
/// The set AppSync names in the sentence it refuses an out-of-alphabet tag with
/// ([`super::INVALID_TAG_VALUE_MESSAGE`]), which is what `TagValue`'s expression stands for
/// once its `+-=` range is read as the three marks the service names rather than as the span
/// between their code points.
const TAG_PUNCTUATION: [char; 8] = ['_', '.', ':', '/', '=', '+', '-', '@'];

/// Whether `character` is one a tag may hold: a letter or a number, whitespace, or one of
/// [`TAG_PUNCTUATION`].
///
/// Letters and numbers are taken as the whole classes they are rather than as their ASCII
/// halves, which is how the expression's own `\w` and `\s` read them: a value spelled in
/// another script is a value AppSync admits.
fn is_tag_character(character: char) -> bool {
    character.is_alphanumeric()
        || character.is_whitespace()
        || TAG_PUNCTUATION.contains(&character)
}

/// Whether every character of `candidate` is one a tag VALUE may hold ([`is_tag_character`]).
///
/// The empty value is one: `TagValue`'s declared minimum length is 0, so a tag may carry it,
/// and it holds no character to refuse.
pub fn is_tag_value(candidate: &str) -> bool {
    candidate.chars().all(is_tag_character)
}

/// Why `value` is not a value a tag may carry, as the text a `BadRequestException` (HTTP
/// 400) states it with, or `None` when it is one.
///
/// One ground and one sentence: the alphabet, stated as the characters a tag may hold and
/// nothing of the request, so the rejected value is not echoed.
pub fn tag_value_refusal(value: &str) -> Option<String> {
    (!is_tag_value(value)).then(|| super::INVALID_TAG_VALUE_MESSAGE.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a value carrying a character outside the alphabet the service states is refused
    /// with that sentence, whatever the character is and wherever in the value it sits.
    ///
    /// The rows span what the rule generalises over: the three marks the declared
    /// expression's `+-=` range admits by accident (`,`, `;`, `<`), marks outside the range
    /// as well, a symbol outside every letter class, and the position of the offending
    /// character in the value.
    #[test]
    fn a_value_outside_the_alphabet_states_the_tag_grammar() {
        let rows: &[(&str, &str)] = &[
            ("a semicolon after a legal prefix", "team;a"),
            ("a comma between two legal runs", "team,a"),
            ("an opening angle bracket", "team<a"),
            ("a closing angle bracket", "team>a"),
            ("a semicolon alone", ";"),
            ("a semicolon at the end", "orders;"),
            ("a comma at the start", ",orders"),
            ("an asterisk", "beta*"),
            ("an exclamation mark", "beta!"),
            ("a percent sign", "100%"),
            ("an emoji", "val-🎉-beta"),
        ];
        for (case, value) in rows {
            let refusal = tag_value_refusal(value);
            assert_eq!(
                refusal.as_deref(),
                Some(crate::state::INVALID_TAG_VALUE_MESSAGE),
                "case {case:?} ({value:?}): expected the tag grammar, got {refusal:?}"
            );
        }
    }

    /// RULE's other half: a value drawn from the alphabet is nothing to refuse — the empty
    /// value the declared minimum admits included.
    #[test]
    fn a_value_inside_the_alphabet_is_not_refused() {
        let rows: &[(&str, &str)] = &[
            ("the empty value", ""),
            ("every mark the sentence names", "Letters09 _.:/=+-@"),
            ("a value of letters alone", "orders"),
            ("a value of digits alone", "20261216"),
            ("a hyphenated value", "team-a"),
            ("a value spelled in another script", "café"),
            ("a value carrying a tab", "a\tb"),
        ];
        for (case, value) in rows {
            let refusal = tag_value_refusal(value);
            assert!(
                refusal.is_none(),
                "case {case:?} ({value:?}): expected no refusal, got {refusal:?}"
            );
        }
    }
}
