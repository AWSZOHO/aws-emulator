// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets the caller HAND THIS SERVICE an IAM role — the decision every operation
//! that stores a function's execution role takes before it writes one.
//!
//! A request that configures a function with an execution role asks Lambda to ACT AS that
//! role: "the execution role grants the function permission to use Amazon Web Services
//! services", and this service assumes it to run the function. Handing a service a role is
//! the action [`PASS_ROLE_ACTION`] on that ROLE, which AWS separates from the permission to
//! make the call itself — "to pass a role to a service, a user must have permission to pass
//! the role to the service" — so a caller allowed to create or configure a function but
//! holding no `iam:PassRole` for the role it names is refused and nothing is stored. Without
//! that separation any caller that may create a function could make Lambda assume any role of
//! the account, which is the privilege escalation AWS closes here.
//!
//! The decision is narrowed by a condition key: [`PASSED_TO_SERVICE_KEY`] carries the service
//! principal the role is being handed TO ([`super::EXECUTION_ROLE_PRINCIPAL`]), so a grant
//! written over it authorizes passing the role to THIS service alone and refuses the same
//! role being handed to another. That key is what a scoped grant turns on, so it is published
//! whether or not a statement asks for it — a clause written with IAM's `IfExists` suffix, or
//! a negated one, is then answered rather than left undecidable.
//!
//! WHO the caller is, and which documents are in force on it, is the one reading of a
//! request's principal this crate has ([`super::invoke_authorization::caller`]), shared with
//! the front-door gate ([`super::caller_authorization`]) so one credential speaks for one
//! principal whatever it asks for; the DECISION itself is
//! [`::service_common::iam_authorization`], the tree's one evaluation of policy documents
//! against `(action, resource, condition context)`.
//!
//! A role carries no resource-based policy that could grant this — its trust policy says who
//! may ASSUME it, which is the different question
//! [`super::execution_role_is_unassumable`] asks of this service's own principal — so the
//! caller's identity-based documents and the boundary that caps them are the whole decision,
//! which is why this gate is the shared one the front door already states
//! ([`super::authorize_caller`]) asked about the role rather than about the function.

use crate::scaffolded::AccessDeniedException;

/// The IAM action a caller performs by handing a role to a service: `iam:PassRole`, in IAM's
/// own action namespace rather than this service's, because the resource it is performed on
/// is the ROLE.
pub const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// The condition key naming the service a role is being handed to — the one AWS publishes for
/// this action, so a grant can be scoped to the services the account means a role to be
/// usable by.
const PASSED_TO_SERVICE_KEY: &str = "iam:PassedToService";

/// The condition keys a hand-over DECLARES it models: the service the role goes to is known in
/// full, which is what lets a clause written with IAM's `IfExists` suffix, or a negated
/// clause, be answered. A key outside this set leaves its statement undecided, which never
/// grants and never weakens a deny.
const PASS_ROLE_CONDITION_KEYS: [&str; 1] = [PASSED_TO_SERVICE_KEY];

/// Whether IAM lets this request hand `role_arn` to this service.
///
/// `Ok(())` for a hand-over IAM permits — and for a request that hands over NOTHING, which
/// the empty value is — and the refusal otherwise, which an operation returns through
/// [`crate::scaffolded::Scaffolded::AccessDenied`] (HTTP 403, error code
/// `AccessDeniedException`, the AWS common refusal this model declares no shape for).
///
/// Whether the role EXISTS is not asked: IAM decides the hand-over before the service looks at
/// the resource, so a caller holding no grant reads that it is not authorized whether or not
/// the account holds that role — and the decision is taken before this service's store is
/// locked, so a refused call stores nothing.
///
/// The callers this gate does not bound are exactly the ones the front-door gate does not
/// bound, for the reasons stated there ([`super::caller_authorization`]): the account's own
/// published credential and a principal holding an attachment whose document the IAM store
/// cannot read. An explicit `Deny` in a document that CAN be read still refuses them, and a
/// permissions boundary the store does hold still caps the grant — which is why the decision
/// is taken by the shared evaluation below rather than by a second rule here.
pub fn authorize_passed_role<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    role_arn: &str,
) -> Result<(), AccessDeniedException> {
    if role_arn.is_empty() {
        return Ok(());
    }
    // The service the role is being handed to is the value a scoped grant turns on, chained
    // onto the keys the CREDENTIAL this request was signed with fixes, as every decision of
    // this service is taken under ([`super::decision_context`]).
    let context = [(
        PASSED_TO_SERVICE_KEY.to_string(),
        super::EXECUTION_ROLE_PRINCIPAL.to_string(),
    )];
    super::caller_authorization::authorize_caller(
        engine,
        ctx,
        PASS_ROLE_ACTION,
        role_arn,
        &context,
        &PASS_ROLE_CONDITION_KEYS,
    )
}
