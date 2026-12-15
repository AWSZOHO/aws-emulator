// SPDX-License-Identifier: CC0-1.0

//! The declaration of this service's HAND-WRITTEN type module.
//!
//! WHY THIS MODULE EXISTS. [`validation_exception_wire`] declares the refusal shape
//! `ScanSbom` answers an unscannable document with, as the service puts it on the wire
//! (its own docs say which members that leaves out and why). What cannot live in
//! `types/mod.rs` is its DECLARATION: that file carries `@generated`, so a model update
//! rewrites it listing exactly the modules the generator rendered and drops every
//! hand-written module's `mod` line from it. The `mod` line lives here instead, in a
//! module the generator does not write, declared from `src/service.rs` — one of the
//! files this crate's scaffold emits once and never regenerates.
//!
//! Everything declared here is re-exported, so `use crate::service::types_local::*;`
//! in a handler resolves what the model's own rendering does not carry.

/// The `ValidationException` body this service's refusals travel in.
pub mod validation_exception_wire;

#[allow(unused_imports)]
pub use validation_exception_wire::*;
