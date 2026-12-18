// SPDX-License-Identifier: CC0-1.0

//! The ORDER the tag rules are judged in, for every path that takes tags from a request.
//!
//! This service holds caller-supplied tags to two rules: the BOUNDS on the quantities a
//! tag map carries ([`tag_bounds_rejection`], [`submitted_tag_bounds_rejection`],
//! [`tag_key_bounds_rejection`]) and the reserved `aws:` KEY NAMESPACE
//! ([`reserved_tag_key_rejection`]). Both answer `ValidationException` (400), but they are
//! observably different refusals: the namespace rule carries the `MEMBER_INVALID`
//! discriminator and states the namespace, while a bound states which quantity was
//! exceeded and leaves `ValidationExceptionType` unset, because the enum names no
//! tag-quota member.
//!
//! So a request that breaks BOTH at once earns one of the two, and which one is a
//! function of the REQUEST alone: the operation the tags arrived at is not part of the
//! request's tag map, so it cannot select the class a client branches on. The order lives
//! here, once, and every tag-taking handler reaches both rules through the entry points
//! below rather than calling the two rules itself — a per-handler sequence is what lets
//! the two halves of one surface drift apart.
//!
//! The order is the quantities FIRST, the namespace second. How many entries a map
//! carries and how long each key and value is are the bounds the tag member's own shape
//! would carry if the model expressed them (`TagMap`, `TagKey` and `TagValue` declare
//! none, so the handlers do), and a member is measured against its bounds before the
//! service judges what the value it carries MEANS — which namespace a key reaches into.
//! [`tag_bounds_rejection`] already fixes the order of the three quantity clauses for the
//! same reason — the entry count, then the keys, then the values — and the namespace rule
//! is the last link of that one chain.

use super::*;

/// The two rules in the service's one order, given a bounds verdict already reached and
/// the keys the request named.
///
/// The single statement of the order: every entry point below is this function with the
/// reading of the bounds its own caller has to judge, so no path can reorder the two.
fn tag_rules_in_order<'a, I>(
    bounds: Option<ValidationException>,
    member_path: &str,
    keys: I,
) -> Option<ValidationException>
where
    I: IntoIterator<Item = &'a str>,
{
    bounds.or_else(|| reserved_tag_key_rejection(member_path, keys))
}

/// Both rules against the tag map a resource would be left HOLDING — what a create's own
/// map is, since a create stores exactly the map it was given.
///
/// `member_path` is the wire name of the member the tags arrived in, which differs per
/// operation.
pub fn tag_map_rejection(
    member_path: &str,
    tags: &HashMap<String, String>,
) -> Option<ValidationException> {
    tag_rules_in_order(
        tag_bounds_rejection(member_path, tags),
        member_path,
        tags.keys().map(String::as_str),
    )
}

/// Both rules against the tag map the REQUEST carries, for a merging writer: the half of
/// the bounds that is decided without reading the stored map ([`submitted_tag_bounds_rejection`]),
/// then the namespace rule, which is about the keys the request named either way.
pub fn submitted_tag_map_rejection(
    member_path: &str,
    tags: &HashMap<String, String>,
) -> Option<ValidationException> {
    tag_rules_in_order(
        submitted_tag_bounds_rejection(member_path, tags),
        member_path,
        tags.keys().map(String::as_str),
    )
}

/// Both rules against a list of tag KEYS with no values — the whole of what a path that
/// names keys alone can judge: the key-length bound ([`tag_key_bounds_rejection`]), then
/// the namespace the keys reach into.
pub fn tag_key_list_rejection<'a, I>(member_path: &str, keys: I) -> Option<ValidationException>
where
    I: IntoIterator<Item = &'a str>,
    I::IntoIter: Clone,
{
    let keys = keys.into_iter();
    tag_rules_in_order(
        tag_key_bounds_rejection(member_path, keys.clone()),
        member_path,
        keys,
    )
}
