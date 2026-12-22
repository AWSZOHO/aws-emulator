// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule a sibling
//! already pins in process, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: a pipe a stack declares polling the Amazon SQS source its declaration named,
//! admitting exactly the records its `SourceParameters.FilterCriteria` match, invoking the
//! declared Lambda target with them and consuming every record it polled — driven against the
//! built binary, with the result queue collected by a long poll that deletes what it reads.
//!
//! Who holds that rule now: [`crate::cfn_declared_pipe_filter_delivery_to_a_polling_client`],
//! which spans what it generalises over (the declaration language, how it spells the pattern,
//! the wait the collection polls with, the batch size and the share of records admitted) on a
//! router built inside the test process.
//!
//! What is knowingly given up: that chain on the started binary, where the pipe's polling, the
//! target invocation and the handler's own SDK call are all made on the binary's own runtime
//! with every signature verified. The emulator is still built, booted and served on every submit
//! by the merge gate's own boot-and-serve check.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
