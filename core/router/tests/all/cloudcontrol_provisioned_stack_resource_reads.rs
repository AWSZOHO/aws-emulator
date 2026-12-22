// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — merged into the suites that already pin every rule it
//! read.
//!
//! It read whether CloudFormation's three RESOURCE reads agree about the stack a Cloud Control
//! `CreateResource` provisions. Both halves of that are pinned where they are owned: that
//! `DescribeStackResource`, `DescribeStackResources` and `ListStackResources` are one stored
//! record seen three ways is read by the CloudFormation crate's own suites over a far wider
//! table of resources and statuses (`drift_and_resource_reads`,
//! `rolled_back_resource_keeps_its_physical_id`, `failed_resource_status_reason`,
//! `refused_delete_resource_views`, `list_stack_resources`), and the Cloud Control LIFECYCLE
//! this walk rode on — the create answered in a non-terminal status, the gate that holds it
//! open, the release, the model the completed request reports and the delete CloudFormation
//! carries out — is read by the Cloud Control crate's own `cloudformation_stack_provisioning`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
