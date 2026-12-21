// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `get_access_control` operation.
//!
//! Hand-authored for the reason `access_control_shapes` states, and declared from
//! `src/ops/types_local/mod.rs` beside it. Each structure/union of this service is
//! declared exactly once.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-amplifygen3-omega.json");

#[smithy_macros::smithy(shape = "com.amazonaws.amplifygen3#GetAccessControlRequest")]
#[derive(Debug, Clone, Default)]
pub struct GetAccessControlInput {
    pub app_name: String,
    pub environment_name: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.amplifygen3#GetAccessControlResponse")]
#[derive(Debug, Clone)]
pub struct GetAccessControlOutput {
    pub app_name: String,
    pub environment_name: String,
    pub provider_type: Option<String>,
    pub scope: Option<String>,
    pub rule: Option<AccessControlRule>,
    pub status: String,
    pub status_reason: Option<String>,
    pub enabled_at: Option<::aws_smithy_types::DateTime>,
    pub updated_at: Option<::aws_smithy_types::DateTime>,
}
