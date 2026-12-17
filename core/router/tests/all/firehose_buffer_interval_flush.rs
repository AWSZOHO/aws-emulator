// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — merged into the sibling that already pins every rule it
//! read.
//!
//! It published a trickle of events onto an event bus, each matched by a rule whose target is a
//! Firehose delivery stream, and read the stream's Amazon S3 destination for every published
//! event exactly once. `events_rule_firehose_trickle_rides_the_pending_flush` drives that same
//! EventBridge -> IAM -> Firehose -> Amazon S3 path and asserts the same outcome over three rows
//! — every published record delivered exactly once, nothing skipped and nothing written twice —
//! and additionally reads WHICH flush carried which arrival, over intervals, `SizeInMBs` values
//! and arrival spacings this suite did not span. `events_rule_firehose_flush_cadence_is_the_streams`
//! pins where those flushes fall, and `firehose_buffer_flush_carries_mid_interval_arrivals` pins
//! the same flush rule for a direct `PutRecord`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
