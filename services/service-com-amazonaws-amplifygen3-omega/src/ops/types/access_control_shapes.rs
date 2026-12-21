// SPDX-License-Identifier: CC0-1.0

//! The shapes an environment's access control configuration is exchanged in, reached by
//! more than one of the access-control operations.
//!
//! Hand-authored: the scaffold op-stub generator declines `EnableAccessControl`,
//! `GetAccessControl`, `ListAccessControls` and `UpdateAccessControl`
//! (`src/ops/SKIPPED_STUBS.md`) because the `AccessControlRule` they carry has a member
//! targeting the Smithy prelude shape `smithy.api#Unit`, which the model snapshot's JSON
//! AST does not serialize. Everything here is still RENDERED from a model file by
//! `#[smithy_macros::smithy]` exactly as the scaffold renders its siblings — member names,
//! shape ids, member order and constraints all come from a model, and no schema or codec is
//! written out here. The union alone names the overlay model that restates it
//! (`smithy-model/LOCAL-ADDITIONS.md`).
//!
//! Declared from `src/ops/types_local/mod.rs`, not from the `@generated` `types/mod.rs`:
//! see that file.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-amplifygen3-omega.json");

/// `smithy.api#Unit`: the structure with no members, which on the wire is the empty object
/// the `AnyAuthenticatedUser` arm of [`AccessControlRule`] carries
/// (`{"AnyAuthenticatedUser": {}}`).
#[smithy_macros::smithy(
    shape = "smithy.api#Unit",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UnitStructure;

/// `AccessControlRule`: "A rule that determines which authenticated users can access
/// deployments that require sign-in."
#[smithy_macros::smithy(
    shape = "com.amazonaws.amplifygen3#AccessControlRule",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone)]
pub enum AccessControlRule {
    /// "Admits any user who signs in successfully." — the arm whose target is
    /// `smithy.api#Unit`.
    AnyAuthenticatedUser(UnitStructure),
    /// "Admits users whose token claims match the specified conditions."
    UserClaims(Vec<AccessRuleCondition>),
}

/// `AccessRuleCondition`: "A condition that a user's claims must satisfy to be granted
/// access."
#[smithy_macros::smithy(shape = "com.amazonaws.amplifygen3#AccessRuleCondition")]
#[derive(Debug, Clone, Default)]
pub struct AccessRuleCondition {
    pub key: String,
    pub operator: Option<String>,
    pub value: String,
}
