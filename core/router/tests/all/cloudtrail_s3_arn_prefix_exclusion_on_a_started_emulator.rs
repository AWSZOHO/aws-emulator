// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule the owning
//! crate already pins in process, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: two trails of one account delivering for the same S3 object calls, where a
//! NEGATIVE operator stated on the same field selector as the positive one it narrows excludes
//! what it matches — so the calls on the excluded objects reach that trail's key prefix never,
//! while the trail carrying only the positive operator receives all of them.
//!
//! Who holds that rule now: the CloudTrail crate's own
//! `tests/all/trail_log_file_delivery_of_s3_object_data_events.rs`, which pins what a delivered
//! file is, what each record carries and which selector admits it — and which reads the gzip
//! stream this test crate cannot.
//!
//! What is knowingly given up: the key layout each trail's deliveries arrive under on the
//! started binary. The emulator is still built, booted and served on every submit by the merge
//! gate's own boot-and-serve check, and the started-binary trail deliveries that remain beside
//! this file still cross that configuration.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
