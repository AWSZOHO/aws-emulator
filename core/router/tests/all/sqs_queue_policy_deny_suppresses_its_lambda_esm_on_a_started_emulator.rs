// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule the owning
//! crate's suites already pin in process, kept because `automod` declares one module per `.rs`
//! file under `tests/all/`.
//!
//! What it held: a source queue's own `Policy` fencing it off from its consumers — an explicit
//! `Deny` of the receive withholding the read from an `Enabled` event source mapping's poller
//! whenever it is stated about the queue's readers, taking nothing out of the queue, refusing
//! the caller's own `ReceiveMessage`, leaving delivery alone when it names only the execution
//! role, and releasing the message once the deny is gone — driven against the built binary,
//! where the poll passes are the binary's own background work.
//!
//! Who holds that rule now: the AWS Lambda crate's own `event_source_queue_policy_reader_scope`
//! and `event_source_poll_resource_policy` suites, which table who a statement may name and what
//! it may deny, on routers they assemble in process; the queue leg of a mapping on the STARTED
//! binary stays pinned beside this file by
//! [`crate::lambda_sqs_mapping_enabled_gate_on_a_started_emulator`].
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
