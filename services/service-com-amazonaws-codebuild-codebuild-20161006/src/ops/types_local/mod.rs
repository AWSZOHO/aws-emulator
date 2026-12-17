// SPDX-License-Identifier: CC0-1.0

//! The declaration of this service's HAND-AUTHORED type module.
//!
//! WHY THIS MODULE EXISTS. One of this service's type modules is rendered from the overlay
//! model beside the snapshot rather than from the snapshot itself:
//! `types/recorded_members_types.rs`, which declares the shapes AWS answers with members
//! for that the snapshot does not declare (`smithy-model/LOCAL-ADDITIONS.md`).
//!
//! What cannot live in `types/mod.rs` is its DECLARATION. That file carries `@generated`: a
//! model update rewrites it from the model and lists exactly the modules the generator
//! rendered, so a refresh drops a hand-authored module's `mod` line from it and the crate
//! stops building. The `mod` line lives here instead, in a module the generator does not
//! write, declared from `src/service.rs`: the one file this crate's scaffold emits once and
//! never regenerates.
//!
//! The module keeps its file where it is (a file at a generated path without the
//! `@generated` marker is hand-written, and an update neither overwrites nor deletes one),
//! so the `#[path]` below points back into `types/`. Every shape is declared exactly once
//! across this module and the rendered ones, and everything is re-exported here, so
//! `use crate::service::types_local::*;` resolves what the snapshot's own rendering does
//! not carry.

/// The shapes a build record, a batch build record and the two project-write answers are
/// reported through, declared from the overlay model so the members the snapshot omits
/// reach the wire.
#[path = "../types/recorded_members_types.rs"]
pub mod recorded_members_types;

#[allow(unused_imports)]
pub use recorded_members_types::*;
