// SPDX-License-Identifier: CC0-1.0

//! The `ValidationException` body a refused call answers with, declared from this
//! crate's own Smithy model with the members the service does not put on the wire kept
//! out of the shape's schema.
//!
//! WHAT IT PINS. This service refuses a request it cannot scan through a message-only
//! error channel: the recorded refusals carry a body whose only member is `message`,
//! the sentence the caller fixes the request from, under the protocol's `__type`
//! discriminator. The model declares two further members on the shape — a classifying
//! `reason` (marked `@required`) and a per-member `fields` list — and the service sends
//! neither. Declaring them `unsupported` keeps them out of the schema, and so out of the
//! body the framework writes, rather than filling a classification and a field list the
//! response does not carry: a client branching on their presence has to take the same
//! branch here as it does against the service.
//!
//! WHY IT IS DECLARED HERE. Everything about the wire still comes from the model —
//! `#[smithy_macros::smithy(shape = …)]` against the model file is what gives the shape
//! its shape id, its member names, its error class and the HTTP status the model states
//! for it, and the macro refuses a member list that does not account for every member
//! the model declares. What this module adds is only WHERE the declaration lives: the
//! rendered `types/<operation>_types.rs` modules carry `@generated` and are rewritten
//! from the model by every model update, which is exactly what dropped the member
//! decision the last time the model was refreshed. A module the generator does not write
//! keeps it. The rendered module still declares the shape as the model states it; the
//! handler imports THIS one by name, which shadows the glob re-export.
//!
//! The module is reached as [`crate::service::types_local`]; see that module for why its
//! `mod` line cannot live in `types/mod.rs` either.

smithy_macros::smithy_model!("smithy-model/com-amazonaws-inspectorscan-inspectorscan.json");

/// "The request has failed validation due to missing required fields or having invalid
/// inputs." Client error, HTTP 400, carrying the sentence alone.
///
/// `reason` and `fields` are `unsupported = [..]` rather than declared, for the reason
/// this module states: the service answers a refusal with `message` and nothing else.
#[smithy_macros::smithy(
    shape = "com.amazonaws.inspectorscan#ValidationException",
    unsupported = ["reason", "fields"]
)]
#[derive(Debug, Clone, Default)]
pub struct ValidationException {
    pub message: String,
}
