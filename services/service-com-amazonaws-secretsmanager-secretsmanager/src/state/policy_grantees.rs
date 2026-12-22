// SPDX-License-Identifier: CC0-1.0

//! Whether the identities a resource policy GRANTS TO are identities that exist.
//!
//! A resource-based policy states WHO a permission is granted to, so a statement naming an
//! identity nobody holds grants to nobody: the service resolves each identity a document
//! names before it stores the document, and refuses one it cannot resolve rather than
//! attaching a grant that could never apply.
//!
//! The resolution is the tree's one reading of a policy principal against this account's IAM
//! ([`::service_common::iam_principal::identity_is_absent`]), so two services asked about the
//! same principal cannot answer differently, and a refusal is grounded in what IAM ANSWERED:
//! a value that names no IAM role or user of this account — the wildcard, an account or its
//! root, a service principal, an identity of ANOTHER account, whose IAM this emulator is not
//! the one to ask — is resolved by nothing here and refuses nothing. Which is also why a
//! secret stays shareable with another account: that is what a resource policy is for.

use ::serde_json::Value;

/// Whether this account's IAM ANSWERED that an identity `policy` grants to is not there.
///
/// Read over the identifiers every statement names under the principal type that names an
/// identity by account ([`super::names_an_unusable_policy_principal`] reads the same ones for
/// their FORM), across both principal elements, so a grant and its complement are resolved
/// alike.
pub async fn names_an_absent_policy_principal(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    policy: &Value,
) -> bool {
    for principal in super::account_policy_principals(policy) {
        if ::service_common::iam_principal::identity_is_absent(ctx, region, &principal).await {
            return true;
        }
    }
    false
}
