// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — merged into the suite that already pins every rule it
//! read.
//!
//! It asserted that a create placing a directory's servers in a VPC resolves the requested
//! subnets against Amazon EC2 first, so a placement whose subnets EC2 reports in ONE
//! Availability Zone is refused with the modelled `ClientException` (HTTP 400) stating that
//! rule — a different class to the one a malformed subnet id gets — while a placement EC2
//! reports in two zones is served, and a refused create stores nothing.
//!
//! Where that rule is read now: the Directory Service crate's own
//! `placement_vpc_membership` suite, which mounts the owner of VPCs and subnets beside that
//! service on one engine and builds every network through EC2's own API, sends each
//! unservable pick — including a pair EC2 reports in one zone, in both orders — through every
//! operation that places directory servers, asserting the class, the fixed sentence and that
//! nothing was stored, with servable picks of the same network as the positive control.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
