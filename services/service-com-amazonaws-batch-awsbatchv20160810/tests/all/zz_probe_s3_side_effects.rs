// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept because `automod` declares one module per `.rs`
//! file under `tests/all/`.
//!
//! It drove an array job whose children read their own object and wrote its digest back under a
//! job role scoped to two prefixes, and reported what the bucket then held rather than asserting
//! it. Both halves of that — the per-child object and the refusal a write outside the role's
//! prefix is answered — are asserted by
//! [`crate::wide_array_fans_out_to_what_its_children_reserve`]. It asserts nothing, on purpose.
