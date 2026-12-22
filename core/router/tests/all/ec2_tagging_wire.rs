// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It held the harness the suites crossing Amazon EC2 and the Resource Groups Tagging API
//! share — the router carrying both services over one engine, the two wires they speak, the
//! ARN form EC2 mints and the readings of each service's own tag report. Both of those suites
//! now live in the tagging API's OWN crate, which links Amazon EC2 as a dependency of its
//! per-ARN resolution, so the harness moved with them to
//! `services/service-com-amazonaws-resourcegroupstaggingapi-resourcegroupstaggingapi-20170126/tests/all/ec2_tagging_wire.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
