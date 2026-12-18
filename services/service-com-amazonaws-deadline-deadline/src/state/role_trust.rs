// SPDX-License-Identifier: CC0-1.0

//! Whether this service may ASSUME the role a farm's resource carries, before it vends a
//! session of it.
//!
//! A queue's and a fleet's `roleArn` is a role of the CALLER's account that this service
//! assumes on the caller's behalf, so the first step of every vend is an assume — and an
//! assume is only as wide as the role's own trust policy. The service makes it as its
//! credential-vending principal ([`CREDENTIAL_VENDING_SERVICE_PRINCIPAL`]) and carries the
//! condition keys AWS publishes for a service acting on a resource's behalf: `aws:SourceArn`,
//! whose value is the ARN of the FARM the resource belongs to, and `aws:SourceAccount`, the
//! account that farm belongs to. So a role trusted for one farm cannot be assumed for
//! another's resources, and a role whose trust asks for a key this assume does not carry
//! cannot be assumed at all — the fail-closed reading
//! [`::service_common::iam_authorization`] takes of a clause it cannot decide.
//!
//! The decision is therefore the context-aware reading of a trust document
//! ([`::service_common::iam_trust_policy::grants_service_principal`]) rather than the weaker
//! question of whether the role trusts the principal at all: a grant the request cannot be
//! shown to satisfy is no grant for THAT request.
//!
//! LOCK ORDER: this reads IAM's store, so it is called with THIS service's own store guard
//! given up — the same order [`super::vend_scoped_role_session`] is called under.

use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;

/// The service principal this service assumes a queue's or a fleet's role as.
///
/// Deadline Cloud vends the credentials a client reads a queue with, and the ones a worker
/// runs a fleet's and a queue's work with, through its own credential-vending principal: a
/// role meant to be used that way names THAT principal in its trust policy, and a role that
/// does not cannot be assumed for it.
pub const CREDENTIAL_VENDING_SERVICE_PRINCIPAL: &str = "credentials.deadline.amazonaws.com";

/// The condition key naming the RESOURCE on whose behalf a service assumes a role: the farm
/// whose queue or fleet the credentials are being vended for. AWS publishes it for exactly
/// this confused-deputy guard, so a trust policy scoped to one farm's ARN is decided against
/// the farm the request actually names.
const SOURCE_ARN_KEY: &str = "aws:SourceArn";

/// The condition key naming the ACCOUNT that resource belongs to, the coarser half of the
/// same guard.
const SOURCE_ACCOUNT_KEY: &str = "aws:SourceAccount";

/// Why this service cannot assume `role_arn` for the farm `farm_arn`, as the refusal a vend
/// of that role answers with — or `None` when nothing of the kind can be shown.
///
/// The decision is taken against the account's OWN IAM records (the ones
/// `CreateRole`/`UpdateAssumeRolePolicy` wrote) and through the shared reading of a trust
/// document ([`::service_common::iam_trust_policy`]), so no two services handed the same
/// document answer differently. Rewriting the document therefore changes the answer at once:
/// the trust policy is read per call, never copied onto the resource that names the role.
///
/// This refuses only what it can SHOW, so each of these is evidence of nothing and lets the
/// vend go ahead: a `roleArn` the account's IAM holds no role for (it may belong to another
/// account, or have been provisioned out of band), a role carrying no trust document, and a
/// document that cannot be read as a policy.
pub fn assume_role_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    role_arn: &str,
    farm_arn: &str,
) -> Option<crate::ops::types::AccessDeniedException> {
    let document = held_trust_policy(engine, role_arn)?;
    let granted = ::service_common::iam_trust_policy::grants_service_principal(
        &document,
        CREDENTIAL_VENDING_SERVICE_PRINCIPAL,
        role_arn,
        &assume_context(farm_arn),
    );
    if granted != Some(false) {
        return None;
    }
    Some(crate::ops::types::AccessDeniedException {
        message: could_not_assume_role(role_arn),
        // The refusal is about the role's trust policy rather than about a member of the
        // request, so there is no request context to report with it.
        context: None,
    })
}

/// The whole sentence a vend refused by the role's trust policy carries: the assume that
/// could not be made, and what to check for it.
///
/// The lead and the tail are fixed text; the one value between them is the ARN of the role
/// whose trust policy withheld the assume, which is the fact the caller needs to find the
/// document to fix. The principal the trust has to admit is named at the end, because that is
/// what the document has to say.
pub fn could_not_assume_role(role_arn: &str) -> String {
    format!(
        "Could not {action} {role_arn}. Please check its trust policy to verify that it \
         allows {action} by {CREDENTIAL_VENDING_SERVICE_PRINCIPAL}",
        action = ::service_common::iam_trust_policy::ASSUME_ROLE_ACTION
    )
}

/// The trust document the account's IAM holds for the role `role_arn`, and `None` when it
/// holds no such role or that role carries no document.
fn held_trust_policy<Eng: Send + Sync + 'static>(engine: &Eng, role_arn: &str) -> Option<String> {
    let iam = sts_store::iam_state(engine)?;
    let store = iam.lock();
    store
        .roles
        .values()
        .find(|role| role.arn == role_arn)?
        .assume_role_policy_document
        .clone()
}

/// The condition context one such assume carries: the farm the credentials are vended for and
/// the account it belongs to (see the module docs). The account is the farm ARN's own, read
/// through the ONE ARN parse, so a farm of another account is named as that account.
fn assume_context(farm_arn: &str) -> Vec<(String, String)> {
    let account = ::service_common::arn::parse(farm_arn)
        .map(|arn| arn.account.to_string())
        .filter(|account| !account.is_empty())
        .unwrap_or_else(|| ::engine::emulator_account_id().to_string());
    vec![
        (SOURCE_ARN_KEY.to_string(), farm_arn.to_string()),
        (SOURCE_ACCOUNT_KEY.to_string(), account),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sentence is fixed text around the role ARN alone: two roles read the same sentence
    /// with their own ARN in it, and the principal the trust has to admit is named as AWS
    /// publishes it.
    #[test]
    fn the_refusal_sentence_interpolates_the_role_arn_alone() {
        for role_arn in [
            "arn:aws:iam::000000000000:role/DeadlineQueue",
            "arn:aws:iam::111122223333:role/service-role/deadline/QueueRole",
        ] {
            let stated = could_not_assume_role(role_arn);
            assert_eq!(
                stated,
                format!(
                    "Could not sts:AssumeRole {role_arn}. Please check its trust policy to \
                     verify that it allows sts:AssumeRole by \
                     credentials.deadline.amazonaws.com"
                ),
                "case {role_arn:?}: expected the published sentence, got {stated:?}"
            );
        }
    }

    /// The context one assume carries names the farm and the account the farm ARN itself
    /// belongs to, so a trust policy scoped to either is decided against the farm the request
    /// named.
    #[test]
    fn the_assume_carries_the_farm_and_its_own_account() {
        let farm_arn = "arn:aws:deadline:us-west-2:111122223333:farm/farm-\
                        0123456789abcdef0123456789abcdef";
        let context = assume_context(farm_arn);
        assert_eq!(
            context,
            vec![
                (SOURCE_ARN_KEY.to_string(), farm_arn.to_string()),
                (SOURCE_ACCOUNT_KEY.to_string(), "111122223333".to_string()),
            ],
            "expected the farm and its own account, got {context:?}"
        );
    }
}
