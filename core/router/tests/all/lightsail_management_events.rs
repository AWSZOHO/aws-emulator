// SPDX-License-Identifier: CC0-1.0

//! No suite: the cover for a Lightsail call in CloudTrail event history lives in the Lightsail
//! crate, at
//! `services/service-com-amazonaws-lightsail-lightsail-20161128/tests/all/cloudtrail_management_events.rs`.
//!
//! That cover needs two services — Lightsail SERVES the call and records it, CloudTrail reads
//! the record back — so it mounts both on one engine, exactly as `core/router/src/lib.rs`
//! mounts them. It does so from the Lightsail crate, which takes the CloudTrail service as a
//! test-only dependency the way it already takes Amazon S3, because this test crate's `all`
//! binary links every service and every suite and is at the link ceiling the release is built
//! under: a suite kept here costs that budget for a cover two crates can carry themselves.
//!
//! This file carries no `mod`, no test and no helper, so it adds nothing to that binary. It
//! stays as the pointer to where the cover went, for anyone who looks for it here first.
