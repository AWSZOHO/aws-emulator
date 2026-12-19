// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a relocated one, kept because `automod` declares one module per
//! `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove the RESUME half of the paging rule every OFFSET-paged reader of Compute Optimizer
//! shares — a walk that starts at the beginning of its selection, resumes at the offset a token
//! this service minted for the same operation and selection carries, and refuses any other
//! value with the one sentence this service words for a `nextToken` it cannot resume — over
//! Compute Optimizer and Amazon S3 mounted on one engine.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. The rule is this service's
//! own and the two services it needs are both dependencies of that service's crate, so the
//! suite now runs in the crate that owns the rule, at
//! `services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/tests/all/offset_paged_resume_on_the_assembled_emulator.rs`,
//! byte for byte the same assertions over the same two services on one engine.
