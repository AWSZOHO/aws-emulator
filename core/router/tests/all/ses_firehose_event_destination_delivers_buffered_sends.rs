// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the delivery half of the Firehose event-destination rule: several sends made
//! through one configuration set inside its stream's buffering interval ALL reach the stream's
//! Amazon S3 destination, one event document per send on a line of its own, whatever
//! `BufferingHints` the stream was created with.
//!
//! The four services that flow spans — SESv2, IAM, Firehose and Amazon S3 — are mounted on one
//! engine, and the same rows are driven over the same in-process transport, in the crate that
//! owns the surface they publish from:
//! `services/service-com-amazonaws-sesv2-simpleemailservice-v2/tests/all/
//! firehose_event_destination_delivery.rs`, whose test target links those crates alone. The
//! publication half it was written beside
//! (`ses_event_publication_reaches_firehose_s3.rs`) moved into that same file, so the two
//! halves share one harness there instead of carrying a copy each.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the x86-64 link budget a release is
//! refused past: a suite a single service crate's target can run belongs in that crate.
