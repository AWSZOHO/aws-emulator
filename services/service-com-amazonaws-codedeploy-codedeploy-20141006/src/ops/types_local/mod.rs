// SPDX-License-Identifier: CC0-1.0

//! The declaration of this service's HAND-WRITTEN type modules.
//!
//! WHY THIS MODULE EXISTS. One of this service's type modules is written against
//! the overlay model beside the published snapshot rather than against the
//! snapshot itself, because AWS answers a read of a deployment group with two
//! members the snapshot does not declare (the module's own docs say why). What
//! cannot live in `types/mod.rs` is its DECLARATION: that file carries
//! `@generated`, so a model update rewrites it listing exactly the modules the
//! generator rendered and drops every hand-written module's `mod` line from it.
//! The `mod` line lives here instead, in a module the generator does not write,
//! declared from `src/service.rs` — one of the files this crate's scaffold emits
//! once and never regenerates.
//!
//! The module keeps its file where the shapes it belongs with live (a file at a
//! generated path without the `@generated` marker is hand-written, and an update
//! neither overwrites nor deletes one), so the `#[path]` below points back into
//! `types/`. It is re-exported here, so a handler that names
//! `crate::service::types_local::*` resolves what the model's own rendering does
//! not carry.

/// The `DeploymentGroupInfo` every read of a deployment group answers with, and
/// the `ManagedHookConfig` it carries, declared from the overlay model beside the
/// snapshot so the two members the snapshot omits reach the wire.
#[path = "../types/deployment_group_info_types.rs"]
pub mod deployment_group_info_types;

#[allow(unused_imports)]
pub use deployment_group_info_types::*;
