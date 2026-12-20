// SPDX-License-Identifier: CC0-1.0

//! How many tags the resource a request writes may be left carrying, and the report a write
//! that would take it past that is refused with.
//!
//! The bound is on the RESULTANT set — what the resource holds once the write has been
//! applied — not on the entries the request carries: merging a key the resource already holds
//! replaces that key's value and leaves the count where it was, so a write of 10 entries onto
//! a resource holding 45 is refused only for the keys it ADDS. AWS publishes a maximum of 50
//! tags per resource, and the service states that bound over the resultant set in one fixed
//! sentence ([`resultant_tag_set_message`]).
//!
//! The model states no such bound — `Tags` is "a map whose key is `__string`"
//! (`smithy_query(query="shape", shape="Tags")`) — so no walk ahead of a handler reports one
//! and this module does, for every operation of this service that WRITES a tag collection:
//! the ARN-addressed tag plane and every create that carries a collection of its own, in one
//! place, so they cannot disagree about which set is storable or about the words a refusal
//! carries.
//!
//! Every tag this service holds arrived from a caller's own request, so every tag in a
//! resultant set here is one of the USER tags the sentence counts.
//!
//! A child module of [`super`] rather than more of that file, beside
//! [`super::tag_key_bound`]: the bound and its report are one concern, and the operations that
//! need them reach them as they reach everything else there.

use std::collections::{BTreeMap, HashMap};

/// The most tags one resource carries — the 50 tags per resource AWS publishes.
pub const MAX_USER_TAGS: usize = 50;

/// The report a write that would leave the resource carrying more than [`MAX_USER_TAGS`] tags
/// is refused with — the message for the operation's `BadRequestException`.
pub fn resultant_tag_set_message() -> String {
    format!("The resultant tag set must not have more than {MAX_USER_TAGS} user tags.")
}

/// `Ok(())`, or that report, for a write of `added` onto a resource already holding
/// `existing`.
///
/// The resultant set is the UNION of the two key sets, because a key the request names takes
/// the value it was sent with whether or not the resource carried that key. A request carrying
/// no collection at all adds no key, so it has nothing to refuse. Called BEFORE anything is
/// written, so a refused request leaves the resource's tags exactly as they were.
pub fn validate_resultant_tag_set(
    existing: &BTreeMap<String, String>,
    added: Option<&HashMap<String, String>>,
) -> Result<(), String> {
    let Some(added) = added else {
        return Ok(());
    };
    let resultant = existing
        .keys()
        .chain(added.keys())
        .collect::<std::collections::BTreeSet<&String>>()
        .len();
    if resultant > MAX_USER_TAGS {
        return Err(resultant_tag_set_message());
    }
    Ok(())
}

/// `Ok(())`, or that report, for a CREATE that carries its own tag collection: the resource is
/// being minted, so the resultant set is exactly the collection the request carries.
pub fn validate_tags_carried(tags: Option<&HashMap<String, String>>) -> Result<(), String> {
    validate_resultant_tag_set(&BTreeMap::new(), tags)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `count` tags, keyed `key<n>`, as a collection a resource holds.
    fn held(count: usize) -> BTreeMap<String, String> {
        (0..count)
            .map(|index| (format!("key{index}"), format!("value{index}")))
            .collect()
    }

    /// `count` tags starting at `first`, as a collection a request carries.
    fn written(first: usize, count: usize) -> HashMap<String, String> {
        (first..first + count)
            .map(|index| (format!("key{index}"), format!("written{index}")))
            .collect()
    }

    /// RULE: a write is refused exactly when the resultant set would hold more than
    /// [`MAX_USER_TAGS`] tags, stating that bound.
    ///
    /// The rows span what the rule generalises over: how many tags the resource already holds,
    /// how many the write carries, and how many of those are keys it already holds (none, all,
    /// some) — so a write that only REPLACES values is storable however many entries it
    /// carries.
    #[test]
    fn the_resultant_tag_set_is_bounded() {
        // (case, tags held, (first key index, how many) written, storable?)
        let rows: Vec<(&str, usize, (usize, usize), bool)> = vec![
            ("nothing held, nothing written", 0, (0, 0), true),
            ("nothing held, one written", 0, (0, 1), true),
            (
                "nothing held, the bound written at once",
                0,
                (0, MAX_USER_TAGS),
                true,
            ),
            (
                "nothing held, one past the bound written at once",
                0,
                (0, MAX_USER_TAGS + 1),
                false,
            ),
            (
                "the bound held, one of its own keys rewritten",
                MAX_USER_TAGS,
                (0, 1),
                true,
            ),
            (
                "the bound held, every one of its keys rewritten",
                MAX_USER_TAGS,
                (0, MAX_USER_TAGS),
                true,
            ),
            (
                "the bound held, one new key added",
                MAX_USER_TAGS,
                (MAX_USER_TAGS, 1),
                false,
            ),
            (
                "one short of the bound held, one new key added",
                MAX_USER_TAGS - 1,
                (MAX_USER_TAGS - 1, 1),
                true,
            ),
            (
                "one short of the bound held, two new keys added",
                MAX_USER_TAGS - 1,
                (MAX_USER_TAGS - 1, 2),
                false,
            ),
            (
                "half the bound held, a write overlapping it in part",
                MAX_USER_TAGS / 2,
                (MAX_USER_TAGS / 4, MAX_USER_TAGS / 2),
                true,
            ),
        ];
        for (case, holding, (first, count), storable) in rows {
            let existing = held(holding);
            let added = written(first, count);
            let weighed = validate_resultant_tag_set(&existing, Some(&added));
            if storable {
                assert_eq!(
                    weighed,
                    Ok(()),
                    "case {case:?}: expected the write to be storable, got {weighed:?}"
                );
            } else {
                assert_eq!(
                    weighed,
                    Err(resultant_tag_set_message()),
                    "case {case:?}: expected the resultant-set refusal, got {weighed:?}"
                );
            }
        }
    }

    /// A request carrying no collection names no key, so there is nothing to refuse even on a
    /// resource already holding the bound.
    #[test]
    fn a_request_carrying_no_collection_is_not_refused() {
        let weighed = validate_resultant_tag_set(&held(MAX_USER_TAGS), None);
        assert_eq!(
            weighed,
            Ok(()),
            "case \"no collection at all\": expected nothing to refuse, got {weighed:?}"
        );
    }

    /// A CREATE weighs the collection it carries as the whole resultant set.
    #[test]
    fn a_create_weighs_its_own_collection_as_the_resultant_set() {
        let at_bound = written(0, MAX_USER_TAGS);
        assert_eq!(
            validate_tags_carried(Some(&at_bound)),
            Ok(()),
            "case \"a create carrying the bound\": expected it to be storable"
        );
        let one_past = written(0, MAX_USER_TAGS + 1);
        let weighed = validate_tags_carried(Some(&one_past));
        assert_eq!(
            weighed,
            Err(resultant_tag_set_message()),
            "case \"a create carrying one past the bound\": expected the refusal, got {weighed:?}"
        );
    }
}
