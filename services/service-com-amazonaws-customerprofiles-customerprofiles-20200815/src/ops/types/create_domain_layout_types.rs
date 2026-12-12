// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `create_domain_layout` operation.
//!
//! The `@generated` marker is absent on purpose, and this file is HAND-WRITTEN at a
//! generated path: the published model snapshot beside it is kept EXACTLY as shipped, and
//! the INPUT is declared from the small overlay model `smithy-model/local-additions.json`
//! instead, because the snapshot's `LayoutType` declares fewer values than the service
//! admits (see `smithy-model/LOCAL-ADDITIONS.md`). The overlay restates this operation's
//! input against the snapshot's own target shapes, so every other part of it — the member
//! names, the bounds, the HTTP bindings, the tag map — is captured exactly as the snapshot
//! spells it, and only the layout-type value set is the service's. Nothing about the wire
//! is hand-written: the member names, the shape ids and the constraints all come from a
//! model file.
//!
//! The OUTPUT stays declared from the snapshot: an enumerated value set is a bound on what
//! a request may CARRY (the validating walk reads the input schema alone,
//! `vendor/smithy-server-runtime/src/operation.rs`), and the type this response reports is
//! the one the store kept.
//!
//! Each structure/union is declared exactly once across this service's `types/`
//! modules, and `types/mod.rs` re-exports them all.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-customerprofiles-customerprofiles-20200815.json");

/// The overlay, read again here so cargo knows this module depends on it.
///
/// `smithy_macros::smithy` reads that file during macro expansion, and a file a proc macro
/// reads is invisible to cargo's change detection: without this, an edit to the overlay
/// would leave the already-compiled declaration in place.
const _OVERLAY_MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/local-additions.json"
));

#[smithy_macros::smithy(
    shape = "com.amazonaws.customerprofiles#CreateDomainLayoutRequest",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct CreateDomainLayoutInput {
    pub domain_name: String,
    pub layout_definition_name: String,
    pub description: String,
    pub display_name: String,
    pub is_default: bool,
    pub layout_type: String,
    pub layout: String,
    pub tags: Option<std::collections::HashMap<String, String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.customerprofiles#CreateDomainLayoutResponse")]
#[derive(Debug, Clone)]
pub struct CreateDomainLayoutOutput {
    pub layout_definition_name: String,
    pub description: String,
    pub display_name: String,
    pub is_default: bool,
    pub layout_type: String,
    pub layout: String,
    pub version: String,
    pub tags: Option<std::collections::HashMap<String, String>>,
    pub created_at: ::aws_smithy_types::DateTime,
    pub last_updated_at: Option<::aws_smithy_types::DateTime>,
}

