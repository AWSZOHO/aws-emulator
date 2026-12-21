// SPDX-License-Identifier: CC0-1.0

//! The `Name` the security-configuration plane addresses a configuration by, and the
//! sentences that plane states about one: the width it accepts, how a sentence echoing such a
//! name renders it, and the refusals it words itself.
//!
//! One concern of this service's state, split out of [`super`] and re-exported there, so the
//! three operations that address a configuration by name — the create, the read and the
//! delete — reach one statement of every fact about it.

use super::*;

/// The longest `Name` the security-configuration plane accepts, in Unicode characters.
///
/// RECORDED behavior, and NARROWER than the bound the member's target declares
/// (`smithy_query(query="shape", shape="XmlString")`: `len 0..10280`): a configuration named
/// past this width is refused on every operation of the plane — the create that would store
/// it, and the read and the delete that would resolve it — in the counted constraint envelope
/// naming the member, rather than being stored, read or reported absent. It is a bound on the
/// REQUEST, so it is answered before anything is looked up.
pub const LONGEST_SECURITY_CONFIGURATION_NAME: usize = 256;

/// `name` as a sentence of the security-configuration plane ECHOES it: every control
/// character rendered as its escape sequence rather than as the raw byte.
///
/// RECORDED behavior for the rendering, on the sentence that reports a named configuration as
/// absent ([`unknown_security_configuration`]): a horizontal tab inside the name comes
/// back as the two characters `\` and `t`. The member's own `@pattern` admits exactly three
/// control characters — the tab, the carriage return and the line feed
/// (`smithy_query(query="shape", shape="XmlString")`) — so those three are the ones a name
/// reaching a sentence can carry, and each is rendered by the letter that names it; any other
/// control character is rendered by its code point, so no raw control byte ever reaches the
/// payload and the name as displayed still says which bytes were sent.
///
/// Every other character — including the backslash itself — is echoed exactly as sent: the
/// rule is about control characters, which a strict consumer of the payload may reject.
pub fn with_control_characters_escaped(name: &str) -> String {
    let mut escaped = String::with_capacity(name.len());
    for character in name.chars() {
        match character {
            '\t' => escaped.push_str("\\t"),
            '\r' => escaped.push_str("\\r"),
            '\n' => escaped.push_str("\\n"),
            control if control.is_control() => {
                escaped.push_str(&format!("\\u{:04x}", control as u32));
            }
            plain => escaped.push(plain),
        }
    }
    escaped
}

/// How the security-configuration surface words a `Name` the account holds no
/// configuration under: Amazon EMR's own sentence for that refusal, which quotes the name
/// the request sent with DOUBLE quotes.
///
/// Recorded behavior for the text, shared by `DescribeSecurityConfiguration` and
/// `DeleteSecurityConfiguration`: one template in one place, so the two operations cannot
/// come to word the same refusal differently. The class is an ABSENT resource, so the
/// refusal is built through [`resource_not_found`] and carries that discriminator.
///
/// The name is echoed as a sentence of this plane echoes one — every control character as
/// its escape sequence ([`with_control_characters_escaped`]) — so no raw control byte
/// reaches the payload and the name as displayed round-trips to the one that was sent.
pub fn unknown_security_configuration(name: &str) -> InvalidRequestException {
    resource_not_found(format!(
        "Security configuration with name \"{}\" does not exist.",
        with_control_characters_escaped(name)
    ))
}

/// How `CreateSecurityConfiguration` words a `Name` the account already holds a
/// configuration under: Amazon EMR's own sentence for that refusal, which names the
/// SHAPE (`SecurityConfiguration`) and single-quotes the name the request sent.
///
/// Recorded behavior for the text. The class is a conflict rather than an absent
/// resource, so the refusal carries no discriminator — Amazon EMR publishes none for it.
pub fn security_configuration_exists_message(name: &str) -> String {
    format!("SecurityConfiguration with name '{name}' already exists.")
}

/// The prefix Amazon EMR states every DOCUMENT-level rejection of a security
/// configuration with: the clause saying what is wrong with the document follows it.
///
/// Recorded behavior for the text, on the malformed-document class and on a field whose
/// value is outside the set the document schema defines. It is the one part of those
/// sentences a caller groups the whole class by, so the clause is never stated without
/// it ([`invalid_security_configuration_message`]).
pub const INVALID_SECURITY_CONFIGURATION_PREFIX: &str = "Invalid security configuration; ";

/// How `CreateSecurityConfiguration` refuses a `SecurityConfiguration` document that is
/// not JSON: Amazon EMR's own CONSTANT clause for that refusal.
///
/// Recorded behavior for the text. It is constant by design — it names neither the
/// parser, nor the position it stopped at, nor anything the document carried — so a
/// caller matching it recognises every malformed document the same way.
pub const MALFORMED_SECURITY_CONFIGURATION_CLAUSE: &str = "Malformed Json string.";

/// `clause` as Amazon EMR states a document-level rejection of a security configuration:
/// the prefix that groups the class ([`INVALID_SECURITY_CONFIGURATION_PREFIX`]), then the
/// clause saying what is wrong with the document.
pub fn invalid_security_configuration_message(clause: &str) -> String {
    format!("{INVALID_SECURITY_CONFIGURATION_PREFIX}{clause}")
}

/// The refusal `CreateSecurityConfiguration` answers a document it will not store with:
/// the sentence for what is wrong with the document, under the discriminator Amazon EMR
/// publishes for an unusable security configuration
/// ([`error_code::INVALID_SECURITY_CONFIGURATION`]).
///
/// The code is paired with the wording HERE, in the one place a document refusal is
/// built, so no branch of the document validation can answer the class without its code.
pub fn invalid_security_configuration(message: String) -> InvalidRequestException {
    InvalidRequestException {
        error_code: Some(error_code::INVALID_SECURITY_CONFIGURATION.to_string()),
        message: Some(message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a control character is rendered as its escape sequence and every other
    /// character is echoed as sent.
    ///
    /// The rows span the three control characters the member's `@pattern` admits, each alone
    /// and inside a name, another control character, a name carrying none, and the characters
    /// a rendering could wrongly touch — a backslash, a quote and a character outside ASCII.
    #[test]
    fn only_a_control_character_is_rendered_as_an_escape_sequence() {
        // (case, the name as sent, the name as a sentence echoes it)
        let rows: [(&str, &str, &str); 10] = [
            ("a name carrying no control character", "plain-name", "plain-name"),
            ("a tab inside the name", "probe\tname", "probe\\tname"),
            ("a tab alone", "\t", "\\t"),
            ("a carriage return inside the name", "probe\rname", "probe\\rname"),
            ("a line feed inside the name", "probe\nname", "probe\\nname"),
            ("every admitted control character at once", "\t\r\n", "\\t\\r\\n"),
            ("a control character outside the three", "probe\u{1}name", "probe\\u0001name"),
            ("a backslash, which is no control character", "probe\\name", "probe\\name"),
            ("a quote, which is no control character", "probe\"name", "probe\"name"),
            ("a character outside ASCII", "конфигурация", "конфигурация"),
        ];

        for (case, sent, expected) in rows {
            let actual = with_control_characters_escaped(sent);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The sentence that reports a configuration as absent echoes the name through that one
    /// rendering, so no raw control byte reaches the payload.
    #[test]
    fn the_absent_sentence_echoes_the_name_through_that_rendering() {
        for name in ["plain-name", "probe\tname", "probe\r\nname"] {
            let said = unknown_security_configuration(name)
                .message
                .unwrap_or_default();
            assert_eq!(
                said,
                format!(
                    "Security configuration with name \"{}\" does not exist.",
                    with_control_characters_escaped(name)
                ),
                "case {name:?}: unexpected sentence, got {said:?}"
            );
            assert!(
                !said.chars().any(char::is_control),
                "case {name:?}: no raw control character may reach the sentence, got {said:?}"
            );
        }
    }

    /// The width the plane accepts is the one its refusals state, and it is narrower than the
    /// member's modelled bound.
    #[test]
    fn the_accepted_name_width_is_narrower_than_the_modelled_bound() {
        assert_eq!(
            LONGEST_SECURITY_CONFIGURATION_NAME, 256,
            "the plane accepts a name of at most 256 characters, got \
             {LONGEST_SECURITY_CONFIGURATION_NAME}"
        );
    }
}
