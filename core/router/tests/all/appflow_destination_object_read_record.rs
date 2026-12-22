// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests, as
//! `services/service-com-amazonaws-appflow-sandstoneconfigurationservicelambda/tests/all/\
//! destination_object_read_record.rs`.
//!
//! It drove an Amazon AppFlow flow run and read the object that run wrote back out of Amazon
//! S3 — both of them crates the AppFlow crate already depends on and already mounts in its own
//! suites — so it needed no service this crate alone assembles. This crate's one
//! integration-test target links every service crate, and its compiled code has to stay inside
//! the link budget, so a suite that needs none of that assembly belongs beside the service it
//! drives.
