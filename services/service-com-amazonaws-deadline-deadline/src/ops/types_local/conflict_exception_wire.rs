// SPDX-License-Identifier: CC0-1.0

//! `ConflictException` as this service ANSWERS it, and the two values its `context` holds.
//!
//! The shape is declared from this crate's overlay model beside the snapshot
//! (`smithy-model/local-additions.json`), which restates the snapshot's own member list —
//! `message`, `reason`, `resourceId`, `resourceType` and `context`, under
//! `@error("client")` and `@httpError(409)` — with `ExceptionContext`'s value a
//! `Document`. The recorded 409 the worker-facing data plane answers states, under one
//! `context` entry, the LIST of statuses the call would have been accepted in, and a
//! string-valued map can hold no list at all; see `smithy-model/LOCAL-ADDITIONS.md` for
//! the whole account and for when the overlay should give way to a refreshed snapshot.
//!
//! Nothing about the wire is hand-written here: the member names, the shape id, the
//! `@required` markings and the error classification all come from that model file, read
//! by `#[smithy_macros::smithy]` exactly as every other shape of this crate is read.
//!
//! WHERE THIS MODULE IS DECLARED: `src/ops/types_local/mod.rs`, for the reason stated
//! there — `shared_types` carries `@generated` and is rewritten from the SNAPSHOT by every
//! model update, which drops a declaration that names the overlay.
#![allow(unused_imports)]

// `crate::ops::types` rather than `super::*`, because this module is declared from
// `crate::service::types_local` and re-exported from there into `types`.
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

/// "The exception which occurs when there is a conflict": the 409 this service answers when
/// the state a resource is in does not permit the call that named it.
#[smithy_macros::smithy(
    shape = "com.amazonaws.deadline#ConflictException",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct ConflictException {
    pub message: String,
    pub reason: String,
    pub resource_id: String,
    pub resource_type: String,
    /// "Information about the resources in use when the exception was thrown", keyed by
    /// this service's own key names. A `Document` per entry, so an entry can state a value
    /// of whatever shape the refusal has to report — a string for one value, a list for
    /// several ([`exception_context_text`], [`exception_context_list`]).
    pub context: Option<std::collections::HashMap<String, ::aws_smithy_types::Document>>,
}

/// One `context` entry stating a SINGLE value, such as the status a resource is in.
pub fn exception_context_text(value: &str) -> ::aws_smithy_types::Document {
    ::aws_smithy_types::Document::String(value.to_string())
}

/// One `context` entry stating SEVERAL values in the order the refusal states them, such as
/// the statuses a call would have been accepted in.
pub fn exception_context_list(values: &[&str]) -> ::aws_smithy_types::Document {
    ::aws_smithy_types::Document::Array(
        values
            .iter()
            .copied()
            .map(exception_context_text)
            .collect(),
    )
}
