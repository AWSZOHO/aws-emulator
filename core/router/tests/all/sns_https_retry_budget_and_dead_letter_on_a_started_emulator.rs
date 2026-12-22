// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of rules the owning
//! crate already pins in process, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: a failing `https` subscription's retry budget and redrive counted from outside
//! the endpoint — one attempt plus the effective delivery policy's `numRetries` per publish, and
//! the undeliverable notification held once per publish in the dead-letter queue the
//! `RedrivePolicy` names — driven against the built binary over TLS with signed calls.
//!
//! Who holds those rules now: Amazon SNS's own `https_subscription_delivery` suite, which spans
//! the same rules over a wider table on a router it assembles in process; what the STARTED binary
//! does with an `https` subscription stays pinned beside this file by
//! [`crate::sns_verifying_https_subscriber_on_a_started_emulator`] and
//! [`crate::sns_anonymous_unsubscribe_on_a_verifying_https_subscriber`].
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
