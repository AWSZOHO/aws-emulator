// SPDX-License-Identifier: CC0-1.0

//! The slot rule of the `ItemResponse` envelope is driven by `item_response_item_is_pair_backed`.
//!
//! What this suite drove — the `Item` member of a transactional read's `ItemResponse` — is decided
//! by the PAIRS the slot's read came to: the two clauses of "If a requested item could not
//! be retrieved, the corresponding ItemResponse object is Null, or if the requested item has no
//! projected attributes, the corresponding ItemResponse object is an empty Map"
//! (`TransactGetItems$Responses`) are two reasons for ONE wire shape — the object with no member in
//! it, for a key that retrieved nothing and for an item that was retrieved and projected to nothing
//! alike — so its rows live in the suite named for that rule. Nothing is driven from
//! here, and no row was dropped on the way.
