// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a chain its
//! in-process siblings already pin, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: the S3 `Object Created` -> EventBridge -> Lambda -> `CreateInvalidation` chain
//! wired by hand through the public APIs against the built binary, over TLS with signed calls,
//! down to the invalidation `ListInvalidations` and `GetInvalidation` report.
//!
//! Who holds that chain now:
//! [`crate::s3_object_created_invalidates_the_distribution_edge`], which pins it with a permitted
//! and an un-permitted target of one rule, and
//! [`crate::s3_eventbridge_pipeline_repair_delivers_the_next_event`], which pins what a repair
//! applied to a live chain does to the events on either side of it — both over a router assembled
//! inside the test process.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
