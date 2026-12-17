// SPDX-License-Identifier: CC0-1.0

//! The tag namespace AWS keeps for the tags its own services set, and how a request that
//! submits a key inside it is refused.
//!
//! One concern, split out of [`super`]: a tag is "a key-value pair containing user-defined
//! metadata" (`Tag` doc, Smithy model), and the `aws:` namespace is not user-defined — the
//! keys under it are the ones a service sets for itself, which Amazon EMR does for the
//! Amazon EC2 resources it creates for a cluster
//! ([`super::LaunchPlacement`] propagates a cluster's own tags and leaves the reserved ones
//! to the service). So the namespace is read in exactly two ways, and both live here:
//!
//! * a key a CALLER submits inside it is refused ([`reserved_tag_key`]), because the tag set
//!   it asks for is one no Amazon EMR resource can carry; and
//! * a key the service already holds inside it is the service's own, so it is not propagated
//!   as a caller's tag ([`is_reserved_tag_key`]).
//!
//! The prefix itself is stated ONCE, here, so the refusal a caller reads and the filter the
//! propagation applies cannot come to disagree about which keys are reserved.

use super::*;

/// The prefix AWS keeps for the tags its own services set.
///
/// Recorded behavior for the namespace and for the sentence that states it
/// ([`reserved_tag_key_message`]): the Smithy model constrains neither `Tag$Key` nor
/// `Tag$Value`, so nothing at the boundary refuses such a key and this is the rule the
/// service itself enforces — the same division the identifier classes of this service follow
/// ([`super::is_cluster_id_shaped`], [`super::is_session_id_shaped`]).
pub const RESERVED_TAG_PREFIX: &str = "aws:";

/// Whether `key` names a tag of the reserved namespace.
///
/// The namespace is a property of the KEY's opening, whatever case it is spelled in: AWS
/// keeps the prefix for itself rather than one casing of it, so a key that only differs from
/// it in case still names a tag a caller may not set.
pub fn is_reserved_tag_key(key: &str) -> bool {
    // Taken as a SLICE the string itself admits: a key opening with a multi-byte character
    // has no boundary where the prefix would end, and is not of this namespace.
    key.get(..RESERVED_TAG_PREFIX.len())
        .is_some_and(|opening| opening.eq_ignore_ascii_case(RESERVED_TAG_PREFIX))
}

/// How Amazon EMR refuses a submitted tag key inside the reserved namespace: the key the
/// request sent, quoted, and then the rule it broke, naming the prefix itself.
///
/// Recorded behavior for the text. Its one variable part is the offending key, taken from
/// the request, because that is what the caller has to change; the prefix is rendered from
/// [`RESERVED_TAG_PREFIX`] rather than spelled out again, so the namespace a caller is TOLD
/// about is the one that is ENFORCED.
pub fn reserved_tag_key_message(key: &str) -> String {
    format!(
        "Invalid tag key: '{key}'. Tag keys cannot start with the reserved prefix \
         '{RESERVED_TAG_PREFIX}'."
    )
}

/// The refusal a tagging operation that models Amazon EMR's own client-input error answers a
/// reserved key with: that sentence beside the discriminator Amazon EMR publishes for an
/// input parameter it will not accept ([`error_code::INVALID_INPUT_PARAMETER`]).
///
/// The code is paired with the wording HERE, in the one place the class is built, the way
/// every other class of this service that carries a discriminator is
/// ([`super::unknown_cluster`]).
pub fn reserved_tag_key(key: &str) -> InvalidRequestException {
    InvalidRequestException {
        error_code: Some(error_code::INVALID_INPUT_PARAMETER.to_string()),
        message: Some(reserved_tag_key_message(key)),
    }
}

/// The FIRST submitted key of `tags` inside the reserved namespace, if the list carries one
/// — the key the refusal names.
///
/// The list is judged in the order the request sent it, so a request carrying several
/// reserved keys is refused for the first of them, and a request carrying none is not
/// refused here at all.
pub fn reserved_tag_key_violation(tags: &[Tag]) -> Option<&str> {
    tags.iter()
        .filter_map(|tag| tag.key.as_deref())
        .find(|key| is_reserved_tag_key(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a key is reserved exactly when it OPENS with the namespace, whatever case it
    /// spells it in; a key that merely carries the prefix later, or shares only part of it,
    /// is a caller's own.
    #[test]
    fn only_a_key_opening_with_the_namespace_is_reserved() {
        // (case, the key, whether the namespace holds it)
        let rows: [(&str, &str, bool); 10] = [
            ("the namespace itself", "aws:", true),
            ("a service-managed key", "aws:elasticmapreduce:job-flow-id", true),
            ("an upper-case spelling", "AWS:reserved", true),
            ("a mixed-case spelling", "Aws:reserved", true),
            ("the prefix without its colon", "aws", false),
            ("a key that only begins like it", "awsome", false),
            ("the prefix in the middle", "team:aws:owner", false),
            ("the prefix at the end", "owner-aws:", false),
            ("an ordinary key", "stack", false),
            ("the empty key", "", false),
        ];
        for (case, key, expected) in rows {
            let reserved = is_reserved_tag_key(key);
            assert_eq!(
                reserved, expected,
                "case {case:?}: expected the namespace to hold {key:?} = {expected}, got \
                 {reserved}"
            );
        }
    }

    /// RULE: the refusal names the key the request sent and the namespace it is in, and
    /// carries the discriminator Amazon EMR publishes for a rejected input parameter.
    #[test]
    fn the_refusal_quotes_the_key_and_states_the_namespace() {
        let refusal = reserved_tag_key("aws:owner");
        assert_eq!(
            refusal.message.as_deref(),
            Some(
                "Invalid tag key: 'aws:owner'. Tag keys cannot start with the reserved \
                 prefix 'aws:'."
            ),
            "case \"the sentence\": got {:?}",
            refusal.message
        );
        assert_eq!(
            refusal.error_code.as_deref(),
            Some("InvalidInputParameter"),
            "case \"the code\": got {:?}",
            refusal.error_code
        );
    }

    /// RULE: a submitted list is judged in the order it arrived, so the first reserved key
    /// is the one the refusal names, and a list carrying none is not refused.
    #[test]
    fn the_first_reserved_key_of_a_submitted_list_is_the_one_named() {
        let tag = |key: &str| Tag {
            key: Some(key.to_string()),
            value: Some("x".to_string()),
        };
        // (case, the submitted list, the key the refusal must name)
        let rows: Vec<(&str, Vec<Tag>, Option<&str>)> = vec![
            ("no tag at all", vec![], None),
            ("one ordinary tag", vec![tag("stack")], None),
            ("one reserved tag", vec![tag("aws:owner")], Some("aws:owner")),
            (
                "a reserved tag behind an ordinary one",
                vec![tag("stack"), tag("aws:owner")],
                Some("aws:owner"),
            ),
            (
                "two reserved tags",
                vec![tag("aws:first"), tag("aws:second")],
                Some("aws:first"),
            ),
            (
                "a tag with no key at all",
                vec![Tag { key: None, value: None }, tag("aws:owner")],
                Some("aws:owner"),
            ),
        ];
        for (case, tags, expected) in rows {
            let named = reserved_tag_key_violation(&tags);
            assert_eq!(
                named, expected,
                "case {case:?}: expected {expected:?}, got {named:?}"
            );
        }
    }
}
