// SPDX-License-Identifier: CC0-1.0

//! How the TOKEN VAULT family reports a vault this account does not hold.
//!
//! One concern, kept beside the store the vaults live in rather than inside any
//! one `ops/` file: `GetTokenVault` and `SetTokenVaultCMK` are the two routes
//! that resolve a `tokenVaultId`, so the sentence they refuse an unknown one
//! with comes from here and cannot be worded two ways.

use super::*;

/// The modelled not-found error for a `tokenVaultId` this account holds no token
/// vault under ("Token Vault not found").
///
/// The token vault family words this refusal in its OWN fixed sentence rather
/// than through the service-wide [`super::resource_not_found`] template: the
/// text is entirely fixed and names the resource that could not be resolved.
/// Nothing is interpolated — the identifier is the caller's own value and the
/// remedy does not depend on it — so both vault routes report a missing vault in
/// exactly these words. The model states no message text, so the wording is the
/// recorded one.
pub fn token_vault_not_found() -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some("Token Vault not found".to_string()),
    }
}

/// `arn:aws:bedrock-agentcore:{region}:{account}:token-vault/{tokenVaultId}` —
/// the vault itself, in the ARN namespace of the service that holds it
/// ([`super::ARN_SERVICE`]).
///
/// The credential providers of an account are nested UNDER this ARN
/// (`token-vault/{tokenVaultId}/apikeycredentialprovider/{name}` and the two
/// beside it), so the vault is the resource a call this service makes for one of
/// its providers is made on behalf of
/// ([`super::service_principal_call::ServicePrincipalCall`]).
pub fn token_vault_arn(region: &str, token_vault_id: &str) -> String {
    ::engine::emulator_arn(
        super::ARN_SERVICE,
        region,
        &format!("token-vault/{token_vault_id}"),
    )
}
