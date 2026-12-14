// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED, kept because `automod` declares one module
//! per `.rs` file under `tests/all/` and nothing in this checkout can remove a file.
//!
//! It drove how Clean Rooms ML words a request its modelled input constraints refuse: the
//! clause each constraint class earns, stated without the value that broke it. Every call it
//! made was that ONE service's, so it now lives in the crate that owns it, as
//! `services/service-com-amazonaws-cleanroomsml-awsstarkcontrolservice/tests/all/training_dataset_audience_model_lifecycle/constraint_refusal_wording.rs`
//! — row for row, assertion for assertion, against a router carrying the same service. Its
//! header said it sat here only because that crate's `tests/all.rs` declares each suite by
//! hand; it is declared there now as a child module of the suite beside it, which needs no
//! edit to that file.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! suite that needs ONE service is code this binary pays for and nothing in it needs, so it is
//! where that reach is bought most cheaply. It asserts nothing, on purpose.
