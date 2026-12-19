// SPDX-License-Identifier: CC0-1.0

//! Reserved for a suite of this crate.
//!
//! The rule about a stack's COMPUTED network blocks — `Fn::Cidr` over the block a VPC of the
//! same template carries, and Amazon EC2 accepting each computed block for a subnet — is pinned
//! by the CloudFormation crate's own `stack_output_resolution` suite for the evaluation, and by
//! `cloudformation_getazs_tracks_the_default_subnet_set` for a declared block reaching that
//! service. Nothing is declared here: the test binary this file is compiled into is at the link
//! bound the merge gate holds it to, so no suite is added while coverage of the same rule
//! already exists.
