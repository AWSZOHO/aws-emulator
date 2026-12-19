// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — already covered by the crate that owns the service it
//! drove.
//!
//! It asserted the network presence a directory really has in Amazon EC2: one domain controller
//! security group in the VPC the resolved subnets belong to, carrying the directory's own
//! identifier in its name, one network interface per resolved subnet holding an address out of
//! that subnet's own block, both reported back on the placement the directory describes, and
//! both RELEASED by `DeleteDirectory`, after which EC2 answers for each released identifier the
//! way it answers for one it holds nothing under.
//!
//! Where that rule is read now: the Directory Service crate's own placement suites, which mount
//! EC2 beside that service on ONE engine — the same configuration this suite built, reached the
//! same way, over the router both services are dispatched by — and read every value back from
//! EC2's own API. `directory_server_interfaces` drives the interfaces, their subnets, their
//! groups and their addresses, and the release of each identifier, over every create that places
//! servers (`CreateMicrosoftAD`, `CreateDirectory`, `ConnectDirectory`), subnet blocks of
//! `/24`, `/28` and `/20`, the naming order, the account's default subnets and subnets the
//! account does not hold; `directory_security_group` drives the group's identity, its VPC and
//! the placement member it is reported under; `directory_dns_addresses` drives the addresses
//! the directory serves DNS at against the interfaces the owner really holds.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
