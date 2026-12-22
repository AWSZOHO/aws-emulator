// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It pinned that an Amazon EC2 ARN whose resource that service no longer holds is a
//! PER-RESOURCE failure of the Resource Groups Tagging API carrying that service's own
//! refusal, over a router carrying those two services on one engine — the two the tagging
//! API's own crate already links, because that crate resolves an `ec2` ARN against that
//! service's state. The suite therefore needed none of the other service crates this crate's
//! one integration-test target links, whose compiled code has to stay inside the link budget,
//! and now runs unchanged at
//! `services/service-com-amazonaws-resourcegroupstaggingapi-resourcegroupstaggingapi-20170126/tests/all/ec2_absent_arns_fail_per_resource_in_the_tagging_api.rs`,
//! beside the suite that pins the same per-resource rule for Amazon CloudWatch.
