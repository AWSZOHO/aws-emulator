// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `update_domain_layout` operation.
//!
//! The `@generated` marker is absent on purpose, and this file is HAND-WRITTEN at a
//! generated path, for the reason `create_domain_layout_types.rs` states: the INPUT is
//! declared from the overlay model `smithy-model/local-additions.json`, whose `LayoutType`
//! carries the value set the service admits, while the snapshot declares fewer (see
//! `smithy-model/LOCAL-ADDITIONS.md`). An edit and a create therefore admit ONE set of
//! layout types, because both are declared from the same file.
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
    shape = "com.amazonaws.customerprofiles#UpdateDomainLayoutRequest",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct UpdateDomainLayoutInput {
    pub domain_name: String,
    pub layout_definition_name: String,
    pub description: Option<String>,
    pub display_name: Option<String>,
    pub is_default: bool,
    pub layout_type: Option<String>,
    pub layout: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.customerprofiles#UpdateDomainLayoutResponse")]
#[derive(Debug, Clone, Default)]
pub struct UpdateDomainLayoutOutput {
    pub layout_definition_name: Option<String>,
    pub description: Option<String>,
    pub display_name: Option<String>,
    pub is_default: bool,
    pub layout_type: Option<String>,
    pub layout: Option<String>,
    pub version: Option<String>,
    pub created_at: Option<::aws_smithy_types::DateTime>,
    pub last_updated_at: Option<::aws_smithy_types::DateTime>,
    pub tags: Option<std::collections::HashMap<String, String>>,
}

