// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It read a Kinesis-sourced Amazon Data Firehose stream's retrieval on a router that
//! VERIFIES request signatures. Its own header named what already holds its rule — a stream
//! fed by a Kinesis data stream retrieves under the role its source configuration names, an
//! attempt that role may not make delivers nothing and is reported as one event carrying
//! `errorCode` `Kinesis.AccessDenied` in the log group and stream the destination's
//! `CloudWatchLoggingOptions` name, and a grant added in place makes the next attempt deliver
//! — which the Firehose crate's own `kinesis_source_read_refusal.rs` tables over the same
//! rows. The axis this file alone added was the authenticating router.
//!
//! That axis is one rule of the EMULATOR rather than of this service — an authorization
//! question a handler puts over the emulator's own callback from a task that outlives the
//! request which created the resource is signed and verified like any other — and this
//! directory re-drove it once per service. The suites that keep it are
//! [`super::sfn_execution_status_change_on_an_authenticating_router`], whose rows cover both
//! the request-driven callback and the clock-owed one,
//! [`super::alarm_state_change_reaches_its_queue_on_the_assembled_router`] and
//! [`super::rds_s3_export_grant_on_an_authenticating_router`], where a refusal rests on the
//! in-process probe's answer arriving at all, with [`super::boot_serve`] for the served front
//! door itself. This file was another copy of that axis whose own rule a service suite
//! already pins, so it is a copy that goes.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget the x86-64
//! release is measured against; the next change able to remove a path should delete it.
