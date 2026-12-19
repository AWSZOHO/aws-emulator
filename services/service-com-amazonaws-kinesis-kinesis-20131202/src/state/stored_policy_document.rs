// SPDX-License-Identifier: CC0-1.0

//! The form a resource-based policy of this service is STORED and reported in.
//!
//! A resource policy "is formatted as a JSON string" (`PutResourcePolicyInput$Policy`) whose
//! `Principal`/`NotPrincipal` names "the identity of the principal": the policy language types
//! each of that map's entries as "String or Array of strings", so a list of one principal and
//! the bare principal say the very same thing. This service keeps ONE of those two forms — the
//! principal itself — so the document a read reports names a lone principal as a string
//! whichever of the two the attach submitted, and a read of what was just attached no longer
//! differs from it for a client that compares the two.
//!
//! Everything else is the caller's own text and survives byte for byte: the whitespace between
//! the document's tokens, the member order, the statement count, a principal list of several or
//! of none, and the list form of every other element (`Action`, `Resource` and their complement
//! spellings included). The walk is the ONE rendering of a policy document this tree holds
//! ([`::service_common::iam_policy_rendering::collapsed_elements`]), so no second reading of the
//! policy language lives here.

/// The document this service stores for the `Policy` an attach carried: `policy` with each
/// one-element principal list written as the principal it names, and every other byte as it
/// arrived.
///
/// A FIXED POINT — storing what was read back changes nothing — so a caller that puts back the
/// document it read sees the same bytes again.
pub fn stored_resource_policy(policy: &str) -> String {
    ::service_common::iam_policy_rendering::collapsed_elements(
        policy,
        &::service_common::iam_policy_rendering::PRINCIPAL_ELEMENTS,
    )
}
