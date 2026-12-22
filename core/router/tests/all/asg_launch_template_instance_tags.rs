// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite whose rows the OWNING crate now carries.
//!
//! What it held — the tags an instance an Auto Scaling group launched carries because of the
//! launch-template version it was launched from: the `instance` entries of that version's
//! `TagSpecifications`, an entry for another resource type reaching the instance not at all,
//! the group's own propagating tags beside them, a propagating group tag whose key the
//! template also declares, and the version the group's selector resolved (a pinned number,
//! `$Latest` over a template that has gained a second version, and no version at all over a
//! template whose default version was moved) — needs Amazon EC2 Auto Scaling and Amazon EC2
//! and nothing else, which is exactly the pair the OWNING crate's own harness mounts on one
//! engine.
//!
//! It moved there, row for row, as
//! `services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/tests/all/launched_instance_launch_template_tag_specifications.rs`,
//! beside `.../launched_instance_launch_template_tags.rs`, which pins the two reserved tags
//! Amazon EC2 adds for a template launch (`aws:ec2launchtemplate:id` and
//! `aws:ec2launchtemplate:version`, the version as the NUMBER the launch read) over the
//! launch-source spellings a group can name a template by. Between them nothing this file
//! asserted is unasserted now, and both read the instance back through `DescribeInstances`,
//! where a client reads an instance's tags.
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
