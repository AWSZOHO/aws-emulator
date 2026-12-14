// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite whose rows the OWNING crate now carries.
//!
//! What it held — `RegistryRecordSummary$customMetadata` reaching the discovery surface only
//! through a registry that declares a custom metadata schema, and the declaration of a schema
//! publishing the metadata a registry's records already carried — needs the Agent Registry
//! control and data planes and nothing else. Its rows were MOVED, assertion for assertion,
//! into the owning crate's own suite
//! `services/service-com-amazonaws-agentregistry-agentregistry/tests/all/owner_store_is_the_discovery_surface.rs`,
//! as its `custom_metadata_schema` module, where both planes are mounted on one router over
//! one shared engine exactly as `core/router/src/lib.rs` mounts them — so nothing it asserted
//! is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget:
//! a suite that needs ONE service's planes belongs in that service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
