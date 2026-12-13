// SPDX-License-Identifier: CC0-1.0

//! What an S3 Access Grants request may CARRY, and the one refusal this surface
//! answers input outside it with.
//!
//! Every S3 Access Grants operation of this service declares no modelled error at
//! all (`smithy_query(query="operation",
//! operation="CreateAccessGrant,ListCallerAccessGrants,GetDataAccess")`: `errors`
//! is empty on each), so the answer to a request this surface will not carry out
//! is recorded behaviour rather than a modelled shape: the wire `<Code>`
//! [`INPUT_INVALID_CODE`] at [`INPUT_INVALID_STATUS`] with the fixed sentence
//! [`INPUT_INVALID_MESSAGE`]. The sentence names the CLASS and echoes nothing the
//! request carried, so a client reads one answer for every value this surface
//! will not take, whatever the value was.
//!
//! Two rules are read through it, both stated by the model:
//!
//! * **An S3 path this surface takes is an S3 URI.**
//!   `ListCallerAccessGrantsRequest$GrantScope` states it outright ("The S3 path
//!   of the data that you would like to access. Must start with `s3://`"), and
//!   `CreateAccessGrantsLocationRequest$LocationScope` states the same forms ("the
//!   default S3 location `s3://`, the S3 path to a bucket `s3://<bucket>`, or the
//!   S3 path to a bucket and prefix `s3://<bucket>/<prefix>`"), as does
//!   `GetDataAccessRequest$Target` ("The S3 URI path of the data…"). The members
//!   all target `S3Prefix`, whose own `@pattern` is `^.+$` — it bounds the LENGTH
//!   and nothing else — so the scheme is read here rather than at the request
//!   boundary, which is also what makes a path without it this surface's own
//!   refusal instead of a shape violation stated in the framework's vocabulary.
//! * **A tag is held to the published tag text rules.** The character class and
//!   the two length limits are the ones every tagging surface of this service
//!   reads ([`super::resource_tag_text`]) — this module adds no second reading of
//!   the text — but an Access Grants create answers a tag outside them with the
//!   refusal above, the one its own surface answers every unusable value with,
//!   rather than with the S3 tagging code.
//!
//! Each check is read BEFORE anything is resolved, read or written, so a request
//! carrying one value this surface will not take changes nothing at all.

use crate::ops::types::Tag;

/// The wire `<Code>` a client branches on for an S3 Access Grants request this
/// service will not carry out.
pub const INPUT_INVALID_CODE: &str = "InvalidRequest";

/// The HTTP status of an [`INPUT_INVALID_CODE`] refusal: the caller's request is
/// the thing to fix.
pub const INPUT_INVALID_STATUS: u16 = 400;

/// The message of an [`INPUT_INVALID_CODE`] refusal: fixed text, with no part
/// taken from the request.
pub const INPUT_INVALID_MESSAGE: &str = "Invalid Request";

/// The scheme every S3 path of this surface is written in, with the separator the
/// S3 URI form carries.
///
/// Spelled once here and read by [`names_an_s3_path`], so the scheme the location
/// scope, the grant scope and the data-access target are held to is one value.
pub const S3_URI_SCHEME: &str = "s3://";

/// [`INPUT_INVALID_CODE`]: the request carries a value this surface will not take.
pub fn input_invalid<E>() -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::service_failure(
        INPUT_INVALID_CODE,
        INPUT_INVALID_STATUS,
        INPUT_INVALID_MESSAGE,
    )
}

/// Whether `text` names an S3 path: it begins with [`S3_URI_SCHEME`].
///
/// The scheme is compared WITHOUT regard to letter case, because a URI's scheme
/// is case-insensitive and the model's own documentation writes it both ways
/// (`CreateAccessGrantsLocation` lists "The default S3 location `s3://`" beside "A
/// bucket - `S3://<bucket>`"). Compared over bytes, so a path carrying a
/// multi-byte character cannot split one.
pub fn names_an_s3_path(text: &str) -> bool {
    text.as_bytes()
        .get(..S3_URI_SCHEME.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(S3_URI_SCHEME.as_bytes()))
}

/// `Ok(())` when `path` names an S3 path, or was not sent at all, and the
/// [`input_invalid`] refusal when it is a value that is not one.
///
/// A member the request leaves out asks for nothing, which is not a path outside
/// the rule: the optional filters of the listings narrow nothing when absent, and
/// a required member the request omits is answered by the boundary, naming the
/// member.
pub fn check_s3_path<E>(path: Option<&str>) -> Result<(), crate::scaffolded::Scaffolded<E>> {
    match path.is_none_or(names_an_s3_path) {
        true => Ok(()),
        false => Err(input_invalid()),
    }
}

/// `Ok(())` when every tag of `tags` carries text the published tag rules admit
/// ([`super::resource_tag_text`]), and the [`input_invalid`] refusal when one does
/// not.
pub fn check_tags<E>(tags: &[Tag]) -> Result<(), crate::scaffolded::Scaffolded<E>> {
    let valid = tags.iter().all(|tag| {
        super::resource_tag_text::tag_key_is_valid(&tag.key)
            && super::resource_tag_text::tag_value_is_valid(&tag.value)
    });
    match valid {
        true => Ok(()),
        false => Err(input_invalid()),
    }
}

#[cfg(test)]
mod tests {
    //! The two rules themselves. The crate's integration suite drives both
    //! refusals end to end over HTTP, at every address the modelled host prefix
    //! builds.

    use super::*;

    #[test]
    fn a_value_is_an_s3_path_exactly_when_it_carries_the_scheme_in_any_letter_case() {
        // (case, the value, whether it names an S3 path)
        let cases: [(&str, &str, bool); 12] = [
            ("the default location, which is the scheme alone", "s3://", true),
            ("a bucket", "s3://reports", true),
            ("a bucket and prefix", "s3://reports/daily/", true),
            ("an object key", "s3://reports/daily/q1.csv", true),
            ("a path fragment, which the scheme still leads", "s3://rep", true),
            // A URI scheme is case-insensitive, and the model's own
            // documentation writes this one both ways.
            ("an upper-case scheme", "S3://reports", true),
            ("a mixed-case scheme", "S3://REPORTS", true),
            ("a path fragment with no scheme at all", "reports/daily", false),
            ("a bare bucket name", "reports", false),
            ("another scheme", "https://reports.example", false),
            ("the scheme missing a slash", "s3:/reports", false),
            ("no characters before the scheme would be", "", false),
        ];
        for (case, value, expected) in cases {
            let named = names_an_s3_path(value);
            assert_eq!(
                named, expected,
                "case {case:?}: expected names_an_s3_path({value:?})={expected}, got {named}"
            );
            let checked = check_s3_path::<()>(Some(value)).is_ok();
            assert_eq!(
                checked, expected,
                "case {case:?}: expected the check of {value:?} to be ok={expected}, got {checked}"
            );
        }
        assert!(
            check_s3_path::<()>(None).is_ok(),
            "a member the request leaves out names no path to refuse"
        );
    }

    #[test]
    fn a_tag_outside_the_published_text_rules_is_this_surfaces_own_refusal() {
        let tag = |key: &str, value: &str| Tag {
            key: key.to_string(),
            value: value.to_string(),
        };
        let longest_key = "k".repeat(super::super::resource_tag_text::MAX_TAG_KEY_CHARS);
        let overlong_key = "k".repeat(super::super::resource_tag_text::MAX_TAG_KEY_CHARS + 1);
        // (case, the tags the request carries, whether this surface takes them)
        let cases: [(&str, Vec<Tag>, bool); 6] = [
            ("no tags at all", Vec::new(), true),
            ("a tag the published class admits", vec![tag("Team", "platform")], true),
            ("a key exactly at the published limit", vec![tag(&longest_key, "v")], true),
            ("a key one character past it", vec![tag(&overlong_key, "v")], false),
            ("a key outside the published class", vec![tag("bad#key", "v")], false),
            (
                "one tag outside the rules beside one inside them",
                vec![tag("Team", "platform"), tag("bad#key", "v")],
                false,
            ),
        ];
        for (case, tags, taken) in cases {
            let checked = check_tags::<()>(&tags);
            assert_eq!(
                checked.is_ok(),
                taken,
                "case {case:?}: expected taken={taken}, got {:?}",
                checked.err().map(|_| INPUT_INVALID_CODE)
            );
        }
    }
}
