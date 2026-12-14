// SPDX-License-Identifier: CC0-1.0

//! MOVED — this file is intentionally empty. It carries no test; it stays declared only
//! because the crate's layout check refuses an undeclared file under `tests/all/`, and an
//! empty module compiles to nothing.
//!
//! The rule it used to carry — `DescribeOrderableDBInstanceOptions` reports, for an engine
//! whose own control plane publishes an instance-class table, the classes THAT table names,
//! crossed with the storage types the engine is ordered with, and no class of a generation the
//! engine is not offered in — now lives in the sibling suite
//! `all/rds_front_door_shared_catalogs.rs`, as
//! `the_document_engines_own_instance_classes_are_published_by_every_view`, together with the
//! option-ordering and option-member rows the orderable-class suite used to carry. They read
//! the same reports of the same door through the same harness, so one copy of that harness
//! serves them all and cannot drift — and this target links every service crate, so its
//! compiled code has to stay inside the link budget.
//!
//! The content is gone rather than the file because this fixer's tool set can write a file
//! but not remove one; the next change to touch this directory should delete it.
