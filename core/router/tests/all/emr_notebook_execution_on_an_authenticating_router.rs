// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It ran a headless Amazon EMR notebook execution on a router that VERIFIES request
//! signatures. Its own header named what already holds its rule — an execution's end is what
//! running its notebook answered, `FINISHED` with the executed notebook stored at the
//! `OutputNotebookS3Location` the request named and `FAILED` with the engine's own exception
//! for a notebook whose cell raised — which
//! [`super::emr_notebook_execution_runs_its_s3_notebook`] tables over the same rows. The axis
//! this file alone added was the authenticating router.
//!
//! That axis is one rule of the EMULATOR rather than of this service — a read or a write a
//! handler makes through the emulator's own callback, including one made with no request of
//! the client's in flight, is accepted by a router that authenticates every request — and
//! this directory re-drove it once per service. The suites that keep it are
//! [`super::sfn_execution_status_change_on_an_authenticating_router`], whose rows cover both
//! the request-driven callback and the clock-owed one,
//! [`super::alarm_state_change_reaches_its_queue_on_the_assembled_router`] and
//! [`super::rds_s3_export_grant_on_an_authenticating_router`], where a refusal rests on the
//! in-process probe's answer arriving at all, with [`super::boot_serve`] for the served front
//! door itself. This file was another copy of that axis whose own rule a sibling already
//! pins, so it is a copy that goes.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget the x86-64
//! release is measured against; the next change able to remove a path should delete it.
