// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `list_access_controls` operation.
//!
//! Hand-authored for the reason `access_control_shapes` states, and declared from
//! `src/ops/types_local/mod.rs` beside it. Each structure/union of this service is
//! declared exactly once.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-amplifygen3-omega.json");

#[smithy_macros::smithy(shape = "com.amazonaws.amplifygen3#ListAccessControlsRequest")]
#[derive(Debug, Clone, Default)]
pub struct ListAccessControlsInput {
    pub app_name: String,
    pub max_results: Option<i32>,
    pub next_token: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.amplifygen3#ListAccessControlsResponse")]
#[derive(Debug, Clone, Default)]
pub struct ListAccessControlsOutput {
    pub access_controls: Vec<AccessControlSummary>,
    pub next_token: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.amplifygen3#AccessControlSummary")]
#[derive(Debug, Clone)]
pub struct AccessControlSummary {
    pub environment_name: String,
    pub provider_type: Option<String>,
    pub scope: Option<String>,
    pub rule: Option<AccessControlRule>,
    pub status: String,
    pub enabled_at: Option<::aws_smithy_types::DateTime>,
}
