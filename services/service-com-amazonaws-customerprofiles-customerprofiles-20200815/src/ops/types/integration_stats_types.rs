// SPDX-License-Identifier: CC0-1.0

//! `GetIntegration`'s response and the `IntegrationStats` structure it reports.
//!
//! These are declared here rather than beside the operation's other shapes because AWS
//! answers a read of one integration with a top-level `Stats` object the published model
//! snapshot declares nowhere, and that snapshot is kept as shipped (see
//! `smithy-model/LOCAL-ADDITIONS.md`):
//!
//! * `GetIntegrationResponse$Stats` — recorded in the `simparity-wire-aws-v1` wire fixtures'
//!   `GetIntegration` body, carrying `PendingIngestionObjectCount` at 0 for an integration of
//!   a domain with nothing queued. The snapshot declares the twelve members beside it and
//!   not this one.
//!
//! So both types are generated, like every other modelled shape, from a model file — the
//! small overlay `smithy-model/local-additions.json`, which restates the twelve members the
//! snapshot declares for the response, with their own targets and traits, and adds the
//! thirteenth. Nothing about the wire is hand-written: the member names, the shape ids and
//! the default all come from that file.
//!
//! `tests/all/integration_stats_local_member.rs` pins both halves: the counter on the wire,
//! and the overlay against the snapshot's own declaration of the response, which this one
//! must restate in full.
//!
//! Because this module is not rendered from the published snapshot, its `mod` line lives in
//! `src/ops/types_local/mod.rs` rather than in the `@generated` `types/mod.rs` a model
//! update rewrites, and it is re-exported from there into `types`.
#![allow(unused_imports)]

use crate::ops::types::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// The overlay, read again here so cargo knows this module depends on it.
///
/// `smithy_model!` reads that file during macro expansion, and a file a proc macro reads is
/// invisible to cargo's change detection: without this, an edit to the overlay would leave
/// the already-compiled declaration in place. `include_str!` is the read cargo does see.
const _OVERLAY_MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/local-additions.json"
));

/// The statistics a read of ONE integration reports, which the snapshot declares nowhere.
///
/// It carries the counter of what that integration's domain still owes an ingest, so a
/// client polling an integration for its backlog reads a number rather than an absence.
#[smithy_macros::smithy(shape = "com.amazonaws.customerprofiles#IntegrationStats")]
#[derive(Debug, Clone, Default)]
pub struct IntegrationStats {
    /// The objects handed to the domain this integration ingests into that have not been
    /// ingested yet. Like the counters of `DomainStats`, a count that is always reported
    /// and 0 when there is nothing to count.
    pub pending_ingestion_object_count: i64,
}

/// `GetIntegration`'s response: the stored integration, and the `Stats` AWS reports beside
/// it.
#[smithy_macros::smithy(shape = "com.amazonaws.customerprofiles#GetIntegrationResponse")]
#[derive(Debug, Clone)]
pub struct GetIntegrationOutput {
    pub domain_name: String,
    pub uri: String,
    pub object_type_name: Option<String>,
    pub created_at: ::aws_smithy_types::DateTime,
    pub last_updated_at: ::aws_smithy_types::DateTime,
    pub tags: Option<std::collections::HashMap<String, String>>,
    pub object_type_names: Option<std::collections::HashMap<String, String>>,
    pub workflow_id: Option<String>,
    pub is_unstructured: Option<bool>,
    pub role_arn: Option<String>,
    pub event_trigger_names: Option<Vec<String>>,
    pub scope: Option<String>,
    /// The counters the read reports beside the record, declared from the overlay.
    pub stats: Option<IntegrationStats>,
}
