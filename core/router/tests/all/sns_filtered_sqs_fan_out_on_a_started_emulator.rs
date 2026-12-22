// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule a sibling
//! already pins in process, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: a subscription's `FilterPolicy` deciding one message's delivery at the instant
//! it is published — a rejected message never queued, re-evaluated or replayed, and a widened
//! policy governing only the publishes after it — driven against the built binary with every
//! call signed and verified.
//!
//! Who holds that rule now:
//! [`crate::sns_widened_filter_policy_admits_the_publishes_that_follow`], over the same table of
//! message properties, published values and widenings, on a router it assembles in process; that
//! Amazon SNS reaches a queue as its own service principal against the queue's policy is pinned
//! beside it by [`crate::s3_notification_delivery_follows_the_destination_grant`].
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
