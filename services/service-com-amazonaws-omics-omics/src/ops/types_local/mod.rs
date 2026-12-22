// SPDX-License-Identifier: CC0-1.0

//! The declaration of this service's HAND-AUTHORED type modules.
//!
//! WHY THIS MODULE EXISTS. What cannot live in `src/ops/types/mod.rs` is the DECLARATION of
//! a type module written by hand: that file carries `@generated`, so a model refresh rewrites
//! it from the model and lists exactly the modules the generator rendered — dropping a
//! hand-authored module's `mod` line and stopping the crate building. The `mod` lines live
//! here instead, in a module the generator does not write, declared from `src/service.rs`:
//! the one file this crate's scaffold emits once and never regenerates.
//!
//! Every shape stays declared exactly once across these modules and the rendered ones: a
//! module here WRAPS a rendered shape rather than restating it, and a handler names the
//! wrapper through [`crate::service::types_local`].

/// The dispatch a run read reports beside the modelled projection of the run.
pub mod run_dispatch_mode;
