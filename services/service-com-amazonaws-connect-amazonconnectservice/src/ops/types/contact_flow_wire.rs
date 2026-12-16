// SPDX-License-Identifier: CC0-1.0

//! `ContactFlow`: the flow every flow read answers with.
//!
//! This is the ONE `ContactFlow` type of this crate, so what it declares is what every
//! flow read reports.
//!
//! It is declared here rather than beside the other shared shapes because AWS answers a
//! flow read with one member the published model snapshot does not declare, and that
//! snapshot is kept exactly as shipped (see `smithy-model/LOCAL-ADDITIONS.md`):
//!
//! * `IsDefault` — whether the flow is one the service provisions the instance with,
//!   carried as the WORD rather than as a JSON boolean. The snapshot declares neither
//!   the member nor anything of that name on `ContactFlow`.
//!
//! So the type is generated, like every other modelled shape, from a model file — the
//! small overlay `smithy-model/local-additions.json`, which restates the members the
//! snapshot declares with their own targets, so every length bound, pattern and enum is
//! captured exactly as the snapshot spells it, and adds that one. Nothing about the wire
//! is hand-written: the member names, the shape id and the traits all come from that
//! file.
//!
//! WHERE THIS MODULE IS DECLARED: `src/ops/types_local/mod.rs`, reached as
//! [`crate::service::types_local`]. `types/mod.rs` carries `@generated`, so a model
//! update rewrites it from the model listing only the modules the generator rendered —
//! which drops a hand-written module's `mod` line and stops the crate building. The
//! declaration therefore lives in the module the generator does not write, and the file
//! stays here beside the shapes it is rendered with. The generated `shared_types.rs`
//! re-exports the type, so `use super::types::*` in a handler resolves it exactly as it
//! resolves a rendered shape.

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// A flow as a read reports it: the snapshot's own members, plus the one it omits.
#[smithy_macros::smithy(shape = "com.amazonaws.connect#ContactFlow")]
#[derive(Debug, Clone, Default)]
pub struct ContactFlow {
    pub arn: Option<String>,
    pub id: Option<String>,
    pub name: Option<String>,
    pub r#type: Option<String>,
    pub state: Option<String>,
    pub status: Option<String>,
    pub description: Option<String>,
    pub content: Option<String>,
    pub tags: Option<std::collections::HashMap<String, String>>,
    pub flow_content_sha256: Option<String>,
    pub version: Option<i64>,
    pub version_description: Option<String>,
    pub last_modified_time: Option<::aws_smithy_types::DateTime>,
    pub last_modified_region: Option<String>,
    /// The member the snapshot does not declare: whether this is one of the flows the
    /// service provisions an instance with ([`crate::state::ContactFlowRecord::is_default`]),
    /// read off the stored flow and reported as the word rather than as a JSON boolean.
    pub is_default: Option<String>,
}
