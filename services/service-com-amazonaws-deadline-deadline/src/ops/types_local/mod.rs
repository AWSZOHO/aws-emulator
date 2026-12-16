// SPDX-License-Identifier: CC0-1.0

//! The declaration of this service's HAND-AUTHORED type modules.
//!
//! WHY THIS MODULE EXISTS. A few of this service's shapes are not rendered from the
//! published model snapshot, because the snapshot does not describe the wire AWS answers
//! on (`smithy-model/LOCAL-ADDITIONS.md`) or because this crate makes a decision about a
//! shape that no model can express:
//!
//! * `conflict_exception_wire` — `ConflictException`, declared from the overlay model
//!   beside the snapshot, whose `ExceptionContext` value is a `Document` so the recorded
//!   409 can state a LIST under one `context` entry, plus the two values its one
//!   constructor states.
//! * `recorded_arn_wire` — the member schema the answers whose schema this crate writes
//!   out by hand carry their resource's `arn` under, a member the snapshot declares on
//!   none of those shapes.
//! * `budget_action_to_add_types` — `BudgetActionToAdd`, declared against the snapshot's
//!   own target but with the `skip_validation` this crate chose, so one member's modelled
//!   `@range` is refused in this service's own words rather than the framework's.
//!
//! What cannot live in `types/mod.rs` is their DECLARATION, and what cannot live in
//! `shared_types` is the hand-authored half. Both files carry `@generated`: a model update
//! rewrites them from the model, which drops every hand-authored declaration and helper and
//! leaves the crate not building — which is what the update this module was added for did.
//! The `mod` lines live here instead, in a module the generator does not write, declared
//! from `src/service.rs`: the one file this crate's scaffold emits once and never
//! regenerates. `types/mod.rs` re-exports what this module declares, so every
//! `crate::ops::types::<name>` path keeps resolving wherever the declaration lives.
//!
//! A module keeps its file where it is (a file at a generated path without the
//! `@generated` marker is hand-written, and an update neither overwrites nor deletes one),
//! so the `#[path]` below points back into `types/` for the one module that was already
//! there. This is a module DIRECTORY so the `src/ops/*.rs` scan in `build.rs` never
//! mistakes it for an operation.
//!
//! WHAT A MODEL UPDATE STILL LEAVES TO DO. Two of the shapes below are restated against a
//! target the snapshot itself declares, so the generator renders its own declaration of each
//! into `shared_types` from every refreshed snapshot. Both declarations then reach `types`
//! through a glob, and two glob imports of one name are an AMBIGUITY in Rust, not a
//! shadowing: every use of the name is rejected until one of them is named explicitly. The
//! end of `types/mod.rs` is where they are, beside the glob that re-exports this module —
//! a name added here that the snapshot also declares has to be listed there too.

/// The 409 whose `context` carries a list, and the two values that `context` holds.
pub mod conflict_exception_wire;

#[allow(unused_imports)]
pub use conflict_exception_wire::*;

/// The `arn` member schema a hand-written answer schema names its resource under.
pub mod recorded_arn_wire;

#[allow(unused_imports)]
pub use recorded_arn_wire::*;

/// The budget action a budget request carries, with this crate's one decision on it.
#[path = "../types/budget_action_to_add_types.rs"]
pub mod budget_action_to_add_types;

#[allow(unused_imports)]
pub use budget_action_to_add_types::*;
