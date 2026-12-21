// SPDX-License-Identifier: CC0-1.0

//! The declaration of this service's HAND-AUTHORED type modules.
//!
//! WHY THIS MODULE EXISTS. The scaffold op-stub generator declines
//! `EnableAccessControl`, `GetAccessControl`, `ListAccessControls` and
//! `UpdateAccessControl` for the one reason `src/ops/SKIPPED_STUBS.md` records: the
//! `AccessControlRule` they carry has a member targeting the Smithy prelude shape
//! `smithy.api#Unit`, which the model's JSON AST does not serialize. Those handlers are
//! hand-authored in `src/ops/`, and so are the shapes they exchange — which live, like
//! every other shape of this service, in `src/ops/types/`.
//!
//! What cannot live there is their DECLARATION. `types/mod.rs` carries `@generated`: the
//! model update rewrites it from the model and lists exactly the modules the generator
//! rendered, so a declaration added there does not survive a refresh. The `mod` lines live
//! here instead, in a module the generator does not write, declared from `src/service.rs` —
//! the one file this crate's scaffold emits once and never regenerates.
//!
//! Each module keeps its file where the other type modules live, so the `#[path]` below
//! points back into `types/`. Every shape is declared exactly once across these modules and
//! the rendered ones, and everything is re-exported here, so one
//! `use crate::service::types_local::*;` in a handler resolves every shape of its
//! operation.

/// The shapes the access-control operations share. Named for the RESOURCE rather than for
/// one operation, because four of them reach it.
#[path = "../types/access_control_shapes.rs"]
pub mod access_control_shapes;

#[path = "../types/enable_access_control_types.rs"]
pub mod enable_access_control_types;

#[path = "../types/get_access_control_types.rs"]
pub mod get_access_control_types;

#[path = "../types/list_access_controls_types.rs"]
pub mod list_access_controls_types;

#[path = "../types/update_access_control_types.rs"]
pub mod update_access_control_types;

#[allow(unused_imports)]
pub use access_control_shapes::*;
#[allow(unused_imports)]
pub use enable_access_control_types::*;
#[allow(unused_imports)]
pub use get_access_control_types::*;
#[allow(unused_imports)]
pub use list_access_controls_types::*;
#[allow(unused_imports)]
pub use update_access_control_types::*;
