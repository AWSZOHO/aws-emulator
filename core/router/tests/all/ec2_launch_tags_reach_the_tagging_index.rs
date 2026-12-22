// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It pinned that every EC2 resource the account tagged — through a create's own
//! `TagSpecifications` and through a launch's — is a row of the Resource Groups Tagging
//! index, over a router carrying those two services on one engine. They are the two the
//! tagging API's own crate already links, because that crate resolves and projects an `ec2`
//! ARN against that service's state, so the suite needed none of the other service crates this
//! crate's one integration-test target links, whose compiled code has to stay inside the link
//! budget. It now runs unchanged at
//! `services/service-com-amazonaws-resourcegroupstaggingapi-resourcegroupstaggingapi-20170126/tests/all/ec2_launch_tags_reach_the_tagging_index.rs`.
