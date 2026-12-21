// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `update_access_control` operation.
//!
//! Hand-authored for the reason `access_control_shapes` states, and declared from
//! `src/ops/types_local/mod.rs` beside it. Each structure/union of this service is
//! declared exactly once.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-amplifygen3-omega.json");

#[smithy_macros::smithy(shape = "com.amazonaws.amplifygen3#UpdateAccessControlRequest")]
#[derive(Debug, Clone, Default)]
pub struct UpdateAccessControlInput {
    pub app_name: String,
    pub environment_name: String,
    pub scope: Option<String>,
    pub rule: Option<AccessControlRule>,
    pub client_token: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.amplifygen3#UpdateAccessControlResponse")]
#[derive(Debug, Clone, Default)]
pub struct UpdateAccessControlOutput {
    pub status: String,
    pub status_reason: Option<String>,
}
