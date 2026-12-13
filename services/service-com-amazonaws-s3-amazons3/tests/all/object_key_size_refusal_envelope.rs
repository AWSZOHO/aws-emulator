// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — retired in place, because this crate already drives the rule it held over
//! a SUPERSET of its rows.
//!
//! It arrived here from `core/router/tests/all/s3_object_key_size_refusal_envelope.rs`, which
//! mounted Amazon S3 alone and so belonged in this crate's own test binary rather than in the
//! one test target that links every service of the workspace. Reading the neighbours it landed
//! beside showed its rows were already asserted: [`super::object_write_refusals`] drives the
//! key-size rule over the published ceiling and past it, over a name whose characters are each
//! several bytes, and over each of the three operations that name a key — the one-shot write,
//! the destination of a copy and the initiation of a multipart upload — asserting the
//! `KeyTooLongError` code, its published sentence and the `<Size>` / `<MaxSizeAllowed>` pair,
//! and that nothing was stored. So nothing it asserted is unasserted now, and a second copy of
//! those rows is a second thing to keep in step.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
