// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a single-service suite whose rows the OWNING crate already
//! carries.
//!
//! What it held — the envelope an object write's `x-amz-storage-class` is refused with, over
//! `PutObject`, `CopyObject` and `CreateMultipartUpload` — needs Amazon S3 and nothing else,
//! and that crate's own suite
//! `services/service-com-amazonaws-s3-amazons3/tests/all/write_storage_class_allowance.rs`
//! drives the same rule over a SUPERSET of these rows: every value of the model's
//! `StorageClass` enum with the outcome a general purpose bucket gives it (the two that
//! belong to another kind of bucket among them, each asserted on the `InvalidStorageClass`
//! code, the published sentence and the `<StorageClassRequested>` member), the four values
//! that spell no published class at all, and each of the three writes that name one. So
//! nothing it asserted is unasserted now.
//!
//! It is retired rather than kept because this crate's one integration-test target links
//! every service crate of the workspace, and its compiled code has to stay inside the link
//! budget: a suite that needs ONE service belongs in that service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
