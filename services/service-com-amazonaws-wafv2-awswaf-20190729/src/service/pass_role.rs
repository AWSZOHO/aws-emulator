// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets the caller HAND WAF an IAM role of the account — the decision a save
//! that configures this service with a role takes before it stores one.
//!
//! ## The rule
//!
//! A request that saves a rule naming a role asks WAF to ACT AS that role later: the AI
//! security rule group's `BedrockGuardrails` names "the IAM role that WAF uses to call
//! Amazon Bedrock Guardrails for the rule group"
//! (`smithy_query(query="shape",shape="BedrockGuardrailsRequestOnly")`). Handing a service
//! a role is the IAM action [`PASS_ROLE_ACTION`] performed on the ROLE, which AWS keeps
//! separate from the permission to make the call itself — "to pass a role to a service, a
//! user must have permission to pass the role to the service" — so a caller whose
//! identity-based policies allow it to save the web ACL but say nothing about
//! `iam:PassRole` for a role its rules name is refused with the AWS-common
//! `AccessDeniedException` and NOTHING of the request is stored. Without that separation
//! any principal that may edit a web ACL could make WAF assume any role of the account,
//! which is the privilege escalation AWS closes here.
//!
//! The question is asked for EVERY role one request hands over, so a save is accepted or
//! refused as a WHOLE rather than applied for the roles that were granted; a configuration
//! that names no role at all ("turns off the use of Amazon Bedrock Guardrails") hands
//! nothing over and is decided by nothing here.
//!
//! The condition context carries [`PASSED_TO_SERVICE_KEY`], whose value is the service the
//! role is handed TO — the key AWS publishes for this action, so a grant written against it
//! decides this hand-over and withholds the same role being handed to another service.
//!
//! WHO the caller is, what it may do and how the refusal is worded are not this module's:
//! they are the one caller gate this service takes every such decision through
//! ([`super::caller_authorization`]), which this module only hands the action, the resource
//! and the context. Whether the role EXISTS is not asked either — IAM decides the hand-over
//! before the service looks at anything the request names — so a refused caller reads that
//! it is not authorized whether or not the account holds that role.

use crate::ops::types::Rule;

/// The IAM action a caller performs by handing a role to a service: `iam:PassRole`, in
/// IAM's own action namespace rather than this service's
/// ([`super::caller_authorization::ACTION_PREFIX`]), because the resource it is performed
/// on is the ROLE.
pub const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// The condition key naming the service a role is being handed to — the one AWS publishes
/// for this action, so a grant can be scoped to the service principals the account means a
/// role to be usable by.
const PASSED_TO_SERVICE_KEY: &str = "iam:PassedToService";

/// The condition keys a hand-over DECLARES it models: the service the role goes to is known
/// in full, which is what lets a clause written with IAM's `IfExists` suffix, or a negated
/// clause, be answered. A key outside this set leaves its statement undecided, which never
/// grants and never weakens a deny.
const PASS_ROLE_CONDITION_KEYS: &[&str] = &[PASSED_TO_SERVICE_KEY];

/// The refusal a save of `rules` is answered with when the documents in force on the caller
/// do not allow it to hand WAF one of the roles those rules name, and `None` when nothing
/// refuses it.
///
/// The roles one rule list hands over are the ones its AI security configurations name
/// under an inspecting alternative ([`crate::state::guardrails_roles`], the one reading of a
/// rule tree's roles this crate holds), asked about in a stable order so a request naming
/// several unpassable roles is refused the same way every time. A rule list that names no
/// role reads nothing.
///
/// Asked with NO store guard of this service held, and BEFORE anything is resolved or
/// written, so a refused save leaves the namespace exactly as it was.
#[must_use]
pub fn handed_roles_denial<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    rules: &[Rule],
) -> Option<String> {
    let roles = crate::state::guardrails_roles(rules);
    if roles.is_empty() {
        return None;
    }
    // The service principal WAF assumes such a role as: this service's own name in the
    // `<endpoint prefix>.amazonaws.com` form, which is the identifier its management
    // records carry as well.
    let context = [(
        PASSED_TO_SERVICE_KEY.to_string(),
        super::management_events::EVENT_SOURCE.to_string(),
    )];
    roles.iter().find_map(|role_arn| {
        super::caller_authorization::denial_in_context(
            engine,
            ctx,
            PASS_ROLE_ACTION,
            role_arn,
            &context,
            PASS_ROLE_CONDITION_KEYS,
        )
    })
}
