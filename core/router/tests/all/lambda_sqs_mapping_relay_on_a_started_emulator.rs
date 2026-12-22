// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a chain its siblings
//! already pin, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: the whole Amazon SQS -> AWS Lambda -> Amazon SQS relay wired by hand — a
//! mapping reporting `Enabled` receiving from its queue on its own, invoking the mapped function
//! with the `Records` envelope so the handler's downstream write really happens, and polling no
//! more from the instant `DeleteEventSourceMapping` is accepted.
//!
//! Who holds that chain now:
//! [`crate::lambda_sqs_mapping_enabled_gate_on_a_started_emulator`], which drives the `Enabled`
//! gate on the started binary with the handler writing to Amazon S3, and the AWS Lambda crate's
//! own `tests/all/sqs_event_source_delete_stops_polling.rs`, which tables what a delete stops.
//!
//! What is knowingly given up: the second downstream shape (a queue rather than a bucket) of the
//! same relay on the started binary. The emulator is still built, booted and served on every
//! submit by the merge gate's own boot-and-serve check.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
