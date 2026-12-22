// SPDX-License-Identifier: CC0-1.0

//! The module `ops/types/mod.rs` reaches this crate's hand-authored types through.
//!
//! WHY THIS MODULE IS EMPTY. One of this crate's `types/` modules is written by hand rather
//! than rendered from the model snapshot:
//!
//! * `types/date_time_wire.rs` — the schema and codec macros a structure needs when a member
//!   of it carries `@timestampFormat("date-time")`, which the vendored derive cannot express.
//!
//! Every macro that module defines is `#[macro_export]`ed, so it is named by an absolute
//! `crate::` path from the `types/` structures that use one — and an exported macro may be
//! declared only ONCE in the crate, under a module path that is not itself macro-expanded:
//!
//! * `ops/types/mod.rs` is reached through the `include!` in `src/ops/mod.rs`, under which a
//!   `macro_rules!` counts as macro-expanded and cannot be named by an absolute path
//!   (rust-lang #52234), so the declaration cannot live anywhere beneath it — this module
//!   included, since `ops/types/mod.rs` declares it as `mod local`.
//! * `src/service.rs` is the one file this crate's scaffold emits once and never
//!   regenerates, and it is NOT reached through that `include!`.
//!
//! So `src/service.rs` declares `date_time_wire` directly, and this module declares nothing:
//! a second declaration here would be a second definition of every exported macro (`E0428`).
//! The file itself stays, because the `@generated` `ops/types/mod.rs` renders a
//! `#[path = "../types_local/mod.rs"] mod local;` line for it that a model update rewrites
//! from the model, so the path has to keep resolving. Anything hand-authored that does NOT
//! export a macro may be declared here.
