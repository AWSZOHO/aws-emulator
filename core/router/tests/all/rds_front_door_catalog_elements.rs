// SPDX-License-Identifier: CC0-1.0

//! MOVED — this file is intentionally empty. It carries no test; it stays declared only
//! because the crate's layout check refuses an undeclared file under `tests/all/`, and an
//! empty module compiles to nothing.
//!
//! The rule it used to carry — a record of the shared `rds` front door's published
//! engine-version and orderable-option catalogs carries, for the document engine, the
//! capability elements the recorded wire of such a read carries on every record — now lives
//! in the sibling suite `all/rds_front_door_shared_catalogs.rs`, as
//! `the_view_an_sdk_document_client_reaches_publishes_the_front_door_catalog_elements`,
//! beside the other three rules about that same door's published catalog. They read the same
//! reports of the same door through the same harness, so one copy of that harness serves all
//! four and cannot drift from them — and this target links every service crate, so its
//! compiled code has to stay inside the link budget.
//!
//! The content is gone rather than the file because this fixer's tool set can write a file
//! but not remove one; the next change to touch this directory should delete it.
