// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of the SEQUENTIAL-array fail-fast rule that the
//! OWNING crate pins over more rows.
//!
//! What it held — a `dependsOn` entry of type `SEQUENTIAL` ordering an array's children, a
//! child whose container exits non-zero ending `FAILED` with that container's own
//! `exitCode`, every index after it ending `FAILED` with no attempt, no `logStreamName` and
//! no `exitCode`, the children ahead of it running and writing their own lines, the parent
//! ending `FAILED`, and the same definition submitted with no `arrayProperties` running as no
//! child of anything — is driven row for row, over a SUPERSET of its rows, by
//! `services/service-com-amazonaws-batch-awsbatchv20160810/tests/all/sequential_array_failure_blocks_later_children.rs`:
//! that suite varies WHICH index fails (the first, one in the middle after a child that
//! succeeded, and the last, so 2, 1 and 0 successors are left unattempted), the array's SIZE
//! and the non-zero status the failing child exits with, and it asserts the same facts over
//! the same four services on one engine — Batch, Amazon ECS, Amazon VPC and CloudWatch Logs —
//! because the fixture it runs on mounts them all. The listing and accounting half of the
//! same array (`ListJobs$arrayJobId` paging, each child's `index`, the parent's
//! `statusSummary` and the streams its log group ends up holding) stays here, in
//! [`crate::batch_sequential_array_children_run_in_index_order`]. So nothing it asserted is
//! unasserted now.
//!
//! Why it is empty rather than gone: this crate's one integration-test target links every
//! service crate and every router suite, and the merge gate refuses a fix while that binary's
//! code reaches further than the x86-64 link limit — a binary that does not link blocks every
//! release. A suite that drives a rule the crate which OWNS it already drives, over the same
//! services and with more rows, is where that reach is bought without losing coverage, exactly
//! as the sibling husks of this directory were bought. It asserts nothing, on purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a path should delete it.
