// SPDX-License-Identifier: CC0-1.0

//! Reserved for a suite of this crate.
//!
//! The rule about what `Fn::GetAZs` resolves to for a deployment — the zones the ACCOUNT holds
//! a default subnet in, read from Amazon EC2 where the template deploys, and a selection past
//! the end of that list refusing the deployment — is driven through both services by the
//! CloudFormation crate's own `getazs_tracks_the_default_subnet_set` suite, whose test target
//! mounts Amazon EC2 beside CloudFormation on one engine. Nothing is declared here: the test
//! binary this file is compiled into is at the link bound the merge gate holds it to, so a suite
//! that another target can carry is carried there.
