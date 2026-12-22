// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED into the crate that makes the calls it is
//! about.
//!
//! What it held — renaming a CloudFormation-provisioned `AWS::Logs::LogGroup`, the replacement
//! that rename requires, and the children re-created under the group now declared — needs TWO
//! services, CloudFormation and Amazon CloudWatch Logs, and the CloudFormation crate's own test
//! target mounts both on one engine (`logs_and_iot_resources.rs` and
//! `logs_group_children_resources.rs` beside it do exactly that). So it now lives there, as
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/logs_group_rename_replacement.rs`,
//! with every row, every expected value and every assertion it had.
//!
//! Why it is empty here: this crate's one integration-test target links every service crate of
//! the workspace, and the x86-64 release refuses to link a binary whose code reaches further
//! than the limit the merge gate measures — a binary that does not link blocks every release.
//! A suite whose services the OWNING crate already links costs this target its whole reach and
//! buys it nothing, so it belongs in that crate's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
