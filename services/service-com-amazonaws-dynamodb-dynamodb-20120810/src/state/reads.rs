// SPDX-License-Identifier: CC0-1.0

//! What a SINGLE-ITEM read reports: `GetItem`, and the per-element reads of
//! `BatchGetItem` and `TransactGetItems`.
//!
//! Those three differ from `Query` and `Scan` in having no page, no index and no filter:
//! one key addresses one item, so all that is left of what the read REPORTS is the
//! projection the request carried. The projection itself is read by the one reader every
//! read of this service reads it with ([`super::requested_projection`]) and applied by
//! the one that applies it ([`super::project_paths`]); this file is only where the two
//! meet for a single item, so the three handlers state that once rather than three times.
//!
//! What such a read reports of the item and whether the key held one at all are two
//! different facts: whether there is an item at the key decides whether anything is
//! reported, and the projection decides only the CONTENTS of what is reported — the map
//! with nothing in it, when it names no location of the item it was applied to.
//!
//! The `ItemResponse` a TRANSACTIONAL read hands each read back through states what it reports in
//! ONE optional member, and WHICH fact decides that member is the answering operation's own
//! ([`ItemResponseRule`]): `TransactGetItems` decides it on the PAIRS the slot's read came to, and
//! the PartiQL read transaction on whether its statement MATCHED an item at all
//! ([`item_response_item`] holds both rules).
//!
//! Neither reader transforms the map itself on the way out.
//!
//! A file of its own beside the item store rather than inside it, for the reason the
//! other read modules are: this is about what one REQUEST reports, not about what the
//! store holds. It is re-exported up to `crate::state`, so every caller names it
//! `crate::state::…`.

use super::{project_paths, DocumentPath, Item};

/// The `Item` a single-item read reports: what `projection` names of the item the key
/// addressed, or the whole item when the request named no projection — "If no attribute
/// names are specified, then all attributes are returned"
/// (`Get$ProjectionExpression`).
///
/// Whether there is an item at the key is the ONLY thing that decides whether there is
/// anything to report: "If there is no matching item, GetItem does not return any data and
/// there will be no Item element in the response" (`GetItem`). What the projection names
/// decides only the CONTENTS of what is reported, so an item that was found but whose
/// projection names no location of it is reported as the map with nothing in it that it
/// projected to.
///
/// The same holds for a read that reports its items as a LIST — `Query`, `Scan` and the
/// per-table list of a batched read: an element that projected nothing is still an element.
///
/// What the `ItemResponse` of a TRANSACTIONAL read carries is this same map, under the slot rule
/// the answering operation keeps ([`item_response_item`]).
pub fn reported_item(item: Option<Item>, projection: Option<&[DocumentPath]>) -> Option<Item> {
    match (item, projection) {
        (Some(item), Some(paths)) => Some(project_paths(&item, paths)),
        (item, _) => item,
    }
}

/// WHICH fact decides the `Item` member of one `ItemResponse` slot — the answering OPERATION's
/// rule, because the two readers of this envelope state different ones.
///
/// `ItemResponse` carries one optional `Item` and nothing else
/// (`smithy_query(query="shape", shape="ItemResponse")`) and declares no `@required` and no
/// `@default` on it, so present-with-an-empty-map and absent are two different wire values; which
/// of them a slot that projected no pair takes is what each operation documents for itself, and
/// neither answer can be derived from the other's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemResponseRule {
    /// `TransactGetItems`: the PAIRS the slot's read came to decide the member. "If a requested
    /// item could not be retrieved, the corresponding ItemResponse object is Null, or if the
    /// requested item has no projected attributes, the corresponding ItemResponse object is an
    /// empty Map" (`TransactGetItems$Responses`) names one wire shape for both clauses — the
    /// `ItemResponse` with no member in it — so a key that retrieved no item and a projection that
    /// named no location of the item it found both answer the empty object.
    ProjectedPairs,
    /// The PartiQL read transaction: whether the statement MATCHED an item decides the member, so
    /// a matched key always answers the member — holding the pairs the `SELECT` projected, and the
    /// map with nothing in it where it projected none — and only a statement that matched no item
    /// answers the `ItemResponse` with no member in it. That is what lets a caller use a read
    /// transaction as an existence probe: the member says the row is THERE, its contents say what
    /// the projection came to.
    MatchedItem,
}

/// The `Item` member of the `ItemResponse` one slot of a transactional read reports, over the item
/// the slot's key addressed, the `projection` it was read under and the `rule` the ANSWERING
/// operation decides the member by ([`ItemResponseRule`]).
///
/// The CONTENTS are the same map a single-item read of that key and projection reports
/// ([`reported_item`]), so no two readers narrow one item differently; only the PRESENCE of the
/// member follows the rule. This is the one place both rules are written down; a caller that
/// inlines one away takes it out of the tree with it.
pub fn item_response_item(
    item: Option<Item>,
    projection: Option<&[DocumentPath]>,
    rule: ItemResponseRule,
) -> Option<Item> {
    let reported = reported_item(item, projection);
    match rule {
        ItemResponseRule::ProjectedPairs => reported.filter(|projected| !projected.is_empty()),
        ItemResponseRule::MatchedItem => reported,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::AttributeValue;

    /// A map of `count` name-value pairs, so a case states how many pairs a read came to rather
    /// than one fixed item.
    fn pairs(count: usize) -> Item {
        (0..count)
            .map(|at| (format!("attr{at}"), AttributeValue::S(format!("v{at}"))))
            .collect()
    }

    /// The names a reported map holds, sorted — what a case compares, because an
    /// `AttributeValue` is a union the model declares no equality on.
    fn names(reported: Option<&Item>) -> Option<Vec<String>> {
        reported.map(|pairs| {
            let mut names: Vec<String> = pairs.keys().cloned().collect();
            names.sort();
            names
        })
    }

    /// One case: what the key held (as the number of pairs the stored item has, `None` for a key
    /// that holds no item), what the read projected (`None` for a whole-item read), and the names
    /// the slot's member carries under each of the two rules — the pair-backed one and the
    /// match-backed one — with `None` where that rule carries no member at all.
    type Case = (
        &'static str,
        Option<usize>,
        Option<Vec<DocumentPath>>,
        Option<Vec<&'static str>>,
        Option<Vec<&'static str>>,
    );

    /// RULE: the `Item` member of one slot is decided by the ANSWERING operation's rule — the
    /// pair-backed rule carries it wherever the read came to a PAIR, and the match-backed rule
    /// wherever the key held an ITEM, so the two part company for exactly the slot whose
    /// projection named no location of the item it found: the pair-backed rule answers no member
    /// and the match-backed one the member holding the map with nothing in it. The CONTENTS are
    /// the same map under both, which is the one a single-item read of that key and projection
    /// reports.
    ///
    /// The cases span what the rules generalise over: what the key held (no item, an item of one
    /// pair, an item of several), and what the read projected (the whole item, a projection the
    /// item answers, a projection it answers nothing of, one that answers part of it).
    #[test]
    fn each_rule_decides_the_member_on_its_own_fact() {
        let answered = DocumentPath::attribute_named("attr0");
        let unanswered = DocumentPath::attribute_named("nowhere");
        let cases: [Case; 7] = [
            (
                "a whole-item read of a key that held no item",
                None,
                None,
                None,
                None,
            ),
            (
                "a whole-item read of an item of one pair",
                Some(1),
                None,
                Some(vec!["attr0"]),
                Some(vec!["attr0"]),
            ),
            (
                "a whole-item read of an item of several pairs",
                Some(4),
                None,
                Some(vec!["attr0", "attr1", "attr2", "attr3"]),
                Some(vec!["attr0", "attr1", "attr2", "attr3"]),
            ),
            (
                "a projected read of a key that held no item",
                None,
                Some(vec![answered.clone()]),
                None,
                None,
            ),
            (
                "a projection naming no location of the item it found",
                Some(1),
                Some(vec![unanswered.clone()]),
                None,
                Some(vec![]),
            ),
            (
                "a projection naming one location of the item it found",
                Some(1),
                Some(vec![answered.clone()]),
                Some(vec!["attr0"]),
                Some(vec!["attr0"]),
            ),
            (
                "a projection naming a location beside one the item does not hold",
                Some(4),
                Some(vec![answered.clone(), unanswered.clone()]),
                Some(vec!["attr0"]),
                Some(vec!["attr0"]),
            ),
        ];
        for (case, held, projection, pair_backed, match_backed) in cases {
            let stored = held.map(pairs);
            for (rule, carries) in [
                (ItemResponseRule::ProjectedPairs, pair_backed),
                (ItemResponseRule::MatchedItem, match_backed),
            ] {
                let slot = item_response_item(stored.clone(), projection.as_deref(), rule);
                let expected: Option<Vec<String>> =
                    carries.map(|names| names.into_iter().map(str::to_string).collect());
                assert_eq!(
                    names(slot.as_ref()),
                    expected,
                    "case {case:?} under {rule:?}: expected the slot to carry {expected:?}, got \
                     {:?}",
                    names(slot.as_ref())
                );
                // Each rule carries the member on its own fact: the pairs the read came to, or
                // the item the key held. The single-item reader reports one for every item it
                // found, whatever its projection came to.
                let single = reported_item(stored.clone(), projection.as_deref());
                let projected_a_pair = single.as_ref().is_some_and(|pairs| !pairs.is_empty());
                let carried = match rule {
                    ItemResponseRule::ProjectedPairs => projected_a_pair,
                    ItemResponseRule::MatchedItem => stored.is_some(),
                };
                assert_eq!(
                    (slot.is_some(), single.is_some()),
                    (carried, stored.is_some()),
                    "case {case:?} under {rule:?}: expected the slot to report a member \
                     {carried:?} and the single-item read one for a key that held an item, got \
                     the slot {:?} and the single-item read {:?}",
                    names(slot.as_ref()),
                    names(single.as_ref())
                );
            }
        }
    }
}

