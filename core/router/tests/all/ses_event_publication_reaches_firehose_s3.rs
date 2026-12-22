// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove what a configuration set's Kinesis Data Firehose event destination MOVES: the email
//! events an accepted send produces, put as records on the stream the destination names and
//! delivered by that stream into the Amazon S3 bucket a client reads them back from — which
//! destinations of a set each event reaches, by matching event type and by `Enabled`.
//!
//! The four services that flow spans — SESv2, IAM, Firehose and Amazon S3 — are mounted on one
//! engine, and the same rows are driven over the same in-process transport, in the crate that
//! owns the surface they publish from:
//! `services/service-com-amazonaws-sesv2-simpleemailservice-v2/tests/all/
//! firehose_event_destination_delivery.rs`, whose test target links those crates alone. The
//! three peers that share SESv2's signing name are mounted beside them there, through the
//! harness that crate's `firehose_event_destination_setup_across_services` suite already states
//! once, so the routing resolution the legs depend on is still asserted against the collision it
//! is about — and the buffering half of the same rule
//! (`ses_firehose_event_destination_delivers_buffered_sends.rs`) moved with it, into the same
//! file, so the two halves now share one harness instead of a copy each.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the x86-64 link budget a release is
//! refused past: a suite a single service crate's target can run belongs in that crate.
