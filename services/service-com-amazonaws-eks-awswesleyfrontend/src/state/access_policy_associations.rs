// SPDX-License-Identifier: CC0-1.0

//! The association between an access entry and an access policy, as the operation
//! that REMOVES one addresses it.
//!
//! An association is a resource of its own: `AssociateAccessPolicy` creates it,
//! `ListAssociatedAccessPolicies` reports it, and the `(principalArn, policyArn)` pair
//! in `DisassociateAccessPolicy`'s path is what addresses it. A delete addressed to a
//! resource that is not there has nothing to remove, so Amazon EKS answers it
//! `ResourceNotFoundException` (404) rather than reporting a removal it did not make —
//! which is what a client that reconciles an entry's policies reads to tell "already
//! disassociated" from "disassociated just now".
//!
//! The sentence is the one this plane words that refusal with
//! ([`ACCESS_POLICY_ASSOCIATION_NOT_FOUND_MESSAGE`]), which is not the one the
//! operations that resolve the access ENTRY itself carry
//! ([`super::RESOURCE_NOT_FOUND_MESSAGE`]).

use super::*;

/// The sentence Amazon EKS refuses a disassociation of a policy that is not
/// associated with the access entry the request names with.
///
/// Fixed text in its entirety, with no variable part: it states that the resource the
/// request addressed is not there and names neither the entry nor the policy, both of
/// which are in the caller's own request.
pub const ACCESS_POLICY_ASSOCIATION_NOT_FOUND_MESSAGE: &str =
    "The specified resource could not be found.";

/// The `ResourceNotFoundException` payload that refusal carries: NO identity member
/// at all, beside the sentence above.
///
/// The resource reported missing is the ASSOCIATION, and the exception models no
/// member for one — its members name a cluster, a node group, a Fargate profile, an
/// add-on or a subscription — so none of them is set, exactly as the memberless
/// payload every refusal that reports a resource inside a cluster carries (see
/// [`super::resource_not_found`] for the rule).
#[must_use]
pub fn access_policy_association_not_found() -> ResourceNotFoundException {
    child_resource_not_found(ACCESS_POLICY_ASSOCIATION_NOT_FOUND_MESSAGE.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The refusal names the resource class and nothing from the request: the sentence
    /// is fixed and every identity member the exception models is unset.
    #[test]
    fn the_association_refusal_names_no_resource_of_its_own() {
        let refusal = access_policy_association_not_found();
        assert_eq!(
            refusal.message.as_deref(),
            Some(ACCESS_POLICY_ASSOCIATION_NOT_FOUND_MESSAGE),
            "expected the fixed sentence, got {:?}",
            refusal.message
        );
        for (member, value) in [
            ("clusterName", &refusal.cluster_name),
            ("nodegroupName", &refusal.nodegroup_name),
            ("fargateProfileName", &refusal.fargate_profile_name),
            ("addonName", &refusal.addon_name),
            ("subscriptionId", &refusal.subscription_id),
        ] {
            assert_eq!(
                value, &None,
                "case {member}: the refusal names no resource, got {value:?}"
            );
        }
    }
}
