// SPDX-License-Identifier: CC0-1.0

//! What the TAGGING SERVICE behind this one takes in a tag's key and value.
//!
//! Attaching a tag to a secret is not something this service does by itself: it hands the
//! pairs to the tagging service every AWS service shares, and that service holds them to the
//! tag naming limits the Amazon Web Services General Reference publishes ("Service quotas for
//! Tagging", referenced from `TagResource`'s own documentation in this service's Smithy
//! model) — a key and a value may hold only Unicode letters, digits and separators plus the
//! punctuation [`TAG_PUNCTUATION`] lists. This service's own types say nothing about the text:
//! `TagKeyType` and `TagValueType` declare a length and no pattern at all, so a key or value
//! carrying a character outside that set passes the boundary and is refused HERE.
//!
//! Which of the two tag refusals a caller gets is a question of WHO refused. The namespace AWS
//! keeps for its own tags ([`super::RESERVED_TAG_PREFIX`]) is a rule this service states
//! itself, so a key claiming it is answered as the system tag it names
//! ([`super::system_tag_message`], which quotes the key). Everything else about a tag's text is
//! the tagging service's own judgement, and this service reports the refusal as the one it
//! received — [`DOWNSTREAM_TAGGING_REFUSAL_MESSAGE`], a fixed sentence quoting neither the key
//! nor the value, because the service that refused never told this one which pair it tripped
//! over.
//!
//! The rule is about a tag being ATTACHED. A key or value no attach can store is one no secret
//! holds, so a REMOVAL naming such a key takes nothing off, which is what the removal of an
//! absent key does anyway; what a removal does enforce is the reserved namespace
//! ([`super::reserved_key_refused`]).

use crate::ops::types::Tag;

/// The punctuation a tag key or value may carry beside letters, digits and separators, from
/// the tag naming limits the Amazon Web Services General Reference publishes.
pub const TAG_PUNCTUATION: [char; 8] = ['_', '.', ':', '/', '=', '+', '-', '@'];

/// The sentence a tag the tagging service will not hold is refused with.
///
/// One fixed sentence: it names neither the key nor the value, and nothing of the request
/// varies it. It reads as the report of a refusal that came from somewhere else because that
/// is what it is — the service that holds the tags refused them, and this service passes its
/// answer on.
pub const DOWNSTREAM_TAGGING_REFUSAL_MESSAGE: &str =
    "Request rejected by the downstream tagging service. Please check that you're only using \
     allowed characters.";

/// Whether `character` is one a tag key or value may carry.
///
/// The published set is Unicode letters, digits and separators plus [`TAG_PUNCTUATION`].
/// [`char::is_alphanumeric`] stands for the letters and digits, and a whitespace character
/// that is not a control one stands for the separators: every whitespace character Unicode
/// classes as a separator is non-control, and the whitespace that is not a separator — the
/// tab, the line feed and their kin — is control.
#[must_use]
pub fn is_tag_character(character: char) -> bool {
    character.is_alphanumeric()
        || (character.is_whitespace() && !character.is_control())
        || TAG_PUNCTUATION.contains(&character)
}

/// Whether every character of `text` is one a tag may carry ([`is_tag_character`]).
#[must_use]
pub fn within_tag_character_set(text: &str) -> bool {
    text.chars().all(is_tag_character)
}

/// Whether `key` reaches into the namespace AWS keeps for its own tags, whatever the case it
/// spells the prefix in.
///
/// The namespace is a reservation, so what is taken is the NAME and not one spelling of it: a
/// key differing from [`super::RESERVED_TAG_PREFIX`] only in case claims the same namespace.
#[must_use]
pub fn names_reserved_tag_namespace(key: &str) -> bool {
    let prefix_length = super::RESERVED_TAG_PREFIX.chars().count();
    let opening: String = key.chars().take(prefix_length).collect();
    opening.eq_ignore_ascii_case(super::RESERVED_TAG_PREFIX)
}

/// Whether the tagging service refuses to hold `tags` — in which case the whole attach is
/// refused with [`DOWNSTREAM_TAGGING_REFUSAL_MESSAGE`] and no tag of the list is stored.
///
/// A tag is refused when its key or its value carries a character outside the published set.
/// A tag with no key at all states nothing to attach and is refused on its own, before this.
#[must_use]
pub fn refused_by_tagging_service(tags: &[Tag]) -> bool {
    tags.iter().any(|tag| {
        !within_tag_character_set(tag.key.as_deref().unwrap_or_default())
            || !within_tag_character_set(tag.value.as_deref().unwrap_or_default())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tag carrying `key` and `value`, as a request states one.
    fn tag(key: &str, value: &str) -> Tag {
        Tag {
            key: Some(key.to_string()),
            value: Some(value.to_string()),
        }
    }

    /// RULE: the tagging service holds a key and a value made of letters, digits, separators
    /// and the published punctuation, and refuses every other character, in the key or in the
    /// value alike.
    ///
    /// The rows span what the rule generalises over: WHICH member carries the text, and the
    /// CLASS of character (letters in any script, digits, separators, each published
    /// punctuation mark, and the symbols outside the set).
    #[test]
    fn the_tagging_service_takes_the_published_character_set_only() {
        // `held` is whether an attach of this one tag is served.
        let rows: &[(&str, &str, &str, bool)] = &[
            ("letters and digits", "env9", "prod1", true),
            ("letters outside ASCII", "ключ", "значение", true),
            ("a space inside the key", "cost center", "platform team", true),
            ("every published punctuation mark", "_.:/=+-@", "_.:/=+-@", true),
            ("the empty value", "env", "", true),
            ("a number sign in the key", "bad#key", "v", false),
            ("a number sign in the value", "okkey", "bad#value", false),
            ("a comma in the key", "a,b", "v", false),
            ("a percent sign in the value", "okkey", "100%", false),
            ("an asterisk in the key", "star*key", "v", false),
            ("a tab in the key", "two\tparts", "v", false),
            // The reserved namespace is this service's own refusal, not the tagging
            // service's: its prefix is punctuation the set admits.
            ("the reserved namespace", "aws:x", "v", true),
            ("the reserved namespace in upper case", "AWS:x", "v", true),
        ];
        for (case, key, value, held) in rows {
            let refused = refused_by_tagging_service(&[tag(key, value)]);
            assert_eq!(
                !refused, *held,
                "case {case:?}: expected held={held}, got refused={refused}"
            );
        }
    }

    /// RULE: one tag the tagging service will not hold refuses the whole list, whichever
    /// position it sits in.
    #[test]
    fn one_refused_tag_refuses_the_whole_list() {
        let good = tag("env", "prod");
        let bad = tag("bad#key", "v");
        let rows: &[(&str, Vec<Tag>, bool)] = &[
            ("an empty list", Vec::new(), false),
            ("only admitted tags", vec![good.clone(), tag("team", "x")], false),
            ("the refused tag first", vec![bad.clone(), good.clone()], true),
            ("the refused tag last", vec![good.clone(), bad.clone()], true),
        ];
        for (case, tags, refused) in rows {
            assert_eq!(
                refused_by_tagging_service(tags),
                *refused,
                "case {case:?}: expected refused={refused}, got {:?}",
                refused_by_tagging_service(tags)
            );
        }
    }

    /// RULE: a key claims the reserved namespace whatever the case of the prefix, and a key
    /// that merely contains the prefix claims nothing.
    #[test]
    fn the_reserved_namespace_is_claimed_in_every_spelling() {
        let rows: &[(&str, &str, bool)] = &[
            ("as AWS spells it", "aws:cloudformation:stack-name", true),
            ("upper case", "AWS:Foo", true),
            ("mixed case", "aWs:Foo", true),
            ("the bare prefix", "aws:", true),
            ("the bare prefix in upper case", "AWS:", true),
            ("merely contains the prefix", "not-aws:prefixed", false),
            ("the prefix without its colon", "awsFoo", false),
            ("a client's own key", "env", false),
            ("the empty key", "", false),
        ];
        for (case, key, claims) in rows {
            assert_eq!(
                names_reserved_tag_namespace(key),
                *claims,
                "case {case:?}: expected names_reserved_tag_namespace({key:?}) == {claims}"
            );
        }
    }
}
