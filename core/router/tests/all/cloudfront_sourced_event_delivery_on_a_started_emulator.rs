// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of two paths its
//! in-process siblings already pin, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: a rule whose pattern filters on a member nested in `detail` handing its Amazon
//! SQS target exactly the entries that member matched, and a rule whose target names a `RoleArn`
//! starting a Step Functions execution only where that role's trust document admits this
//! service — both driven against the built binary over TLS with signed calls.
//!
//! Who holds those paths now:
//! [`crate::cloudfront_state_change_detail_filter_decides_its_queue_target`] for the queue leg
//! and the EventBridge crate's own `state_machine_target_role_re_pointing` for the role leg,
//! each over a wider table on a router assembled inside the test process.
//!
//! What is knowingly given up: those two handovers made by the emulator a client RUNS — over
//! TLS, with every request signature verified. The emulator is still built, booted and served on
//! every submit by the merge gate's own boot-and-serve check, and the started-binary EventBridge
//! deliveries that remain beside this file still cross that configuration.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
