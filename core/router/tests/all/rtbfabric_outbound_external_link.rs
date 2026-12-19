// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the rule it read is pinned, over the inputs it
//! generalises over, by the crate that owns it.
//!
//! It drove RTB Fabric's outbound-external-link create and read through
//! `aws_emulator_router::build_router` to show that the routes its model binds are claimed
//! by RTB Fabric with every service mounted. The table that spans the inputs the create and
//! the read generalise over is the owning crate's own, as this suite's own note said, and
//! what it added beyond it was one more reading of the same two calls.
//!
//! Why it is empty rather than deleted: `automod` declares one module per `.rs` file under
//! `tests/all/`. Why it is empty at all: this one test target links every service crate of
//! the workspace, and the x86-64 release refuses to link a binary whose code reaches further
//! than the limit the merge gate measures — a binary that does not link blocks every
//! release.
