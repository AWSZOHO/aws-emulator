// SPDX-License-Identifier: CC0-1.0

//! Intentionally empty, like `zz_diag_codebuild_hang.rs` and `zz_diag_codebuild_assembled.rs`
//! beside it.
//!
//! It was added under a diagnostic name while the CodeBuild build queue was being traced
//! across the assembled emulator, to find why a build that a call had admitted could report
//! `IN_PROGRESS` for ever. The rule that trace established — that every run a settling call
//! CLAIMED is performed and recorded even when that call is taken away, so no build is left
//! holding a claim no task is honouring — needs one service and is pinned where it belongs, in
//! the CodeBuild crate's own
//! `tests/all/abandoned_settling_call_leaves_the_run_owed.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite that needs
//! a single service costs that budget nothing when it lives in that service's own crate.
