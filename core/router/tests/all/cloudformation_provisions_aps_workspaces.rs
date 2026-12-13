// SPDX-License-Identifier: CC0-1.0

//! The suite that deploys a stack declaring the Amazon Managed Service for Prometheus resource
//! types lives in the CloudFormation crate's own test target, as
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/aps_provisioning.rs`:
//! that target mounts the owning service beside CloudFormation (its `tests/all/harness.rs`
//! registers it), so the two crates the rule needs are both there.
//!
//! It is not here because this binary links every service crate and every suite of this
//! directory, and it is the one binary this project's link bound applies to: a suite a service
//! crate's own target can run belongs in that target. Nothing of the suite is lost — the rows,
//! the reads through the owning service's own wire and the refusal cases are all in that file.
