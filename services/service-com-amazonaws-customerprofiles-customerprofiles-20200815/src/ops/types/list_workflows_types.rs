// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `list_workflows` operation.
//!
//! The `@generated` marker is absent on purpose, and this file is HAND-WRITTEN at a
//! generated path, for the reason `create_domain_layout_types.rs` states: the INPUT is
//! declared from the overlay model `smithy-model/local-additions.json`, whose `WorkflowType`
//! carries the value set the service admits as a filter, while the snapshot declares fewer
//! (see `smithy-model/LOCAL-ADDITIONS.md`).
//!
//! Each structure/union is declared exactly once across this service's `types/`
//! modules, and `types/mod.rs` re-exports them all.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-customerprofiles-customerprofiles-20200815.json");

/// The overlay, read again here so cargo knows this module depends on it (see
/// `create_domain_layout_types.rs`).
const _OVERLAY_MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/local-additions.json"
));

#[smithy_macros::smithy(
    shape = "com.amazonaws.customerprofiles#ListWorkflowsRequest",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct ListWorkflowsInput {
    pub domain_name: String,
    pub workflow_type: Option<String>,
    pub status: Option<String>,
    pub query_start_date: Option<::aws_smithy_types::DateTime>,
    pub query_end_date: Option<::aws_smithy_types::DateTime>,
    pub next_token: Option<String>,
    pub max_results: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.customerprofiles#ListWorkflowsResponse")]
#[derive(Debug, Clone, Default)]
pub struct ListWorkflowsOutput {
    pub items: Option<Vec<ListWorkflowsItem>>,
    pub next_token: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.customerprofiles#ListWorkflowsItem")]
#[derive(Debug, Clone)]
pub struct ListWorkflowsItem {
    pub workflow_type: String,
    pub workflow_id: String,
    pub status: String,
    pub status_description: String,
    pub created_at: ::aws_smithy_types::DateTime,
    pub last_updated_at: ::aws_smithy_types::DateTime,
}

