// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It read ONE service's own surface — Verified Permissions grading an entity's `attributes`
//! and its Cedar `tags` by one value grammar — so it needed none of the other service crates
//! this crate's single integration-test target links, whose compiled code has to stay inside
//! the x86-64 link budget.
//!
//! The rule is now read over the same operations, beside the other rules about an entity
//! item's members, in the crate that owns them: the `one_value_grammar` module of
//! `services/service-com-amazonaws-verifiedpermissions-verifiedpermissions/tests/all/
//! entity_list_refusal_pointers.rs`, whose test target links that crate alone. Every row, and
//! the comparison of the two members' answers with each other, moved with it.
