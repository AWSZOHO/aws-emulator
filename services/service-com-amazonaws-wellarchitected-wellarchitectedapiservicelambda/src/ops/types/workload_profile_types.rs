// SPDX-License-Identifier: CC0-1.0

//! `WorkloadProfile`: the projection of ONE profile associated with a workload, as every
//! read that reports an association answers it.
//!
//! This is the ONE association projection this crate has — `GetWorkload`/`UpdateWorkload`
//! and a milestone's workload report it under `Workload$Profiles`, `ListWorkloads` under
//! `WorkloadSummary$Profiles`, and `GetLensReview`/`UpdateLensReview` and
//! `ListLensReviews` under the lens review's own `Profiles` — so what it declares is what
//! every one of them reports.
//!
//! It is declared here rather than beside the other modelled shapes because AWS answers
//! those reads with two members the upstream model does not declare, and that model is kept
//! exactly as the update wrote it (see `smithy-model/LOCAL-ADDITIONS.md`):
//!
//! * `ProfileName` and `ProfileDescription` — the name and the description of the
//!   associated profile, as the association pinned them. The model declares the two shapes
//!   (`ProfileSummary` reports a profile by them) but not the two members.
//!
//! So the type is generated, like every other modelled shape, from a model file — the small
//! overlay `smithy-model/local-additions.json`, which restates the members the model
//! declares, with their own targets so every length and pattern is captured exactly as the
//! model spells it, and adds the two it lacks at the targets the model gives the same
//! members elsewhere. Nothing about the wire is hand-written: the member names, the shape
//! ids and the constraints all come from that file.
//!
//! It is the crate's only declaration of the shape — `shared_types` declares none — so
//! every shape that carries an association resolves this one through `types/mod.rs`.
//!
//! `tests/all/workload_profile_metadata.rs` pins the members on the wire for every read
//! that reports an association.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

#[smithy_macros::smithy(shape = "com.amazonaws.wellarchitected#WorkloadProfile")]
#[derive(Debug, Clone, Default)]
pub struct WorkloadProfile {
    pub profile_arn: Option<String>,
    pub profile_version: Option<String>,
    /// The first member the upstream model does not declare: the associated profile's own
    /// name ([`crate::state::WorkloadProfileRecord`] holds what the association pinned).
    pub profile_name: Option<String>,
    /// The second: the associated profile's own description, pinned the same way.
    pub profile_description: Option<String>,
}
