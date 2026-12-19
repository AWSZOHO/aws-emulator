// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — moved into the crate that owns the service it drove.
//!
//! It asserted that the security group a directory's create provisions for its servers is
//! authored REACHABLE: it carries the documented inbound rules of the directory protocol
//! traffic those servers answer, each sourced from the block of the VPC they were placed in
//! rather than from a wider range, the all-traffic outbound rule Amazon EC2 mints with a new
//! group is left as it was, each of those rules is one the owner holds of its own, and revoking
//! one of them takes exactly that rule away.
//!
//! Where that rule is read now: the Directory Service crate's own `directory_security_group`
//! suite, which mounts EC2 beside that service on ONE engine — the same configuration this
//! suite built — and reads every rule back from EC2's own `DescribeSecurityGroups`,
//! `DescribeSecurityGroupRules` and `RevokeSecurityGroupIngress`, over rows spanning the
//! directory type and so the create that provisioned the group, the VPC the servers sit on and
//! therefore the block every rule is scoped to, and the blocks and order of the chosen subnets.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
