// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule a sibling
//! already pins, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: a configuration recorder started again after a stop recording the next change
//! to a queue — a queue created while the recorder was stopped acquiring exactly one
//! configuration item, the one recording the change made after the restart — with every call
//! addressed the way an SDK configured with this emulator's endpoint url makes it.
//!
//! Who holds that rule now:
//! [`crate::config_resumed_recorder_records_the_change_it_observes`], which drives the same stop
//! and resume against the started binary and reads the items the resumed recorder wrote.
//!
//! What is knowingly given up: nothing of the rule itself — the suite named above drives it on
//! the same started binary, so what this file held was a second driving of it. The emulator is
//! also built, booted and served on every submit by the merge gate's own boot-and-serve check.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
