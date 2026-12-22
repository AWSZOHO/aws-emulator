// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of what an array job's CHILDREN write, which the
//! OWNING crate drives leg by leg.
//!
//! What it held — every child of an array running the one program its definition declares with
//! its own `ArrayPropertiesDetail$index`, the lines each child's container wrote delivered one
//! event per line to the stream `AttemptContainerDetail$logStreamName` names for it, and a
//! `ListJobs` naming no `jobStatus` answering only the `RUNNING` jobs of what it selected — is
//! driven, over more rows, by the Batch crate's own suites, whose fixture mounts Batch, Amazon
//! ECS, Amazon EC2, CloudWatch Logs and IAM on one engine:
//!
//! * the per-child index, the exit status its program ended with, the stream each child owns
//!   and what that stream HOLDS, and the parent's `statusSummary` counting those outcomes, by
//!   `tests/all/array_child_index_drives_its_own_run.rs` (rows varying the array's size and how
//!   the program's exit status depends on the index it reads);
//! * which log GROUP a placed job's `awslogs` configuration delivers into, and the stream
//!   `DescribeJobs` names for the attempt, by `tests/all/job_log_streams.rs` and
//!   `tests/all/default_job_log_group_is_the_services.rs`;
//! * the `ListJobs` default — only `RUNNING` where the request names no status — and the
//!   enumeration of an array's children, by `tests/all/list_jobs_default_status_narrowing.rs`
//!   and `tests/all/list_jobs_by_array_parent.rs`.
//!
//! The word-level rule behind the `NAME=VALUE` lines it read stays where it was, in the Amazon
//! ECS crate's `tests/all/container_argument_words.rs`. So nothing it asserted is unasserted
//! now.
//!
//! Why it is empty rather than gone: this crate's one integration-test target links every
//! service crate and every router suite, and the merge gate refuses a fix while that binary's
//! code reaches further than the x86-64 link limit — a binary that does not link blocks every
//! release. A suite driving rules the crate which OWNS them already drives, over the services
//! that crate's own test target mounts, is where that reach is bought without losing coverage.
//! It asserts nothing, on purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a path should delete it.
