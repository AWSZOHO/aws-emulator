// SPDX-License-Identifier: CC0-1.0

//! The constraints a TAG KEY has to satisfy, and how a key outside them is refused.
//!
//! # The rule
//!
//! A constraint a model declares on a map's KEY SHAPE is reported as a validation error
//! naming the MAP MEMBER: the clause quotes the map the request carried and lists the key
//! shape's WHOLE declared constraint set, nested inside `Map keys must satisfy constraint:
//! [ … ]`. So a client parses such a refusal with exactly the logic it uses for every other
//! constraint of the same request, and the member path it reads out of the error is the one
//! the model declares the map at.
//!
//! No walk ahead of a handler reports it: the framework's constraint walk treats a map's key
//! as a path SEGMENT rather than as a constrained leaf, so `TagKey`'s own `@length` (1..128,
//! `smithy_query(query="shape",shape="TagMap,TagKey")`) is checked here, where the map is
//! already in hand, and the clause is stated in the same envelope that walk's own clauses are
//! stated in.
//!
//! One rule of a tag key is NOT a modelled constraint and keeps its own sentence: a key under
//! the prefix AWS reserves for its own tags, which the member's documentation states and the
//! model carries no trait for ([`super::RESERVED_TAG_KEY_MESSAGE`]).
//!
//! # Where the facts come from
//!
//! Nothing here is re-derived. The envelope, the clause, its value half and the bracketed
//! requirement list are the shared module's
//! (`service_common::validation_message::map_key_refusal_quoting`, over the framework's own
//! requirement sentences), and the map a clause quotes is rendered by the shared renderer a
//! clause restored from the walk uses (`service_common::validation::rendered_map_in_key_order`
//! — a handler holds a map with no order of its own, so its entries are stated in key order).
//! What is stated here is only WHICH bounds the model declares for a tag key and which member
//! the clause names.

use std::collections::HashMap;

use super::{MAX_TAG_KEY_LENGTH, RESERVED_TAG_KEY_MESSAGE, RESERVED_TAG_KEY_PREFIX};

/// The shortest tag key this service stores: the `@length` minimum the model's own `TagKey`
/// shape declares (`length 1..128`), which is also what "a tag key must not be empty" means.
pub const MIN_TAG_KEY_LENGTH: usize = 1;

/// The member every operation that writes tags carries its `TagMap` at, as a clause spells a
/// member path: `Tags` in lowerCamel. Every caller of [`first_tag_key_rejection`] hands over
/// the map that member held.
const TAG_MAP_MEMBER: &str = "tags";

/// Why `key` is not a tag key this service stores, or `None` when it is.
///
/// This is only what the schema walk does NOT already refuse. `TagMap`'s VALUE is a
/// constrained `TagValue` (`length 0..256`), so a value longer than
/// `super::MAX_TAG_VALUE_LENGTH` never reaches a handler; a map KEY's constraints are not
/// part of that walk, so `TagKey`'s own `length 1..128` is enforced here, together with the
/// reserved prefix the member's documentation states and the model carries no trait for. The
/// length counts CHARACTERS, as the documentation does.
///
/// The character set the same sentence lists (`[a-zA-Z+-=._:/]`) is NOT enforced: it omits
/// the digits and spaces AWS's tag-naming rules allow on every taggable resource, so
/// refusing on it would reject keys the service accepts. Every operation that writes tags
/// — `TagResource` and the `Tags` member of each create — refuses through this one
/// function, so the create side and the tagging side cannot drift apart.
#[must_use]
pub fn tag_key_rejection(key: &str) -> Option<TagKeyRejection> {
    if key.starts_with(RESERVED_TAG_KEY_PREFIX) {
        return Some(TagKeyRejection::Reserved);
    }
    let key_length = key.chars().count();
    (!(MIN_TAG_KEY_LENGTH..=MAX_TAG_KEY_LENGTH).contains(&key_length))
        .then_some(TagKeyRejection::OutsideItsLength)
}

/// Which rule of a tag key a key broke: the two are worded differently, because one is a
/// constraint the MODEL declares on `TagKey` and the other is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagKeyRejection {
    /// The key is outside the `@length` `TagKey` declares, at either end — one validation
    /// error against the map member, listing both bounds.
    OutsideItsLength,
    /// The key sits under the prefix AWS reserves for its own tags, which no constraint of
    /// the model expresses.
    Reserved,
}

/// The first key of `tags` this service will not store, as the refusal words it.
///
/// Sorted, so a request carrying two unacceptable keys is refused with the same wording
/// whichever order the map happened to iterate in. A key outside `TagKey`'s own `@length` is
/// stated as the validation error the module header describes — naming the map member and
/// quoting the map the request carried — and a reserved key with its own sentence.
#[must_use]
pub fn first_tag_key_rejection(tags: &HashMap<String, String>) -> Option<String> {
    let mut keys: Vec<&String> = tags.keys().collect();
    keys.sort();
    let rejection = keys
        .into_iter()
        .find_map(|key| tag_key_rejection(key).map(|rejection| (key, rejection)))?;
    Some(match rejection {
        (_, TagKeyRejection::Reserved) => RESERVED_TAG_KEY_MESSAGE.to_string(),
        (_, TagKeyRejection::OutsideItsLength) => map_key_length_refusal(tags),
    })
}

/// The whole refusal a tag key outside `TagKey`'s `@length` is stated with: one validation
/// error at the map member, quoting the map `tags` is and listing both of that shape's
/// bounds.
///
/// The map is quoted only while its rendering fits the ceiling one clause may carry, which
/// the shared renderer decides; past it the clause states no value at all, exactly as it does
/// for a map nothing could render.
fn map_key_length_refusal(tags: &HashMap<String, String>) -> String {
    let entries: Vec<(&str, String)> = tags
        .iter()
        .map(|(key, value)| (key.as_str(), value.clone()))
        .collect();
    let quoted = ::service_common::validation::rendered_map_in_key_order(&entries);
    ::service_common::validation_message::map_key_refusal_quoting(
        TAG_MAP_MEMBER,
        quoted.as_deref(),
        MIN_TAG_KEY_LENGTH as i64,
        MAX_TAG_KEY_LENGTH as i64,
        // `TagKey` declares no `@pattern`, so the bracketed list names its two bounds and
        // nothing more.
        None,
    )
}
