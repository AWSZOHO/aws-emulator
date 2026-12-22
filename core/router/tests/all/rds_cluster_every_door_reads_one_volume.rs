// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — its rule MOVED, in full, into the crate that owns the
//! cluster. It carries no test; the file stays because this crate's layout check refuses an
//! undeclared file under `tests/all/`, and an empty module compiles to nothing.
//!
//! What it held: every address a DB cluster publishes is a door onto the ONE volume that
//! cluster holds — the writer endpoint, the reader endpoint, a member DB instance's own
//! endpoint and the RDS Data API each reading back what the others committed, with a second
//! cluster of the same `DatabaseName` holding none of the first's rows.
//!
//! Where that rule is asserted now:
//!
//! * `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/cluster_doors_read_one_volume.rs`
//!   carries it whole, over both engine families the Data API serves: a row committed through
//!   the cluster's Data API door is read back at the writer endpoint, at the READER endpoint
//!   and at a MEMBER instance's own endpoint, the member door commits a row the Data API then
//!   reads, and a second cluster of the same database and table name holds only its own row
//!   while every door of the first still reads the first's. That crate already mounts Amazon
//!   RDS, the service that answers the Data API, Secrets Manager and AWS KMS on one shared
//!   engine for `cluster_data_api_and_engine_surfaces.rs`, so the suite drives the same two
//!   services this one did, over the same real wires, in the test target of the crate that owns
//!   the resource;
//! * the crossing between the Data API and the cluster's WRITER endpoint in both directions,
//!   and the isolation of a Data API transaction from a native session, stay in
//!   [`super::rds_cluster_one_database_behind_both_doors`] (which owned this suite's harness),
//!   with [`super::rds_cluster_commit_adds_to_the_other_doors_rows`] for what a commit does to a
//!   row the other door committed meanwhile and [`super::rds_cluster_both_doors_at_once`] for
//!   the two doors in flight together.
//!
//! Why it moved rather than stayed: this crate's one integration-test target links every service
//! crate of the workspace, and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures — a binary that does not link blocks every
//! release. A suite needing only the two services the owning crate's own test target already
//! mounts belongs in that target, which is where the project's guidance puts it; nothing it
//! asserted is unasserted.
//!
//! The content is gone rather than the file because this fixer's tool set can write a file but
//! not remove one; the next change able to remove a path should delete it.
