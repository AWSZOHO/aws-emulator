// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of one rule, kept because `automod` declares
//! one module per `.rs` file under `tests/all/` and this target refuses a file it cannot
//! declare.
//!
//! It drove per-event-class queue routing — every entry of a bucket's notification
//! configuration matched against an object mutation on its own `Events`, independently of the
//! other entries, publishing exactly one `Records` message per matching entry, stamped with
//! that entry's `Id` — on the emulator a client STARTS, as a leg of
//! [`crate::cfn_deployed_pipeline_on_a_started_emulator`].
//!
//! [`crate::s3_notification_routes_each_event_type_to_its_own_queue`] states and spans that
//! rule over a table of containers on a router assembled inside the test process, and
//! [`crate::s3_filtered_notification_reaches_its_queue_on_a_started_emulator`] keeps the
//! started binary's own axis for a bucket's notifications — each publication signed with the
//! credentials that process vends, from a task that outlives the write that produced it. So
//! what this file held was a second driving of a rule those two already carry.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling pins over a wider table is where that reach is bought most cheaply, so it asserts
//! nothing, on purpose.
