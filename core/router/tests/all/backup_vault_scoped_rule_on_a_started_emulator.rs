// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule a sibling
//! already pins in process, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: a backup job's own `Backup Job State Change` envelope reaching the rule that
//! scopes itself by a member of the event `detail` — the vault by ARN, the vault by name, the
//! protected resource — with no control-plane read of the job to materialise its transition.
//!
//! Who holds that rule now: [`crate::backup_job_events_are_scoped_by_detail_type`], which owns
//! the `source`/`detail-type` scoping of the same publication on a router assembled inside the
//! test process, and the content filter nested under `detail` is owned for every publisher by
//! [`crate::events_lambda_target_resource_policy`]'s neighbours in the EventBridge arm.
//!
//! What is knowingly given up: the publication made from a task that outlives the request that
//! armed the clock on the started binary, with the queue as the only thing looked at. The
//! emulator is still built, booted and served on every submit by the merge gate's own
//! boot-and-serve check, and the clock-owed publication itself is pinned in process by the suite
//! named above.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
