// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the in-process driving of the multi-Region user-pool replica
//! lifecycle, kept because `automod` declares one module per `.rs` file under `tests/all/` and
//! this target refuses a file it cannot declare.
//!
//! It drove a `PLUS` user pool encrypted under a customer-managed multi-Region KMS key through
//! its whole replica lifecycle over a router assembled INSIDE the test process. Both halves of
//! that rule are now stated where they belong:
//!
//! * the lifecycle itself — a created replica stays listed and settles `INACTIVE`,
//!   `UpdateUserPoolReplica` moves it between `ACTIVE` and `INACTIVE`, `DeleteUserPoolReplica`
//!   reports `DELETING` and then removes the entry, and an operation naming the removed replica
//!   is refused — is [`crate::cognito_user_pool_replica_lifecycle_on_a_started_emulator`]'s,
//!   which drives the SAME chain in the stronger configuration: the built binary on its own
//!   port, request authentication on, over TLS, with calls signed for two Regions, and one row
//!   per lifecycle. Beside it, the owning crate's `user_pool_replicas`,
//!   `user_pool_replica_end_to_end`, `user_pool_replica_deletion` and
//!   `user_pool_deletion_with_replicas` suites pin the per-operation halves and the pool's own
//!   deletion gate in-process, where no second service is needed;
//! * that a pool is encrypted under the key its `KeyConfiguration` names, and that only a
//!   customer-managed key admits replication at all, is the same started-emulator suite's: it
//!   creates the multi-Region key through KMS's own `CreateKey`, replicates it with
//!   `ReplicateKey`, and polls the replica key at that Region's own endpoint.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. Two suites driving one
//! rule over two routers are where that reach is bought most cheaply, so the weaker driving is
//! the one that goes. It asserts nothing, on purpose.
