// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of the
//! SEQUENTIAL-array fail-fast rule.
//!
//! What it held — the same array as its in-process twin: a `SEQUENTIAL` `dependsOn` ordering
//! the children, the child whose container exits non-zero ending `FAILED` with that
//! container's own `exitCode`, every index after it left never attempted (`attempts` empty, no
//! `container.logStreamName`, no `container.exitCode`, no lines in the log group), the parent
//! ending `FAILED`, and the same definition submitted with no `arrayProperties` succeeding —
//! is driven row for row, over a SUPERSET of its rows and the same four services on one engine,
//! by
//! `services/service-com-amazonaws-batch-awsbatchv20160810/tests/all/sequential_array_failure_blocks_later_children.rs`
//! (the failing index varied over the first, a middle one and the last, the array's size and
//! the exit status varied with it).
//!
//! What a started, authenticating emulator would add — that a call the placement makes over
//! the in-process callback is claimed by the service that owns it and carries a signature that
//! verifies — this suite no longer drives for a FAILING sequential child: that is a deliberate
//! link-size trade, not a claim that the axis is covered for this rule. The replacement runs on
//! a router assembled in the test process with authentication off. The authenticating axis
//! itself is still driven for Batch work by
//! [`crate::batch_disabled_environment_withholds_its_queues_jobs`] and by the suites built on
//! [`crate::zz_batch_job_probe`]'s started emulator, and the fail-fast rule's own facts are
//! fully asserted by the crate suite named above.
//!
//! Why it is empty rather than gone: this crate's one integration-test target links every
//! service crate and every router suite, and the merge gate refuses a fix while that binary's
//! code reaches further than the x86-64 link limit — a binary that does not link blocks every
//! release. A second driving of one rule is the coverage that costs that binary the most and
//! buys the least, and a suite that STARTS the binary carries the largest body of all —
//! exactly the trade the sibling husks of this directory already made. It asserts nothing, on
//! purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a path should delete it.
