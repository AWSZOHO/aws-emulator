// SPDX-License-Identifier: CC0-1.0

//! Whether CodeBuild could assume the service role a request hands it — the question every
//! operation that STORES a project's role, or starts a build under one, asks of IAM before
//! it persists anything.
//!
//! A project RUNS AS its service role: "The ARN of the IAM role that enables CodeBuild to
//! interact with dependent Amazon Web Services services on behalf of the Amazon Web Services
//! account". So a role this account does not hold, and one whose trust policy does not admit
//! this service ([`super::SERVICE_PRINCIPAL`]), is a role CodeBuild could never assume, and
//! the request that names it is refused with the modelled `InvalidInputException` rather than
//! persisted — the failure AWS reports at configuration time instead of deferring it to every
//! future build.
//!
//! The question itself is the workspace's one reading of a caller-supplied role
//! (`service_common::iam_role`): which role of this account the value names, the in-process
//! `GetRole`, and the trust-policy reading. The sentence the refusal carries is this service's
//! one recorded sentence for a role it cannot assume
//! ([`super::UNASSUMABLE_SERVICE_ROLE_MESSAGE`]) — wholly fixed text, naming neither the role
//! nor anything else of the request, so a client reads the same three conditions to check
//! whether this account holds no such role, the name differs in case, or the trust policy does
//! not admit this service.
//!
//! Everything here is asked with no guard of this service's store held, and writes nothing.

/// `Some(message)` when IAM ANSWERED that `role_arn` is a role CodeBuild cannot assume — the
/// sentence the modelled `InvalidInputException` then carries — and `None` when it did not.
///
/// The ONE question this service asks about a caller-supplied service role, so the operations
/// that store one (`CreateProject`, `UpdateProject`) and the one that starts a build under one
/// (`StartBuild`) cannot answer it differently. Silent on everything IAM did not answer, the
/// rule `service_common::iam_role::role_is_unassumable` states: a value naming no role of this
/// account (another account's IAM is not this emulator's to ask), an answer this emulator could
/// not read, and an emulator with no IAM mounted at all.
pub async fn service_role_assume_refusal(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role_arn: &str,
) -> Option<String> {
    ::service_common::iam_role::role_is_unassumable(
        ctx,
        region,
        role_arn,
        super::SERVICE_PRINCIPAL,
    )
    .await
    .then(|| super::UNASSUMABLE_SERVICE_ROLE_MESSAGE.to_string())
}
