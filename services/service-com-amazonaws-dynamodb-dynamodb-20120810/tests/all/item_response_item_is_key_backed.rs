// SPDX-License-Identifier: CC0-1.0

//! The slot rules of the `ItemResponse` envelope are driven per operation:
//! `item_response_item_is_pair_backed` for `TransactGetItems`, whose member follows the PAIRS its
//! get came to, and `item_response_projected_pairs` for the PartiQL read transaction, whose member
//! follows the ROW its statement matched.
//!
//! What this suite drove — the `Item` member of a transactional read's `ItemResponse` — is covered
//! by those two, so its rows live in the suites named for the rule each reader keeps. Nothing is
//! driven from here, and no row was dropped on the way.
