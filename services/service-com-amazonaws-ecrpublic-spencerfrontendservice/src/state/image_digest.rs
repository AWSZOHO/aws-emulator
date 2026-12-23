// SPDX-License-Identifier: CC0-1.0

//! The image DIGEST this registry admits, and how it states one it does not.
//!
//! `ImageDigest` is modelled as a plain string with no expression at all
//! (`smithy_query(query="shape", shape="ImageDigest")`), while the service itself admits a
//! digest only in the form a content digest is written in — an algorithm token, a colon and
//! the hex of the digest — and states a digest outside that form by naming the expression
//! that form is written as ([`IMAGE_DIGEST_EXPRESSION`]).
//!
//! So the grammar lives HERE rather than per operation, exactly as the tag grammar does
//! ([`super::image_tag`]): every call handed a digest holds it to the one rule, however the
//! digest arrived — as an entry of an identifier list or as the identifier a single-image
//! call names. The rule is about the DIGEST, not about the operation that carried it, and a
//! value outside it addresses no content this registry could ever hold rather than naming an
//! image this repository happens not to have.
//!
//! WHAT each operation answers with is its own, because the model gives them different
//! channels for it:
//!
//! * `BatchDeleteImage` reports one failure per entry it could not act on, and the model
//!   declares `InvalidImageDigest` among the `ImageFailureCode` values for exactly this, so a
//!   digest outside the grammar is that entry's failure
//!   ([`super::IdentifierProblem::InvalidImageDigest`]) and the rest of the batch is still
//!   carried out;
//! * an operation whose output carries no per-entry failure list (`DescribeImages`,
//!   `SetImageStatus`) can only refuse the request, so it answers the
//!   `InvalidParameterException` every operation of this model declares, with the clause this
//!   module words ([`digest_grammar_message`]).
//!
//! Either way the GRAMMAR is one predicate ([`admits`]), so no operation can admit a digest
//! another refuses.

use crate::ops::types::ImageIdentifier;

/// The expression ECR Public states an image digest has to satisfy.
///
/// The same expression the model gives a LAYER digest
/// (`smithy_query(query="shape", shape="LayerDigest")`: `^[a-zA-Z0-9-_+.]+:[a-fA-F0-9]+$`),
/// because both members carry one content digest: an algorithm token, a colon, and the hex of
/// the digest. [`admits`] is the membership test of exactly this expression, through the one
/// predicate this crate reads that form with ([`super::is_layer_digest_form`]).
pub const IMAGE_DIGEST_EXPRESSION: &str = "[a-zA-Z0-9-_+.]+:[a-fA-F0-9]+";

/// The member an image digest is carried under, and so the member a refusal names wherever
/// the digest arrived: `ImageIdentifier$imageDigest` inside a list of identifiers or on a
/// single identifier.
pub const IMAGE_DIGEST_PARAMETER: &str = "imageDigest";

/// What `BatchDeleteImage` reports beside the `InvalidImageDigest` failure code for an entry
/// whose digest is outside this grammar: AWS's fixed sentence for that failure class, which
/// quotes the expression the digest had to satisfy and nothing from the request.
pub const INVALID_DIGEST_FAILURE_REASON: &str = "Invalid request parameters: image digest \
                                                 should satisfy the regex \
                                                 '[a-zA-Z0-9-_+.]+:[a-fA-F0-9]+'";

/// Whether `digest` is one [`IMAGE_DIGEST_EXPRESSION`] admits.
///
/// An EMPTY digest is admitted by neither — the expression requires a character on each side
/// of the colon — which is why a caller that supplies an empty digest names no digest at all.
#[must_use]
pub fn admits(digest: &str) -> bool {
    super::is_layer_digest_form(digest)
}

/// The requirement ECR Public states for a digest outside that grammar: the expression a
/// digest has to satisfy, worded the way this service's own validation words one — `must …`
/// with no leading `Member`, since it is the service's check and not a modelled constraint.
#[must_use]
pub fn digest_grammar_requirement() -> String {
    format!("must satisfy regular expression '{IMAGE_DIGEST_EXPRESSION}'")
}

/// What this service tells a caller that named a digest outside that grammar: its
/// `Invalid parameter at '<member>' failed to satisfy constraint: '<rule>'` template over the
/// digest member and the expression the digest had to satisfy, with the digest itself never
/// quoted back — as every other clause this service renders.
#[must_use]
pub fn digest_grammar_message() -> String {
    format!(
        "Invalid parameter at '{IMAGE_DIGEST_PARAMETER}' failed to satisfy constraint: '{}'",
        digest_grammar_requirement()
    )
}

/// Why this service will not accept `digest`, or `None` when the grammar admits it.
#[must_use]
pub fn digest_refusal(digest: &str) -> Option<String> {
    (!admits(digest)).then(digest_grammar_message)
}

/// Why this service will not accept the digest `id` carries, or `None` when it names no digest
/// at all (an identifier may name an image by tag alone) or names one the grammar admits.
#[must_use]
pub fn identifier_refusal(id: &ImageIdentifier) -> Option<String> {
    digest_refusal(
        id.image_digest
            .as_deref()
            .filter(|digest| !digest.is_empty())?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The grammar admits exactly the form its expression names, and nothing else.
    ///
    /// The rows differ along the KIND of value a digest can be rather than along one digest's
    /// spelling: each half of the expression at its boundaries (one-character algorithm and
    /// hex, the full `sha256` length, both cases of the hex digits, every character the
    /// algorithm token admits) and, for the refused half, a value missing each half, one whose
    /// hex is not hex, and the empty digest the expression's `+` cannot match.
    #[test]
    fn the_grammar_admits_the_digest_form_its_expression_names() {
        let hex = "4e22".repeat(16);
        let admitted = [
            ("a full sha256 digest", format!("sha256:{hex}")),
            (
                "upper-case hex digits",
                format!("sha256:{}", hex.to_ascii_uppercase()),
            ),
            ("a one-character algorithm and digest", "a:0".to_string()),
            (
                "every character the algorithm token admits",
                "sha-256_v+1.0:abcdef".to_string(),
            ),
            ("another algorithm", "sha512:0123456789abcdef".to_string()),
        ];
        for (case, digest) in admitted {
            assert!(
                admits(&digest),
                "case {case:?}: expected the grammar to admit {digest:?}, it did not"
            );
            assert!(
                digest_refusal(&digest).is_none(),
                "case {case:?}: expected no refusal for {digest:?}, got {:?}",
                digest_refusal(&digest)
            );
        }

        let outside = [
            ("the empty digest", ""),
            ("no colon at all", "sha256"),
            ("no algorithm", ":abcdef"),
            ("no hex", "sha256:"),
            ("hex that is not hex", "sha256:not-a-hex-digest"),
            ("a space in the hex", "sha256:ab cd"),
            ("a slash in the algorithm", "sha/256:abcdef"),
        ];
        for (case, digest) in outside {
            assert!(
                !admits(digest),
                "case {case:?}: expected the grammar to refuse {digest:?}, it admitted it"
            );
            let refusal = digest_refusal(digest);
            assert_eq!(
                refusal.as_deref(),
                Some(digest_grammar_message().as_str()),
                "case {case:?}: expected the grammar clause for {digest:?}, got {refusal:?}"
            );
        }
    }

    /// The failure reason the batch channel reports quotes the very expression the predicate
    /// is the membership test of, so the sentence and the check cannot drift apart.
    #[test]
    fn the_batch_failure_reason_quotes_the_grammars_own_expression() {
        assert!(
            INVALID_DIGEST_FAILURE_REASON.contains(IMAGE_DIGEST_EXPRESSION),
            "expected the failure reason to quote {IMAGE_DIGEST_EXPRESSION:?}, got \
             {INVALID_DIGEST_FAILURE_REASON:?}"
        );
    }

    /// An identifier is judged by the digest it carries, and one that carries none (an image
    /// named by tag alone) is not a digest to judge at all.
    #[test]
    fn an_identifier_is_judged_by_the_digest_it_carries() {
        let rows = [
            ("a well-formed digest", Some("sha256:abcdef"), false),
            ("a malformed digest", Some("sha256:not-a-hex"), true),
            ("an empty digest", Some(""), false),
            ("no digest at all", None, false),
        ];
        for (case, digest, refused) in rows {
            let id = ImageIdentifier {
                image_digest: digest.map(ToString::to_string),
                image_tag: Some("latest".to_string()),
            };
            let refusal = identifier_refusal(&id);
            assert_eq!(
                refusal.is_some(),
                refused,
                "case {case:?}: expected refused = {refused}, got {refusal:?}"
            );
        }
    }
}
