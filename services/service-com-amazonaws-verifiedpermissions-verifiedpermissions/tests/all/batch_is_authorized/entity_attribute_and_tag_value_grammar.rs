// SPDX-License-Identifier: CC0-1.0

//! Intentionally EMPTY, and declared nowhere.
//!
//! This file held a relocation of the router target's single-service value-grammar suite —
//! that an entity's `attributes` and its Cedar `tags` are ONE Cedar value grammar — into this
//! crate, so the code left the one test binary that links every service crate of the
//! workspace. The same relocation landed on the mainline first, as the `one_value_grammar`
//! module of `tests/all/entity_list_refusal_pointers.rs`, which carries every row of it.
//!
//! Keeping a second copy would run the same assertions twice in this crate's test binary, so
//! this one asserts nothing and nothing declares it. It is left behind only because the tool
//! set that wrote it can write a file but not remove one; the next change to touch this
//! directory should delete it.
