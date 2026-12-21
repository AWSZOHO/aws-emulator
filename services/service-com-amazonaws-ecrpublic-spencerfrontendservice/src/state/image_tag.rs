// SPDX-License-Identifier: CC0-1.0

//! The image TAG this registry admits, and how it states one it does not.
//!
//! `ImageTag` is modelled with a `@length(1..300)` and NO expression
//! (`smithy_query(query="shape", shape="ImageTag")`), while the service itself admits a tag
//! only from the character set an ECR image tag is composed of — upper- and lower-case
//! letters, digits, and the separators `-`, `_` and `.` — and states a tag outside that set
//! by naming the expression the set is written as, not by naming a modelled length bound
//! the tag may well be inside.
//!
//! So the grammar lives HERE rather than per operation: every call that is handed a tag holds
//! it to the one rule, and the rule is stated once however the tag arrived — as an entry of an
//! identifier list, as the identifier a single-image call names, or as the tag a push applies.
//! The rule is about the tag, not about the operation that carried it.
//!
//! WHAT each operation answers with is its own, because the model gives them different
//! channels for it:
//!
//! * an operation whose output carries no per-entry failure list (`DescribeImages`,
//!   `DescribeEntitledImages`, `SetImageStatus`, `PutImage`) can only refuse the request, so
//!   it answers the `InvalidParameterException` every operation of this model declares, with
//!   the clause this module words ([`tag_grammar_message`]);
//! * `BatchDeleteImage` reports one failure per entry it could not act on, and the model
//!   declares `InvalidImageTag` among the `ImageFailureCode` values for exactly this, so a
//!   tag outside the grammar is that entry's failure
//!   (`crate::state::IdentifierProblem::InvalidImageTag`) and the rest of the batch is still
//!   carried out — the same channel, and the same pass, as the sibling problem a request
//!   states about an identifier (`MissingDigestAndTag`).
//!
//! Either way the GRAMMAR is one predicate ([`admits`]) and the expression it is written as is
//! one constant, so no operation can admit a tag another refuses.

use crate::ops::types::ImageIdentifier;

/// The expression ECR Public states an image tag has to satisfy.
///
/// The character set an image tag is composed of, written as the expression a refusal
/// quotes. [`admits`] is the membership test of exactly this set, so the sentence and the
/// check are two spellings of one rule: a character class IS a set, and that predicate is
/// the set.
pub const IMAGE_TAG_EXPRESSION: &str = "[a-zA-Z0-9-_.]+";

/// The member an image tag is carried under, and so the member a refusal names wherever the
/// tag arrived: `ImageIdentifier$imageTag` inside a list of identifiers or on a single
/// identifier, and `PutImageRequest$imageTag` on a push.
///
/// The parameter a caller fixes is the TAG, so this validation states this member however
/// deeply the request nested the value.
pub const IMAGE_TAG_PARAMETER: &str = "imageTag";

/// Whether `tag` is one [`IMAGE_TAG_EXPRESSION`] admits: one character or more, each of them
/// a letter, a digit or one of the three separators.
///
/// An EMPTY tag is admitted by neither — the expression requires a character — which is why
/// a tag the model's own `@length` floor already refuses is still stated as this grammar.
#[must_use]
pub fn admits(tag: &str) -> bool {
    !tag.is_empty()
        && tag.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
        })
}

/// The requirement ECR Public states for a tag outside that grammar: the expression a tag
/// has to satisfy, worded the way this service's own validation words one — `must …` with no
/// leading `Member`, since it is the service's check and not a modelled constraint.
#[must_use]
pub fn tag_grammar_requirement() -> String {
    format!("must satisfy regular expression '{IMAGE_TAG_EXPRESSION}'")
}

/// What this service tells a caller that named a tag outside that grammar: its
/// `Invalid parameter at '<member>' failed to satisfy constraint: '<rule>'` template over
/// the tag member and the expression the tag had to satisfy, with the tag itself never
/// quoted back — as every other clause this service renders.
///
/// THE ONE place this clause is written: the operations that hold a tag to the grammar state
/// it from here, and the refusal seam that restates a tag the framework's own walk reported
/// (`crate::service`) renders the same requirement into the same template, so the two cannot
/// word one rule two ways.
#[must_use]
pub fn tag_grammar_message() -> String {
    format!(
        "Invalid parameter at '{IMAGE_TAG_PARAMETER}' failed to satisfy constraint: '{}'",
        tag_grammar_requirement()
    )
}

/// Why this service will not accept `tag`, or `None` when the grammar admits it.
#[must_use]
pub fn tag_refusal(tag: &str) -> Option<String> {
    (!admits(tag)).then(tag_grammar_message)
}

/// Why this service will not accept the tag `id` carries, or `None` when it names no tag at
/// all (an identifier may name an image by digest alone) or names one the grammar admits.
#[must_use]
pub fn identifier_refusal(id: &ImageIdentifier) -> Option<String> {
    tag_refusal(id.image_tag.as_deref()?)
}

/// The grammar requirement for a tag the FRAMEWORK's own validating walk already refused for
/// a modelled constraint, having submitted `submitted` — and `None` when the grammar is not
/// what refused that tag, so the modelled constraint keeps its own clause.
///
/// The walk holds a tag to the model's `@length` alone, so the two tags it refuses are the
/// EMPTY one and one past the modelled ceiling. The empty tag is outside this grammar as
/// well, and the service's own check is what refused it; a long tag the grammar admits broke
/// the modelled ceiling and nothing else, so that constraint states it.
///
/// A value the walk ELIDED is not the tag to judge: only a prefix of it is in hand, so the
/// characters the rest holds are unknown and the modelled bound the walk reported is the one
/// thing known to be broken. Telling an elision from a value that merely ends in those
/// characters is the shared reading of that marker
/// (`service_common::validation::named_byte_count`), so this and every other service agree
/// about which is which.
#[must_use]
pub fn stated_grammar_requirement(submitted: Option<&str>) -> Option<String> {
    let submitted = submitted
        .filter(|value| ::service_common::validation::named_byte_count(value).is_none())?;
    (!admits(submitted)).then(tag_grammar_requirement)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The grammar admits exactly the set its expression names, and nothing else.
    ///
    /// The rows differ along the KIND of character a tag is built from rather than along one
    /// tag's spelling: each class boundary of `[a-zA-Z0-9-_.]` (the letters at both ends of
    /// each run, the digits, the three separators), and for the refused half one character
    /// outside each run — punctuation, whitespace, a path separator, a non-ASCII letter — plus
    /// the empty tag the expression's `+` cannot match.
    #[test]
    fn the_grammar_admits_the_character_set_its_expression_names() {
        let admitted = [
            ("the first and last lower-case letters", "az"),
            ("the first and last upper-case letters", "AZ"),
            ("the first and last digits", "09"),
            ("a hyphen separator", "v1-0"),
            ("an underscore separator", "v1_0"),
            ("a dot separator", "1.2.3"),
            ("every separator at once", "Release-2.0_rc1"),
            ("a tag of one character", "v"),
            ("a tag of separators alone", "-_."),
        ];
        for (case, tag) in admitted {
            assert!(
                admits(tag),
                "case {case:?}: expected the grammar to admit {tag:?}, it did not"
            );
            assert!(
                tag_refusal(tag).is_none(),
                "case {case:?}: expected no refusal for {tag:?}, got {:?}",
                tag_refusal(tag)
            );
        }

        let outside = [
            ("the empty tag", ""),
            ("a space", "two words"),
            ("a colon", "repo:tag"),
            ("a slash", "team/app"),
            ("a plus", "1.0+build"),
            ("an at sign", "sha256@digest"),
            ("a non-ASCII letter", "versión"),
            ("a tab", "v1\t"),
        ];
        for (case, tag) in outside {
            assert!(
                !admits(tag),
                "case {case:?}: expected the grammar to refuse {tag:?}, it admitted it"
            );
            let refusal = tag_refusal(tag);
            assert_eq!(
                refusal.as_deref(),
                Some(tag_grammar_message().as_str()),
                "case {case:?}: expected the grammar clause for {tag:?}, got {refusal:?}"
            );
        }
    }

    /// A tag the framework refused for a modelled bound is restated as the grammar only when
    /// the tag in hand is outside it: an over-long tag the grammar admits keeps the modelled
    /// clause the walk reported, and so does one the walk elided.
    #[test]
    fn only_a_tag_outside_the_grammar_is_restated_as_the_grammar() {
        let long_but_admitted = "t".repeat(301);
        let elided_value = format!("{}... [4000 bytes]", "t".repeat(256));
        // (case, the value the walk carried, whether the grammar is what refused it)
        let rows: [(&str, Option<&str>, bool); 5] = [
            ("the empty tag", Some(""), true),
            ("a tag with a space", Some("two words"), true),
            (
                "an over-long tag the grammar admits",
                Some(long_but_admitted.as_str()),
                false,
            ),
            ("a tag the walk elided", Some(elided_value.as_str()), false),
            ("a tag with no value at all", None, false),
        ];
        for (case, submitted, states_grammar) in rows {
            let stated = stated_grammar_requirement(submitted);
            assert_eq!(
                stated.is_some(),
                states_grammar,
                "case {case:?}: expected the grammar to be stated = {states_grammar}, got \
                 {stated:?}"
            );
        }
    }
}
