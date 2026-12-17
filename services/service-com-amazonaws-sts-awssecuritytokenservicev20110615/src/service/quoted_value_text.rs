// SPDX-License-Identifier: CC0-1.0

//! The TEXT a constraint clause quotes a value as.
//!
//! # The rule
//!
//! A constraint refusal is the one place the service reports the offending input back, and
//! the value between the quotes is the caller's own — `Value '<value>' at '<member path>'
//! failed to satisfy constraint: <requirement>`. A value can carry a character that is not
//! text: a C0 or C1 control character has no rendering at all, so a message quoting it
//! verbatim is a sentence a client cannot display, log or compare. AWS quotes such a
//! character as `U+FFFD`, the Unicode replacement character — the substitute Unicode defines
//! for "an incoming character whose value is unknown or unrepresentable"
//! (<https://www.unicode.org/charts/PDF/UFFF0.pdf>) — so the clause stays renderable text and
//! still shows WHERE in the value the offending character sits.
//!
//! The tab, the line feed and the carriage return are text wherever they appear — the
//! character classes this service's own members are declared over name all three
//! (`scopedSessionDescriptionType`, `sessionPolicyDocumentType`) — so they are quoted as
//! themselves; every other control character is not.
//!
//! # Where it applies
//!
//! To the value half of EVERY clause this service states, whichever constraint it is about
//! and whichever member it names: the rule is about what a message can carry, not about one
//! member's pattern. It is asked once, where both of this service's refusal paths meet
//! ([`super::list_element_clauses::stated`]), so the per-operation wrapper that restores the
//! submitted bytes and the centralized refusal seam cannot quote one value two ways. The
//! clause, its member path, the envelope and every requirement sentence stay the shared
//! renderer's ([`::service_common::validation_message`]); this module decides one thing only:
//! which characters the quoted value is written with.
//!
//! Part of the rule is already enforced downstream for ONE of the serializations this service
//! answers in: the core's XML serializer rewrites every character the XML 1.0 `Char`
//! production cannot carry as `U+FFFD` while writing a text node
//! (`vendor/smithy-schema-server/src/xml.rs`), which covers the C0 controls other than the
//! tab, the line feed and the carriage return. What is decided HERE is the rest — the delete
//! character and the C1 range, which that production admits — and it is decided for the
//! message rather than for one serialization, so the same clause reads the same way on the
//! JSON answer this service also serves (`super::negotiated_json`), where no such serializer
//! runs. The two are therefore one rule applied once, not two independent decisions.

/// What a character with no rendering is quoted as.
const UNRENDERABLE: char = '\u{FFFD}';

/// `quoted` as a clause may state it: every character that is not text replaced by
/// [`UNRENDERABLE`], and the value itself where it is all text.
pub(crate) fn renderable(quoted: String) -> String {
    if quoted.chars().all(renders_as_itself) {
        return quoted;
    }
    quoted
        .chars()
        .map(|character| {
            if renders_as_itself(character) {
                character
            } else {
                UNRENDERABLE
            }
        })
        .collect()
}

/// Whether `character` is quoted as itself: anything that is not a control character, plus
/// the three whitespace controls that are text.
fn renders_as_itself(character: char) -> bool {
    matches!(character, '\t' | '\n' | '\r') || !character.is_control()
}

#[cfg(test)]
mod tests {
    use super::renderable;

    /// RULE: a clause quotes the value the request carried with every character that has no
    /// rendering stated as `U+FFFD`, and every character that is text stated as itself.
    ///
    /// The rows span what the rule generalises over: which character class the value is
    /// written in (ASCII text, the Latin-1 printables, text outside the Basic Multilingual
    /// Plane), each published bound of the control ranges and one character past it, the three
    /// whitespace controls the rule exempts, where in the value the character sits, and how
    /// many of them there are.
    #[test]
    fn a_quoted_value_states_every_character_that_is_not_text_as_the_replacement_character() {
        // The control ranges are Unicode's own: C0 is `U+0000`..=`U+001F`, `U+007F` is the
        // delete character and C1 is `U+0080`..=`U+009F` (<https://www.unicode.org/charts/PDF/U0000.pdf>,
        // <https://www.unicode.org/charts/PDF/U0080.pdf>).
        //
        // (case, the value as submitted, the text a clause quotes it as)
        let rows: [(&str, &str, &str); 14] = [
            ("plain ASCII text", "nightly-export", "nightly-export"),
            (
                "the Latin-1 printables, which are text",
                "n\u{A1}ghtl\u{FF}",
                "n\u{A1}ghtl\u{FF}",
            ),
            (
                "the first character above the delete character's range",
                "night\u{A0}export",
                "night\u{A0}export",
            ),
            (
                "text outside the Basic Multilingual Plane",
                "night\u{20000}export",
                "night\u{20000}export",
            ),
            ("the delete character", "nightly\u{7F}export", "nightly\u{FFFD}export"),
            (
                "the bottom of the C0 range",
                "nightly\u{0}export",
                "nightly\u{FFFD}export",
            ),
            (
                "the top of the C0 range",
                "nightly\u{1F}export",
                "nightly\u{FFFD}export",
            ),
            (
                "the bottom of the C1 range",
                "nightly\u{80}export",
                "nightly\u{FFFD}export",
            ),
            (
                "the top of the C1 range",
                "nightly\u{9F}export",
                "nightly\u{FFFD}export",
            ),
            (
                "the three whitespace controls, which are text",
                "night\tly\nex\rport",
                "night\tly\nex\rport",
            ),
            (
                "one at the head of the value",
                "\u{7F}nightly",
                "\u{FFFD}nightly",
            ),
            (
                "one at the tail of the value",
                "nightly\u{7F}",
                "nightly\u{FFFD}",
            ),
            (
                "several of them, each from a different range",
                "a\u{1}b\u{7F}c\u{9F}d",
                "a\u{FFFD}b\u{FFFD}c\u{FFFD}d",
            ),
            ("an empty value", "", ""),
        ];
        for (case, submitted, expected) in rows {
            let quoted = renderable(submitted.to_string());
            assert_eq!(
                quoted, expected,
                "case {case:?}: expected the clause to quote {expected:?}, got {quoted:?}"
            );
        }
    }
}
