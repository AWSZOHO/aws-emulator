// SPDX-License-Identifier: CC0-1.0

//! The slot rule of the `ItemResponse` envelope is driven by `item_response_item_is_key_backed`.
//!
//! What this suite drove — the `Item` member of a transactional read's `ItemResponse` — is decided
//! by whether the slot's key RETRIEVED an item and not by how many pairs its projection came to
//! ("If a requested item could not be retrieved, the corresponding ItemResponse object is Null, or
//! if the requested item has no projected attributes, the corresponding ItemResponse object is an
//! empty Map", `TransactGetItems$Responses`), so its rows live in the suite named for that rule.
//! Nothing is driven from here, and no row was dropped on the way.
