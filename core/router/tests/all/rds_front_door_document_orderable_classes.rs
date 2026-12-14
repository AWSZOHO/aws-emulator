// SPDX-License-Identifier: CC0-1.0

//! MOVED — this file is intentionally empty. It carries no test; it stays declared only
//! because the crate's layout check refuses an undeclared file under `tests/all/`, and an
//! empty module compiles to nothing.
//!
//! The rule it used to carry — every instance class the document engine's own table publishes
//! is ORDERABLE: the option report offers it, and a create of a cluster member in it is
//! accepted and reads back in it — now lives in the sibling suite
//! `all/rds_front_door_shared_catalogs.rs`, as
//! `every_class_the_document_engines_table_publishes_is_orderable`. Which classes that table
//! publishes at all is asserted there over the WHOLE published list rather than class by
//! class, and the option members and the family ordering it used to read are asserted in the
//! same file's class suite, so nothing it stated is unstated — and this target links every
//! service crate, so its compiled code has to stay inside the link budget.
//!
//! The content is gone rather than the file because this fixer's tool set can write a file
//! but not remove one; the next change to touch this directory should delete it.
