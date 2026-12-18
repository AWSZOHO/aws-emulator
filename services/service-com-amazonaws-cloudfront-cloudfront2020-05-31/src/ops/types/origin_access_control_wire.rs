// SPDX-License-Identifier: CC0-1.0

//! The origin access control shapes carrying an `OriginAccessControlOriginType`, declared
//! from this crate's own overlay model.
//!
//! The `@generated` marker is absent on purpose, and these declarations are hand-written at a
//! generated path: the published model snapshot in `smithy-model/` is kept EXACTLY as shipped,
//! and the one shape whose published value set is not the one the service admits —
//! `OriginAccessControlOriginTypes`, which the snapshot declares without the API Gateway
//! origin type the service accepts — is declared from the small overlay model
//! `smithy-model/local-additions.json` instead (see `smithy-model/LOCAL-ADDITIONS.md`).
//!
//! The overlay restates both structures against the snapshot's own target shapes, so every
//! other part of them — the member names, their targets, the `@required` traits, the two
//! other enums' values — is captured exactly as the snapshot spells it, and only the origin
//! type's value set is the service's. Nothing about the wire is hand-written: the member
//! names, the shape ids and the constraints all come from a model file.
//!
//! The configuration a create or an update SUBMITS and the summary a listing REPORTS are
//! declared from the SAME file, so the origin types a request may carry and the ones an
//! answer reports can never be two different sets.
//!
//! Each structure/union is declared exactly once across this service's `types/` modules, and
//! the generated `shared_types.rs` re-exports them, so `use super::types::*` in a handler
//! resolves them exactly as it resolves a rendered shape.
//!
//! WHERE THIS MODULE IS DECLARED: `src/ops/types_local/mod.rs`, reached as
//! [`crate::service::types_local`]. `types/mod.rs` carries `@generated`, so a model update
//! rewrites it listing only the modules the generator rendered, which drops a hand-written
//! module's `mod` line; the declaration therefore lives in the module the generator does not
//! write, and the file stays here beside the shapes it is rendered with.
#![allow(unused_imports)]

use crate::ops::types::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json");

/// The configuration an origin access control IS: submitted whole by
/// `CreateOriginAccessControl` and `UpdateOriginAccessControl`, and reported by both reads of
/// a control. Declared from the overlay model — its origin type member targets the enum the
/// snapshot declares short (see the module docs).
#[smithy_macros::smithy(
    shape = "com.amazonaws.cloudfront#OriginAccessControlConfig",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct OriginAccessControlConfig {
    pub name: String,
    pub description: Option<String>,
    pub signing_protocol: String,
    pub signing_behavior: String,
    pub origin_access_control_origin_type: String,
}

/// The summary `ListOriginAccessControls` reports one stored control as, declared from the
/// overlay for the same reason as the configuration: the origin type it reports is one of the
/// set a configuration may carry.
#[smithy_macros::smithy(
    shape = "com.amazonaws.cloudfront#OriginAccessControlSummary",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct OriginAccessControlSummary {
    pub id: String,
    pub description: String,
    pub name: String,
    pub signing_protocol: String,
    pub signing_behavior: String,
    pub origin_access_control_origin_type: String,
}

/// The values the overlay's `OriginAccessControlOriginTypes` enum declares, in the form every
/// generated enum value list takes — the catalogue a configured origin type is admitted from
/// and reported out of.
///
/// Written out here because the shape is declared in the overlay rather than in the snapshot:
/// the PUBLISHED snapshot declares four values and not the API Gateway origin type this
/// service admits beside them, which is the whole reason the overlay stands (see
/// `smithy-model/LOCAL-ADDITIONS.md`). The rendered catalogue beside the shared shapes
/// ([`ORIGIN_ACCESS_CONTROL_ORIGIN_TYPES_VALUES`](crate::ops::types::shared_types::ORIGIN_ACCESS_CONTROL_ORIGIN_TYPES_VALUES))
/// is not that declaration: the scaffold renders it with this crate's overlay models applied,
/// so it already lists five values while the snapshot in `smithy-model/` lists four. What the
/// overlay is retired against is therefore the SNAPSHOT's own declaration, which
/// `tests/all/origin_access_control_origin_type_set.rs` reads straight out of the model file;
/// that suite also checks this list against the overlay file itself.
pub const ADMITTED_ORIGIN_ACCESS_CONTROL_ORIGIN_TYPES: &[&str] = &[
    "execute-api",
    "lambda",
    "mediapackagev2",
    "mediastore",
    "s3",
];
