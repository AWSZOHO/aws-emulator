// SPDX-License-Identifier: CC0-1.0

//! What a reading of the AUDIO says BEFORE this service formats it.
//!
//! A reading of speech is reported in TWO forms: the formatted one, which is the
//! transcript as this service writes it, and the unformatted one, which is the
//! same reading as the speaker said it. The two differ exactly where the
//! formatting applies — a quantity a speaker says in words is WRITTEN in digits
//! — so the unformatted form of a reading is that reading read back as words,
//! and a reading that carries no number at all reads the same in both forms.
//!
//! The reading rule is the one the SYNTHESISER applies to the same text
//! ([`service_com_amazonaws_polly_parrot_v1::ops::synthesize_speech::plan`]), and
//! that synthesiser is the acoustic model the recogniser of [`super::recognition`]
//! speaks a locale's vocabulary through: the words reported here are therefore the
//! words the audio of the turn was actually aligned against, rather than a second
//! rule's account of how the same transcript is said.
//!
//! A TYPED turn has no such form. Nothing was transcribed and nothing was
//! formatted, so there is no reading before the formatting to report, and the
//! caller of this module ([`crate::state::code_hook`]) reports none for it.

use service_com_amazonaws_polly_parrot_v1::ops::synthesize_speech::plan;

/// `transcript` as it was SAID: every written number read as the words it is
/// spoken with, and every other character of it as written.
pub fn as_spoken(transcript: &str) -> String {
    let mut spoken = String::with_capacity(transcript.len());
    for part in plan::number_words(transcript) {
        // A number is read as WORDS, so it is separated from the text around it
        // even where the digits were written hard against it: the two are said
        // as two words, not run together into one.
        if spoken.ends_with(char::is_alphanumeric) && part.starts_with(char::is_alphanumeric) {
            spoken.push(' ');
        }
        spoken.push_str(&part);
    }
    spoken
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the unformatted form of a reading is that reading as it is SAID —
    /// each written number read as the words it is spoken with, everything else
    /// as written — so it is the same text wherever the formatting had nothing
    /// to apply to.
    ///
    /// The rows span what the rule generalises over: a reading with no number at
    /// all, a one-digit number, a two-digit one, one past a hundred, a decimal,
    /// digits written hard against a word, a number inside punctuation, several
    /// numbers in one reading, and nothing said at all.
    #[test]
    fn a_reading_is_reported_as_the_words_it_is_said_with() {
        // (the reading as it is written, the words it is said with)
        let rows: Vec<(&str, &str)> = vec![
            ("i would like a strawberry shake", "i would like a strawberry shake"),
            ("order 2 shakes", "order two shakes"),
            ("i want 25 cups", "i want twenty five cups"),
            ("deliver 142 boxes", "deliver one hundred forty two boxes"),
            ("3.5 kilos", "three point five kilos"),
            ("level3", "level three"),
            ("zone 7, please", "zone seven, please"),
            ("send 2 to 11", "send two to eleven"),
            ("", ""),
        ];

        for (written, said) in rows {
            let actual = as_spoken(written);
            assert_eq!(
                actual, said,
                "case {written:?}: expected the reading to be said as {said:?}, got {actual:?}"
            );
        }
    }

    /// RULE as an INVARIANT, over a sweep of magnitudes: whatever number a
    /// reading was written with, the form it is said in carries no digit at all
    /// and leaves the words around that number exactly as they were written —
    /// which is what a hook reading the unformatted utterance relies on.
    #[test]
    fn a_said_reading_spells_every_number_and_keeps_the_words_around_it() {
        for value in [0u64, 1, 9, 10, 19, 20, 42, 99, 100, 101, 999, 1000, 20_250] {
            let written = format!("take {value} away");
            let actual = as_spoken(&written);
            assert!(
                !actual.chars().any(|ch| ch.is_ascii_digit()),
                "case {written:?}: a said reading carries no digits, got {actual:?}"
            );
            assert!(
                actual.starts_with("take ") && actual.ends_with(" away"),
                "case {written:?}: the words around the number are said as written, \
                 got {actual:?}"
            );
            let said = actual
                .trim_start_matches("take ")
                .trim_end_matches(" away")
                .to_string();
            assert!(
                !said.is_empty() && said.split(' ').all(|word| !word.is_empty()),
                "case {written:?}: the number itself is said as words, got {said:?}"
            );
        }
    }
}
