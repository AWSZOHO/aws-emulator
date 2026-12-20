// SPDX-License-Identifier: CC0-1.0

//! What one launch-template `ClientToken` claimed, and how a replay of that token is judged.
//!
//! "Unique, case-sensitive identifier you provide to ensure the idempotency of the request"
//! (`CreateLaunchTemplateRequest$ClientToken`, and the same sentence on
//! `CreateLaunchTemplateVersion` and `ModifyLaunchTemplate`, each member carrying
//! `@idempotencyToken`): a token names the ONE request it was spent on, so a repeat of that
//! request answers with what the first one did and writes nothing, while a request carrying the
//! same token with DIFFERENT parameters is not that request at all. EC2 refuses it HTTP 400
//! [`super::IDEMPOTENT_PARAMETER_MISMATCH`] rather than applying it a second time, which is what
//! stops a retrying client minting a duplicate version or moving a template's default version
//! under itself.
//!
//! The comparison is over the WHOLE request rather than a list of members — every parameter of
//! these requests describes what they store, so any difference makes it another request — minus
//! the two members that are not part of it: the token itself, which is the same by definition,
//! and `DryRun`, which asks about a request rather than making one. A DIGEST rather than a copy
//! of the parameters ([`idempotent_request_digest`]), so the claim a token holds is a fixed
//! handful of bytes however large the request was. That digest is the generic form of the one
//! [`super::launch_parameters_digest`] takes of a launch, which calls it, so this service has ONE
//! digest of a replayed request; [`super::LaunchClaim`] is the same shape of claim for a launch's
//! token.

use crate::ops::types::{
    CreateLaunchTemplateInput, CreateLaunchTemplateVersionInput, ModifyLaunchTemplateInput,
};
use crate::scaffolded::Scaffolded;

/// What one launch-template `ClientToken` was spent on: what the request it named MINTED, and
/// the digest of the parameters it was spent with.
///
/// `Minted` is what that operation's replay has to answer with — the `LaunchTemplateId` a
/// `CreateLaunchTemplate` minted, the version number a `CreateLaunchTemplateVersion` minted, the
/// version number a `ModifyLaunchTemplate` made default — so one record carries both halves of a
/// token's claim and no reader can find the replay without the parameters it is judged against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchTemplateClaim<Minted> {
    /// What the request this token named minted, which a replay answers with.
    pub minted: Minted,
    /// [`idempotent_request_digest`] of the request it was spent on.
    pub parameters: u64,
}

/// A deterministic digest of `request`, for comparing a replayed token's request with the one the
/// token was spent on.
///
/// The request's own debug rendering is what is digested: it carries every member of the request,
/// so no member can be left out of the comparison by omission here, and a request that differs in
/// any of them digests differently. The standard library's hasher, seeded by its own default
/// rather than randomly, so the digest is a pure function of the request — the same request always
/// claims the same value, which is what makes a replay recognisable. Nothing here is a secret and
/// nothing depends on a digest being unforgeable.
///
/// The CALLER clears the members that are not part of the request's effect (the token and
/// `DryRun`); the three `…_digest` functions below do it for this service's launch-template
/// operations, and [`super::launch_parameters_digest`] does it for a launch.
#[must_use]
pub fn idempotent_request_digest(request: &impl ::std::fmt::Debug) -> u64 {
    use ::std::hash::{Hash, Hasher};

    let mut hasher = ::std::hash::DefaultHasher::new();
    format!("{request:?}").hash(&mut hasher);
    hasher.finish()
}

/// The digest of the launch template a `CreateLaunchTemplate` asks for.
#[must_use]
pub fn create_launch_template_digest(input: &CreateLaunchTemplateInput) -> u64 {
    let mut compared = input.clone();
    compared.client_token = None;
    compared.dry_run = None;
    idempotent_request_digest(&compared)
}

/// The digest of the version a `CreateLaunchTemplateVersion` asks for.
#[must_use]
pub fn create_launch_template_version_digest(input: &CreateLaunchTemplateVersionInput) -> u64 {
    let mut compared = input.clone();
    compared.client_token = None;
    compared.dry_run = None;
    idempotent_request_digest(&compared)
}

/// The digest of the modification a `ModifyLaunchTemplate` asks for.
#[must_use]
pub fn modify_launch_template_digest(input: &ModifyLaunchTemplateInput) -> u64 {
    let mut compared = input.clone();
    compared.client_token = None;
    compared.dry_run = None;
    idempotent_request_digest(&compared)
}

/// Refuse a CREATE of a launch template or of one of its versions that reuses a `ClientToken`
/// for a request that token did not name: HTTP 400 [`super::IDEMPOTENT_PARAMETER_MISMATCH`], in
/// the sentence EC2 words that refusal with for a launch-template create.
///
/// The code is the error class's and is named once for the whole service; the SENTENCE is the
/// operation's, because EC2 does not word the class the same way on every operation that takes a
/// token — a reused `CreateVolume` token is refused the clause
/// [`super::IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE`] states, a launch is refused in terms of the
/// ARGUMENTS it was replayed with ([`super::LAUNCH_IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE`]), and
/// a launch-template create is refused [`LAUNCH_TEMPLATE_CLIENT_TOKEN_REUSED_MESSAGE`]. All of
/// them state the condition and name nothing of the request: not the token, not the member that
/// differs.
#[must_use]
pub fn launch_template_idempotent_parameter_mismatch<E>() -> Scaffolded<E> {
    Scaffolded::service_error(
        super::IDEMPOTENT_PARAMETER_MISMATCH,
        400,
        LAUNCH_TEMPLATE_CLIENT_TOKEN_REUSED_MESSAGE,
    )
}

/// The message EC2 answers a launch-template CREATE that reused a `ClientToken` for another
/// request with, as the recorded refusal of a replayed `CreateLaunchTemplateVersion` token words
/// it — the wording the two creates of a launch template share, a version being created by the
/// same action on the same resource.
///
/// FIXED text end to end: it states the condition and interpolates nothing from the request, so
/// it is the whole rule rather than one run's sample. Named here so the refusal and the suites
/// that assert it cannot drift apart.
pub const LAUNCH_TEMPLATE_CLIENT_TOKEN_REUSED_MESSAGE: &str = "Client token already used before";

/// Refuse a `ModifyLaunchTemplate` that reuses a `ClientToken` for a modification that token did
/// not name: the same code with the sentence EC2 words THAT operation's refusal with
/// ([`MODIFY_LAUNCH_TEMPLATE_CLIENT_TOKEN_REUSED_MESSAGE`]).
#[must_use]
pub fn modify_launch_template_idempotent_parameter_mismatch<E>() -> Scaffolded<E> {
    Scaffolded::service_error(
        super::IDEMPOTENT_PARAMETER_MISMATCH,
        400,
        MODIFY_LAUNCH_TEMPLATE_CLIENT_TOKEN_REUSED_MESSAGE,
    )
}

/// The message EC2 answers a `ModifyLaunchTemplate` that reused a `ClientToken` for another
/// modification with, as the recorded refusal words it: a whole sentence, which is NOT how the
/// creates of the same resource word the same class.
///
/// FIXED text end to end, for the reason [`LAUNCH_TEMPLATE_CLIENT_TOKEN_REUSED_MESSAGE`] is.
pub const MODIFY_LAUNCH_TEMPLATE_CLIENT_TOKEN_REUSED_MESSAGE: &str =
    "The specified client token has already been used before.";

/// The caller-chosen bytes ONE recorded `ModifyLaunchTemplate` claim holds for as long as the
/// template it is about is stored: the token the map is keyed by, over a fixed floor for the
/// entry itself. The template id the key carries and the version number the claim holds are the
/// service's own, so they are bounded already and not counted here.
///
/// The FLOOR is what lets [`super::MAX_STORED_BYTES`] bound how many modifications can be
/// recorded: a client token is the CALLER's and may be a single byte, nothing reclaims a recorded
/// modification while the template stands, and a template may be modified any number of times, so
/// this map has no record-count ceiling the way a create's store has — the same terms
/// [`super::verified_access_group_modification_payload_bytes`] states for that resource's
/// modifications.
#[must_use]
pub fn launch_template_modification_payload_bytes(client_token: &str) -> usize {
    ::std::mem::size_of::<LaunchTemplateClaim<i64>>().saturating_add(client_token.len())
}
