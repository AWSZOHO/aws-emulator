// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It drove STANDARD LOGGING v2 into a Firehose delivery destination whose stream asked to hold
//! its records for MINUTES, to show that such a window holds up nothing but the destination that
//! asked for it. The rules it rests on are read by the suites that own them:
//! [`crate::cloudfront_logging_v2_reaches_a_buffered_firehose_destination`] drives the same
//! pipeline over the buffering windows a case can wait out (whose harness this file reused),
//! [`crate::cloudfront_access_log_projections_join_across_destination_kinds`] pins that every
//! destination of one source is served independently and that the copies of one request's record
//! join across destination kinds, and the firehose crate's own `buffering_hints` suite pins the
//! window rule on a producer's puts. What this file held was those rules driven once more with a
//! window longer than any consumer waits.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release.
