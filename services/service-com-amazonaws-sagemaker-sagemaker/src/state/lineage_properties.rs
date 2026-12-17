// SPDX-License-Identifier: CC0-1.0

//! How an update applies the two PROPERTY members a lineage entity's update carries: the
//! map of properties to set and the list of property keys to remove.
//!
//! Every lineage entity whose update takes `Properties` beside `PropertiesToRemove` — the
//! action, the artifact and the context — applies them the SAME way, so the rule lives
//! here once and each handler calls it: first the bound on what the entity would end up
//! holding ([`property_update_refusal`]), then the merge itself
//! ([`apply_property_update`]).

use super::*;

/// The most entries a lineage entity's property map HOLDS.
///
/// The modelled `@length 0..30` on `LineageEntityParameters` and `ArtifactProperties`
/// bounds ONE request's map, and a supplied map is merged into the stored one, so the
/// modelled bound alone would let a caller grow one stored record without end by sending
/// fresh keys on each call. The map the entity ends up holding is bounded by the same
/// number — the same reading `UpdateTrialComponent` applies to its own upserted
/// collections.
pub const LINEAGE_PROPERTY_MAXIMUM: usize = 30;

/// How this service states an update whose merged property map would pass
/// [`LINEAGE_PROPERTY_MAXIMUM`]: the entity, the bound, and what the update would have
/// left it holding — the sentence `UpdateTrialComponent` states for its own upserted
/// collections, over the entity and the member this one is about.
pub fn lineage_properties_exceeded(entity: &str, resulting: usize) -> String {
    format!(
        "The {entity} cannot hold more than {LINEAGE_PROPERTY_MAXIMUM} Properties entries; \
         the update would leave it with {resulting}."
    )
}

/// The refusal an update earns when the map it would leave the entity holding passes
/// [`LINEAGE_PROPERTY_MAXIMUM`], or `None` for an update the entity can hold.
///
/// An entry whose key the map already holds REPLACES that one rather than adding to it, so
/// it does not count again: a request that rewrites every key a full map holds leaves it
/// exactly as full. `PropertiesToRemove` is not counted against the result either — a
/// request may not use a removal to make room for entries past the bound, because the bound
/// is on what the entity ends up holding and a removal only lowers it.
///
/// Read BEFORE anything is applied, so a refused update stores nothing at all.
pub fn property_update_refusal(
    held: &BTreeMap<String, String>,
    supplied: Option<&::std::collections::HashMap<String, String>>,
    entity: &str,
) -> Option<String> {
    let resulting = match supplied {
        None => held.len(),
        Some(supplied) => {
            held.len()
                + supplied
                    .keys()
                    .filter(|key| !held.contains_key(*key))
                    .count()
        }
    };
    (resulting > LINEAGE_PROPERTY_MAXIMUM).then(|| lineage_properties_exceeded(entity, resulting))
}

/// Apply one update's property members to the map an entity HOLDS: insert or overwrite
/// every key `supplied` states, then delete every key `to_remove` names.
///
/// The two members stand SIDE BY SIDE in one request, so a supplied map states the keys
/// the caller is writing rather than the entity's whole property list: a key the request
/// mentions in NEITHER member is left exactly as it was. Anything else makes the pair
/// unusable — a caller setting one property would have to read every other property first
/// and resend it, and a concurrent writer's keys would be destroyed on every partial
/// update.
///
/// `PropertiesToRemove` is applied AFTER the supplied map, so a key named by both is
/// removed and there is no order to guess at.
pub fn apply_property_update(
    held: &mut BTreeMap<String, String>,
    supplied: Option<::std::collections::HashMap<String, String>>,
    to_remove: Option<Vec<String>>,
) {
    for (key, value) in supplied.unwrap_or_default() {
        held.insert(key, value);
    }
    for key in to_remove.unwrap_or_default() {
        held.remove(&key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the property table: the map the entity holds, the two members the update
    /// carries, and the map it must hold afterwards.
    struct Row {
        case: &'static str,
        held: &'static [(&'static str, &'static str)],
        supplied: Option<&'static [(&'static str, &'static str)]>,
        to_remove: Option<&'static [&'static str]>,
        expected: &'static [(&'static str, &'static str)],
    }

    /// The map an entity holds, from `(key, value)` pairs.
    fn held(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// The request's `Properties` map, from `(key, value)` pairs.
    fn supplied(entries: &[(&str, &str)]) -> ::std::collections::HashMap<String, String> {
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// RULE: a supplied map is MERGED into the held map and the named keys are removed, so
    /// a key the request mentions in neither member survives the update.
    #[test]
    fn supplied_keys_merge_and_named_keys_are_removed() {
        // Rows differ along what the rule generalises over: which members the request
        // carries (both, one, neither), whether a supplied key is new or an overwrite,
        // whether a removed key is held at all, and a key named by BOTH members.
        let rows = [
            Row {
                case: "overwrite-add-remove-and-keep",
                held: &[("owner", "team-a"), ("stage", "raw"), ("keep", "yes")],
                supplied: Some(&[("stage", "deploy"), ("added", "new")]),
                to_remove: Some(&["owner"]),
                expected: &[("added", "new"), ("keep", "yes"), ("stage", "deploy")],
            },
            Row {
                case: "merge-only",
                held: &[("stage", "raw"), ("owner", "team-a")],
                supplied: Some(&[("stage", "curated"), ("tier", "gold")]),
                to_remove: None,
                expected: &[("owner", "team-a"), ("stage", "curated"), ("tier", "gold")],
            },
            Row {
                case: "remove-only",
                held: &[("owner", "team-a"), ("stage", "raw")],
                supplied: None,
                to_remove: Some(&["owner"]),
                expected: &[("stage", "raw")],
            },
            Row {
                case: "neither-member",
                held: &[("owner", "team-a")],
                supplied: None,
                to_remove: None,
                expected: &[("owner", "team-a")],
            },
            Row {
                case: "empty-supplied-map-changes-nothing",
                held: &[("owner", "team-a")],
                supplied: Some(&[]),
                to_remove: None,
                expected: &[("owner", "team-a")],
            },
            Row {
                case: "removing-a-key-that-is-not-held",
                held: &[("owner", "team-a")],
                supplied: None,
                to_remove: Some(&["absent"]),
                expected: &[("owner", "team-a")],
            },
            Row {
                case: "a-key-named-by-both-members-is-removed",
                held: &[("owner", "team-a")],
                supplied: Some(&[("owner", "team-b"), ("stage", "raw")]),
                to_remove: Some(&["owner"]),
                expected: &[("stage", "raw")],
            },
            Row {
                case: "merging-into-an-empty-map",
                held: &[],
                supplied: Some(&[("stage", "raw")]),
                to_remove: Some(&["owner"]),
                expected: &[("stage", "raw")],
            },
        ];

        for row in rows {
            let case = row.case;
            let mut properties = held(row.held);
            apply_property_update(
                &mut properties,
                row.supplied.map(supplied),
                row.to_remove
                    .map(|keys| keys.iter().map(|key| (*key).to_string()).collect()),
            );
            assert_eq!(
                properties,
                held(row.expected),
                "case {case}: expected {:?}, got {properties:?}",
                row.expected
            );
        }
    }

    /// RULE: the map the entity ends up HOLDING is bounded by
    /// [`LINEAGE_PROPERTY_MAXIMUM`], a rewritten key does not count twice, and a removal
    /// makes no room for an entry past the bound.
    #[test]
    fn the_merged_map_is_bounded_at_the_modelled_maximum() {
        let full: Vec<(String, String)> = (0..LINEAGE_PROPERTY_MAXIMUM)
            .map(|index| (format!("key{index}"), format!("value{index}")))
            .collect();
        let full_map: BTreeMap<String, String> = full.iter().cloned().collect();
        let rewritten: ::std::collections::HashMap<String, String> =
            full.iter().cloned().collect();
        let one_more: ::std::collections::HashMap<String, String> =
            [("extra".to_string(), "1".to_string())].into_iter().collect();
        let disjoint: ::std::collections::HashMap<String, String> = (0
            ..LINEAGE_PROPERTY_MAXIMUM)
            .map(|index| (format!("other{index}"), format!("value{index}")))
            .collect();

        // Rows differ along what the rule generalises over: how full the map already is,
        // whether the supplied keys are new or rewrites, and how far past the bound the
        // result would land. A `PropertiesToRemove` list cannot appear here at all: the
        // bound is read without it, which is what makes a removal unable to buy room for
        // an entry past the bound.
        let cases = [
            (
                "a-full-map-rewritten-whole",
                full_map.clone(),
                Some(&rewritten),
                None,
            ),
            (
                "one-key-past-a-full-map",
                full_map.clone(),
                Some(&one_more),
                Some(LINEAGE_PROPERTY_MAXIMUM + 1),
            ),
            (
                "a-full-map-with-no-supplied-members",
                full_map.clone(),
                None,
                None,
            ),
            (
                "an-empty-map-filled-to-the-bound",
                BTreeMap::new(),
                Some(&rewritten),
                None,
            ),
            (
                "a-full-map-doubled",
                full_map.clone(),
                Some(&disjoint),
                Some(LINEAGE_PROPERTY_MAXIMUM * 2),
            ),
        ];

        for (case, stored, supplied, over) in cases {
            let refusal = property_update_refusal(&stored, supplied, ACTION_ENTITY);
            match over {
                None => assert!(
                    refusal.is_none(),
                    "case {case}: a map the entity can hold must not be refused, got {refusal:?}"
                ),
                Some(resulting) => assert_eq!(
                    refusal,
                    Some(lineage_properties_exceeded(ACTION_ENTITY, resulting)),
                    "case {case}: the refusal naming the resulting count"
                ),
            }
        }
    }
}
