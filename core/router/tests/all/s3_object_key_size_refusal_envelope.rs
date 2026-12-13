// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a single-service suite whose rows the OWNING crate already
//! carries.
//!
//! What it held — the `KeyTooLongError` envelope, with the `<Size>` / `<MaxSizeAllowed>` pair,
//! that an object write naming a key past the published ceiling is refused with — needs
//! Amazon S3 and nothing else, and that crate's own suite
//! `services/service-com-amazonaws-s3-amazons3/tests/all/object_write_refusals.rs` drives the
//! same rule over a SUPERSET of these rows: the published ceiling and past it, a name whose
//! characters are each several bytes, and each of the three operations that name a key — the
//! one-shot write, the destination of a copy and the initiation of a multipart upload — each
//! asserted on the code, the published sentence, that pair of numbers and that nothing was
//! stored. So nothing it asserted is unasserted now.
//!
//! It is retired rather than kept because this crate's one integration-test target links
//! every service crate of the workspace, and its compiled code has to stay inside the link
//! budget: a suite that needs ONE service belongs in that service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
