// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule a sibling
//! already pins in process, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: the CloudTrail management-event fan-out — every control-plane call the account
//! serves also published onto the Region's default event bus while a trail logs that call's
//! read/write class, and handed to each rule whose pattern matches it — driven against the built
//! binary over TLS with signed calls.
//!
//! Who holds that rule now: [`crate::cloudtrail_dynamodb_api_call_events`], which spans what it
//! generalises over on a router built inside the test process.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
