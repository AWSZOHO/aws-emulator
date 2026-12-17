// SPDX-License-Identifier: CC0-1.0

//! `TokenData`: one refresh token as this service reports it.
//!
//! This is the ONE `TokenData` type of this crate — the shape `ListTokens`
//! answers with — so what it declares is what every token entry on the wire
//! carries.
//!
//! It is declared here rather than beside the other `list_tokens` shapes because
//! AWS answers with one member the published model snapshot does not declare,
//! and that snapshot is kept as shipped (see `smithy-model/LOCAL-ADDITIONS.md`):
//!
//! * `CreationTime` — the instant a token was created, which AWS reports on
//!   every token it lists. The snapshot declares no such member, so the creation
//!   instant this service already stores for every token could not reach the
//!   wire.
//!
//! So the type is generated, like every other modelled shape, from a model file
//! — the small overlay `smithy-model/local-additions.json`, which restates the
//! seven members the snapshot declares, with their own targets so every length
//! bound and pattern is captured exactly as the snapshot spells it, and adds the
//! eighth. Nothing about the wire is hand-written: the member names, the shape
//! id and the constraints all come from that file.
//!
//! `tests/all/refresh_token_members.rs` pins the member on the wire and the
//! snapshot's own member list, which this declaration must cover in full.
//!
//! WHERE THIS MODULE IS DECLARED: `src/ops/types_local/mod.rs`, reached as
//! [`crate::service::types_local`]. `types/mod.rs` carries `@generated`, so a
//! model update rewrites it from the model and lists only the modules the
//! generator rendered — which drops a hand-authored module's `mod` line and
//! stops the crate building. The declaration therefore lives in the module the
//! generator does not write, and the file stays here beside the shapes it is
//! rendered with.
#![allow(unused_imports)]

// Reached by their absolute path rather than through `super`, because this
// module is declared from `crate::service::types_local` (the module a model
// update does not rewrite) rather than from the generated `types/mod.rs`.
use crate::ops::types::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// The overlay, read again here so cargo knows this module depends on it.
///
/// `smithy_model!` reads that file during macro expansion, and a file a proc macro
/// reads is invisible to cargo's change detection: without this, an edit to the
/// overlay would leave the already-compiled declaration — and the constraints it
/// carries — in place. `include_str!` is the read cargo does see.
const _OVERLAY_MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/local-additions.json"
));

#[smithy_macros::smithy(shape = "com.amazonaws.licensemanager#TokenData")]
#[derive(Debug, Clone, Default)]
pub struct TokenData {
    pub token_id: Option<String>,
    pub token_type: Option<String>,
    pub license_arn: Option<String>,
    pub expiration_time: Option<String>,
    pub token_properties: Option<Vec<String>>,
    pub role_arns: Option<Vec<String>>,
    pub status: Option<String>,
    /// The member the snapshot does not declare: the instant this token was
    /// created, in the same ISO8601-UTC form the modelled `ExpirationTime`
    /// carries.
    pub creation_time: Option<String>,
}
