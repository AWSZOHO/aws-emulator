// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite whose rows the OWNING crate now carries.
//!
//! What it held — the security groups an instance an Auto Scaling group launched comes up in:
//! the groups of the PRIMARY network interface the launch-template version declares (whatever
//! order the interfaces are listed in, one group or two), the version's own `SecurityGroupIds`
//! and `SecurityGroups` where it declares them there instead, the VPC's default group for a
//! version that declares none, and the same through the launch template of a
//! `MixedInstancesPolicy` — needs Amazon EC2 Auto Scaling and Amazon EC2 and nothing else,
//! which is exactly the pair the OWNING crate's own harness mounts on one engine.
//!
//! It moved there, row for row and assertion for assertion, as
//! `services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/tests/all/launch_template_instance_security_groups.rs`,
//! where every id it compares is still one Amazon EC2 minted — the groups through
//! `CreateSecurityGroup`, the VPC's default group through that service's own filters — and the
//! instance is still read back through `DescribeInstances`. So nothing this file asserted is
//! unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A suite that needs one service's own pair of stores belongs in that service's
//! test binary, which no such limit bounds.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
