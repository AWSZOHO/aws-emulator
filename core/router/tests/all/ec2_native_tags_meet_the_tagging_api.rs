// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It pinned that a tag the Resource Groups Tagging API writes onto an Amazon EC2 ARN is that
//! resource's OWN EC2 tag, over a router carrying those two services on one engine — the two
//! the tagging API's own crate already links, because that crate resolves an `ec2` ARN against
//! that service's state. The suite therefore needed none of the other service crates this
//! crate's one integration-test target links, whose compiled code has to stay inside the link
//! budget, and now runs unchanged at
//! `services/service-com-amazonaws-resourcegroupstaggingapi-resourcegroupstaggingapi-20170126/tests/all/ec2_native_tags_meet_the_tagging_api.rs`.
