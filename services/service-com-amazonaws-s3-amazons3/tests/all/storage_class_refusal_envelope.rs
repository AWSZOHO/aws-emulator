// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — retired in place, because this crate already drives the rule it held over
//! a SUPERSET of its rows.
//!
//! It arrived here from `core/router/tests/all/s3_storage_class_refusal_envelope.rs`, which
//! mounted Amazon S3 alone and so belonged in this crate's own test binary rather than in the
//! one test target that links every service of the workspace. Reading the neighbours it landed
//! beside showed its rows were already asserted: [`super::write_storage_class_allowance`]
//! drives every value of the model's `StorageClass` enum with the outcome a general purpose
//! bucket gives it — the `InvalidStorageClass` code, the published sentence and the
//! `<StorageClassRequested>` member among them — and [`super::object_write_refusals`] drives
//! the same refusal on both kinds of bucket and over each of the three writes that name a
//! class. So nothing it asserted is unasserted now, and a second copy of those rows is a
//! second thing to keep in step.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
