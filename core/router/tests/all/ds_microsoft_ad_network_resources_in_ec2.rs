// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — already covered by the crate that owns the service it
//! drove.
//!
//! It asserted that a Managed Microsoft AD's create provisions ONE security group for its
//! controllers in the VPC of the resolved subnets and ONE network interface per chosen subnet,
//! each holding an address out of that subnet's own block, and that the directory reports those
//! very resources back on `DirectoryVpcSettingsDescription$SecurityGroupId` and
//! `DirectoryDescription$DnsIpAddrs`.
//!
//! Where that rule is read now: the Directory Service crate's own placement suites, which mount
//! EC2 beside that service on ONE engine — the same configuration this suite built — and read
//! every value back from EC2's own API: `directory_server_interfaces` over the interfaces, their
//! subnets and their addresses (subnet blocks `/24`, `/28` and `/20`, every create that places
//! servers, the naming order, the account's default subnets and subnets the account does not
//! hold), `directory_security_group` over the group's identity, its VPC and its authored rules,
//! and `directory_dns_addresses` over the addresses the directory serves DNS at.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
