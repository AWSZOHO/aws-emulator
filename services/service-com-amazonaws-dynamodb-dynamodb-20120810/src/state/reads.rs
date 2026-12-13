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
//! ONE optional member, and both readers that answer in that envelope — `TransactGetItems` and the
//! PartiQL read transaction — decide it on the same fact: the member is there wherever the slot's
//! read came to a map with a PAIR in it, and the slot is the empty object wherever the read came to
//! no pair at all — a key that retrieved no item and a projection that named no location of the item
//! it found alike ([`item_response_item`]).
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
/// that envelope keeps ([`item_response_item`]).
pub fn reported_item(item: Option<Item>, projection: Option<&[DocumentPath]>) -> Option<Item> {
    match (item, projection) {
        (Some(item), Some(paths)) => Some(project_paths(&item, paths)),
        (item, _) => item,
    }
}

/// The `Item` member of the `ItemResponse` a TRANSACTIONAL read reports for one slot — the slot of
/// a `TransactGetItems` get and the slot of a PartiQL read transaction's statement alike — over the
/// item the slot's key addressed and the `projection` it was read under.
///
/// `ItemResponse` carries one optional `Item` and nothing else
/// (`smithy_query(query="shape", shape="ItemResponse")`), and the envelope's own doc states both
/// answers a slot that reports no pair can take: "If a requested item could not be retrieved, the
/// corresponding ItemResponse object is Null, or if the requested item has no projected attributes,
/// the corresponding ItemResponse object is an empty Map" (`TransactGetItems$Responses`). Both
/// halves of that sentence are one wire shape — the `ItemResponse` with no member at all — and WHICH
/// of the two a slot takes follows whether its read came to a PAIR:
///
/// * a slot whose read projected no pair reports none, so the whole `ItemResponse` is the empty
///   object: a key that held no item and an item whose projection named no location of it alike,
///   which are the sentence's two clauses;
/// * a slot whose read came to a pair reports the member, holding the map its projection came to.
///
/// So the member reports whether the slot PROJECTED anything, and its CONTENTS report what the read
/// projected of the item — the same map a single-item read of that key and projection reports
/// ([`reported_item`], which keeps its own member for an item it found whatever the projection came
/// to, because `GetItem` decides the member on the ITEM), so no two readers narrow one item
/// differently. This is the one place the slot rule of this envelope is written down, for both
/// readers that answer in it; a caller that inlines it away takes the rule out of the tree with it.
pub fn item_response_item(item: Option<Item>, projection: Option<&[DocumentPath]>) -> Option<Item> {
    reported_item(item, projection).filter(|projected| !projected.is_empty())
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
    /// the slot's member carries (`None` where it carries no member at all).
    type Case = (
        &'static str,
        Option<usize>,
        Option<Vec<DocumentPath>>,
        Option<Vec<&'static str>>,
    );

    /// RULE: a transactional slot carries its `Item` member wherever its read came to a PAIR, and is
    /// the `ItemResponse` with no member at all wherever the read came to none — a key that
    /// retrieved no item and a projection that named no location of the item it found alike. The
    /// single-item reader of the same key and projection is read beside it, because the member's
    /// CONTENTS are that reader's map while its PRESENCE is decided differently: `GetItem` reports
    /// an item it found whatever the projection came to.
    ///
    /// The cases span what the rule generalises over: what the key held (no item, an item of one
    /// pair, an item of several), and what the read projected (the whole item, a projection the
    /// item answers, a projection it answers nothing of, one that answers part of it).
    #[test]
    fn a_transactional_slot_carries_the_member_its_read_projected() {
        let answered = DocumentPath::attribute_named("attr0");
        let unanswered = DocumentPath::attribute_named("nowhere");
        let cases: [Case; 7] = [
            ("a whole-item get of a key that held no item", None, None, None),
            (
                "a whole-item get of an item of one pair",
                Some(1),
                None,
                Some(vec!["attr0"]),
            ),
            (
                "a whole-item get of an item of several pairs",
                Some(4),
                None,
                Some(vec!["attr0", "attr1", "attr2", "attr3"]),
            ),
            (
                "a projected get of a key that held no item",
                None,
                Some(vec![answered.clone()]),
                None,
            ),
            (
                "a projection naming no location of the item it found",
                Some(1),
                Some(vec![unanswered.clone()]),
                None,
            ),
            (
                "a projection naming one location of the item it found",
                Some(1),
                Some(vec![answered.clone()]),
                Some(vec!["attr0"]),
            ),
            (
                "a projection naming a location beside one the item does not hold",
                Some(4),
                Some(vec![answered.clone(), unanswered.clone()]),
                Some(vec!["attr0"]),
            ),
        ];
        for (case, held, projection, carries) in cases {
            let stored = held.map(pairs);
            let slot = item_response_item(stored.clone(), projection.as_deref());
            let expected: Option<Vec<String>> =
                carries.map(|names| names.into_iter().map(str::to_string).collect());
            assert_eq!(
                names(slot.as_ref()),
                expected,
                "case {case:?}: expected the slot to carry {expected:?}, got {:?}",
                names(slot.as_ref())
            );
            // The member is carried exactly where the read came to a pair, where the single-item
            // reader reports one for every item it found — the two differ for exactly the slot
            // whose projection named no location of its item.
            let single = reported_item(stored.clone(), projection.as_deref());
            let projected_a_pair = single.as_ref().is_some_and(|pairs| !pairs.is_empty());
            assert_eq!(
                (slot.is_some(), single.is_some()),
                (projected_a_pair, stored.is_some()),
                "case {case:?}: the slot reports a member for a read that came to a pair and the \
                 single-item read for a key that held an item, got the slot {:?} and the \
                 single-item read {:?}",
                names(slot.as_ref()),
                names(single.as_ref())
            );
        }
    }
}

