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
//! PartiQL read transaction — decide it on that same fact: the member is there wherever the slot's
//! key RETRIEVED an item, holding the map that read projected to (the map with nothing in it
//! included), and the slot is the empty object wherever the key retrieved none
//! ([`item_response_item`]).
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
/// (`smithy_query(query="shape", shape="ItemResponse")`), and the envelope's own doc states the two
/// answers a slot that reports no pair can take: "If a requested item could not be retrieved, the
/// corresponding ItemResponse object is Null, or if the requested item has no projected attributes,
/// the corresponding ItemResponse object is an empty Map" (`TransactGetItems$Responses`). They are
/// two different wire shapes, and which one a slot takes follows whether its key RETRIEVED an item
/// — the same fact [`reported_item`] decides the single-item reader's own member on:
///
/// * a key that retrieved no item is the `ItemResponse` with no member at all, which is that
///   sentence's first clause — a slot a client reads as "nothing was retrieved here";
/// * an item that WAS retrieved reports the member, holding the map its projection came to — the
///   map with NOTHING in it where the projection named no location of that item, which is the
///   sentence's second clause.
///
/// So the member reports whether the slot's key came to an item, and its CONTENTS report what the
/// read projected of it: exactly the map a single-item read of that key and projection reports, so
/// no two readers narrow one item differently. This is the one place the slot rule of this envelope
/// is written down, for both readers that answer in it; a caller that inlines it away takes the
/// rule out of the tree with it.
pub fn item_response_item(item: Option<Item>, projection: Option<&[DocumentPath]>) -> Option<Item> {
    reported_item(item, projection)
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
    /// the transactional slot's `Item` member carries (`None` where it carries no member at all).
    type Case = (
        &'static str,
        Option<usize>,
        Option<Vec<DocumentPath>>,
        Option<Vec<&'static str>>,
    );

    /// RULE: a transactional slot carries its `Item` member wherever its key RETRIEVED an item,
    /// holding the map that read projected to — the map with nothing in it included, for a
    /// projection that named no location of the item it found — and is the `ItemResponse` with no
    /// member at all wherever the key retrieved none. The single-item reader of the same key and
    /// projection is read beside it, because that reader's member is decided on the same fact and
    /// holds the same map.
    ///
    /// The cases span what the rule generalises over: what the key held (no item, an item of one
    /// pair, an item of several), and what the read projected (the whole item, a projection the
    /// item answers, a projection it answers nothing of, one that answers part of it).
    #[test]
    fn a_transactional_slot_carries_the_member_its_key_retrieved() {
        let answered = DocumentPath::attribute_named("attr0");
        let unanswered = DocumentPath::attribute_named("nowhere");
        let cases: [Case; 7] = [
            ("a whole-item read of a key that held no item", None, None, None),
            (
                "a whole-item read of an item of one pair",
                Some(1),
                None,
                Some(vec!["attr0"]),
            ),
            (
                "a whole-item read of an item of several pairs",
                Some(4),
                None,
                Some(vec!["attr0", "attr1", "attr2", "attr3"]),
            ),
            (
                "a projected read of a key that held no item",
                None,
                Some(vec![answered.clone()]),
                None,
            ),
            (
                "a projection naming no location of the item it found",
                Some(1),
                Some(vec![unanswered.clone()]),
                Some(Vec::new()),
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
            // The member is carried exactly where the key held an item, which is the fact the
            // single-item reader decides its own member on — and its map is the slot's contents.
            let single = reported_item(stored.clone(), projection.as_deref());
            assert_eq!(
                (slot.is_some(), names(slot.as_ref())),
                (stored.is_some(), names(single.as_ref())),
                "case {case:?}: the slot reports a member for a key that held an item, holding \
                 the single-item read's own map, got the slot {:?} and the single-item read {:?}",
                names(slot.as_ref()),
                names(single.as_ref())
            );
        }
    }
}

