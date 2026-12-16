// SPDX-License-Identifier: CC0-1.0

//! The declaration of this service's HAND-AUTHORED type modules.
//!
//! WHY THIS MODULE EXISTS. One of this crate's `types/` modules is written by hand rather
//! than rendered from the model snapshot:
//!
//! * [`date_time_wire`] — the schema and codec macros a structure needs when a member of it
//!   carries `@timestampFormat("date-time")`, which the vendored derive cannot express.
//!
//! What cannot live in `types/mod.rs` is their DECLARATION. That file carries `@generated`:
//! a model update rewrites it from the model and lists exactly the modules the generator
//! rendered, so a refresh drops a hand-authored module's `mod` line from it and the crate
//! stops building — which is what the update this module was added for did. The `mod` lines
//! live here instead, in a module the generator does not write, declared from
//! `src/service.rs`: the one file this crate's scaffold emits once and never regenerates.
//!
//! Each module keeps its file where it is (a file at a generated path without the
//! `@generated` marker is hand-written, and an update neither overwrites nor deletes one),
//! so the `#[path]` line below points back into `types/`.

/// The schema and codec macros for a structure with a `date-time` member. Every macro in it
/// is exported to the crate root, so the `types/` structures that use one name it by its
/// absolute `crate::` path rather than through textual `#[macro_use]` scope, which only the
/// `@generated` `types/mod.rs` could have given them.
#[path = "../types/date_time_wire.rs"]
pub mod date_time_wire;
