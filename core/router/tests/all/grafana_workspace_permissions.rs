// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the rule it read is pinned, over the inputs it
//! generalises over, by the crate that owns it.
//!
//! It drove `UpdatePermissions` and `ListPermissions` of Amazon Managed Grafana through
//! `aws_emulator_router::build_router` to show that the same two operations answer there as
//! when that service is mounted alone. The rule's own tables — every role, both identity
//! kinds, every form of id, the filters, the page sizes and the bound — are the owning
//! crate's, in
//! `services/service-com-amazonaws-grafana-awsgrafanacontrolplane/tests/all/state_roundtrip/permissions.rs`,
//! and what this suite added beyond them was one more reading of the same two calls.
//!
//! Why it is empty rather than deleted: `automod` declares one module per `.rs` file under
//! `tests/all/`. Why it is empty at all: this one test target links every service crate of
//! the workspace, and the x86-64 release refuses to link a binary whose code reaches further
//! than the limit the merge gate measures — a binary that does not link blocks every
//! release.
