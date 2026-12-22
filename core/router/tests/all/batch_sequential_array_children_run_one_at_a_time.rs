// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of the SEQUENTIAL-array ORDERING rule that the
//! OWNING crate drives with more rows.
//!
//! What it held — a `SEQUENTIAL` `dependsOn` holding child `i` until child `i - 1` is
//! terminal whatever capacity is free, each child still running its own container with its
//! own `ArrayPropertiesDetail$index` and delivering its own lines to a stream of its own, so
//! child `i`'s first event is no earlier than child `i - 1`'s last, the parent ending
//! `SUCCEEDED` with its `statusSummary` counting every child, and the CONTRAST of an array
//! submitted with no dependency at all, whose children run beside each other — is driven by
//! `services/service-com-amazonaws-batch-awsbatchv20160810/tests/all/sequential_array_children_run_in_index_order.rs`
//! over the same chain (the Amazon ECS tasks the children run as and the per-child CloudWatch
//! Logs delivery the ordering is observable in, on a fixture that mounts Batch, Amazon ECS,
//! Amazon EC2, CloudWatch Logs and IAM on one engine) and over the same rows: the array's
//! size, the shape of each child's program (one that states a wait of its own against one
//! that ends at once) and the same no-`dependsOn` contrast row. Its remaining row — the same
//! dependency type carrying a job id — is the per-index dependency a submit inherits, which
//! that crate's `dependency_hold_at_submit.rs` and `list_jobs_by_array_parent.rs` read. So
//! nothing it asserted is unasserted now.
//!
//! The one `logs` helper this file used to share with
//! [`crate::batch_sequential_array_children_run_in_index_order`] is gone with it: that suite now
//! calls the test crate's shared CloudWatch Logs wire ([`crate::logs_and_cloudwatch_wire`]).
//!
//! Why it is empty rather than gone: this crate's one integration-test target links every
//! service crate and every router suite, and the merge gate refuses a fix while that binary's
//! code reaches further than the x86-64 link limit — a binary that does not link blocks every
//! release. A suite driving a rule the crate which OWNS it already drives, over the services
//! that crate's own test target mounts and with more rows, is where that reach is bought
//! without losing coverage, as the sibling husks of this directory were bought. It asserts
//! nothing, on purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a path should delete it.
