// SPDX-License-Identifier: CC0-1.0

//! What becomes of a credential provider's secrets when the provider is deleted.
//!
//! A credential provider of this account's token vault carries, per credential
//! the provider needs, either a secret the VAULT minted for it (`MANAGED` — the
//! create put the caller's value into a secret of this service's own, named for
//! the provider, in the namespace Secrets Manager reserves for this service) or a
//! secret the CALLER manages and the request merely referenced (`EXTERNAL`).
//!
//! Deleting the provider ends the vault's own credentials with it: every secret
//! the vault minted for that provider is SCHEDULED FOR DELETION in Secrets
//! Manager, so a client sees it carry a `DeletedDate` and its value is no longer
//! retrievable, while a secret the provider only referenced is left exactly as it
//! was — it is the caller's, and this service never wrote to it.
//!
//! One rule, one implementation: the API key, OAuth2 and payment provider planes
//! all retire their minted secrets through [`retire_minted_secrets`] here, so no
//! two of them can differ about which secrets a provider's delete reaches or how
//! they are retired.

use super::api_key_credential_providers::{
    secrets_manager_client, unavailable, ApiKeySecretProblem, SECRET_SOURCE_MANAGED,
};
use super::oauth2_credential_providers::StoredOauth2Secret;
use super::payment_credential_providers::{
    StoredPaymentProviderConfiguration, StoredPaymentSecret,
};
use super::service_principal_call::ServicePrincipalCall;
use super::StoredApiKeySecret;

/// The ARN of the secret `source` says the VAULT minted, and nothing for a secret
/// the provider only references.
///
/// `SecretSourceType` is `MANAGED | EXTERNAL`
/// (`smithy_query(query="shape",shape="SecretSourceType")`): the first is "the
/// secret is managed by the service", so it is the service's to retire, and the
/// second is the caller's own, so it is not.
#[must_use]
pub fn minted_secret_arn<'a>(source: &str, secret_arn: &'a str) -> Option<&'a str> {
    (source == SECRET_SOURCE_MANAGED).then_some(secret_arn)
}

impl StoredApiKeySecret {
    /// The secrets a provider carrying this API key secret had minted for it:
    /// the one secret, and only when the vault manages it.
    #[must_use]
    pub fn minted_secret_arns(&self) -> Vec<String> {
        minted_secret_arn(&self.source, &self.secret_arn)
            .map(|arn| vec![arn.to_string()])
            .unwrap_or_default()
    }
}

impl StoredOauth2Secret {
    /// The secrets a provider carrying this client secret had minted for it.
    #[must_use]
    pub fn minted_secret_arns(&self) -> Vec<String> {
        minted_secret_arn(&self.source, &self.secret_arn)
            .map(|arn| vec![arn.to_string()])
            .unwrap_or_default()
    }
}

impl StoredPaymentSecret {
    /// This secret's ARN, for a secret the vault minted.
    #[must_use]
    pub fn minted_secret_arn(&self) -> Option<&str> {
        minted_secret_arn(&self.source, &self.secret_arn)
    }
}

impl StoredPaymentProviderConfiguration {
    /// The secrets the vault minted for a provider carrying this vendor
    /// configuration: every credential of the vendor whose secret the service
    /// manages, in the order the vendor's configuration declares them.
    ///
    /// A vendor needing two credentials therefore reports two ARNs, and a
    /// configuration mixing a referenced secret with a minted one reports only
    /// the minted one.
    #[must_use]
    pub fn minted_secret_arns(&self) -> Vec<String> {
        self.secrets()
            .into_iter()
            .filter_map(StoredPaymentSecret::minted_secret_arn)
            .map(str::to_string)
            .collect()
    }

    /// Every secret this vendor configuration authenticates with, minted or
    /// referenced.
    #[must_use]
    fn secrets(&self) -> Vec<&StoredPaymentSecret> {
        match self {
            Self::CoinbaseCdp {
                api_key_secret,
                wallet_secret,
                ..
            } => vec![api_key_secret, wallet_secret],
            Self::StripePrivy {
                app_secret,
                authorization_private_key,
                ..
            } => vec![app_secret, authorization_private_key],
            Self::Stripe { restricted_key, .. } => vec![restricted_key],
            Self::PayPal { client_secret, .. } => vec![client_secret],
            Self::AmazonPay {
                authorization_token,
                ..
            } => vec![authorization_token],
        }
    }
}

/// Schedule every secret `secret_arns` names for deletion in Secrets Manager,
/// as the secrets the token vault `token_vault_id` minted for a provider that is
/// being deleted.
///
/// The call is `DeleteSecret` naming NO window, so the recovery window is Secrets
/// Manager's own default: the secret stays addressable, reports the date it is
/// scheduled for deletion and refuses to hand its value over, which is what a
/// client observes of a credential the service has taken out of use.
///
/// It is made as this service's OWN principal
/// ([`super::service_principal_call`]), because a secret a service manages is
/// that service's to delete — Secrets Manager refuses the lifecycle of such a
/// secret to everybody else. A call that cannot be made that way falls back to
/// this emulator's own identity, which is the narrower of the two.
///
/// A secret Secrets Manager no longer holds needs no retiring, so that answer is
/// the outcome asked for rather than a failure; anything else is reported so the
/// caller can refuse its own request rather than report a retirement that did not
/// happen.
///
/// Call it with NO state guard held — it awaits.
pub async fn retire_minted_secrets<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    token_vault_id: &str,
    secret_arns: &[String],
) -> Result<(), ApiKeySecretProblem> {
    if secret_arns.is_empty() {
        return Ok(());
    }
    let own_call =
        ServicePrincipalCall::begin(engine, ctx, &super::token_vault_arn(region, token_vault_id));
    let client = match &own_call {
        Some(call) => call.secrets_manager_client(ctx, region),
        None => secrets_manager_client(ctx, region),
    };
    for secret_arn in secret_arns {
        match client.delete_secret().secret_id(secret_arn).send().await {
            Ok(_) => {}
            Err(error)
                if error
                    .as_service_error()
                    .is_some_and(|service| service.is_resource_not_found_exception()) => {}
            Err(error) => {
                return Err(unavailable(
                    ::aws_smithy_types::error::display::DisplayErrorContext(&error),
                ))
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A secret is the vault's to retire exactly when the provider reports the
    /// service as managing it: the rows differ along the `SecretSourceType`
    /// value, including one outside the two the type declares.
    #[test]
    fn only_a_managed_secret_is_the_vaults_to_retire() {
        for (case, source, expected) in [
            ("the service's own", "MANAGED", Some("arn:secret")),
            ("the caller's own", "EXTERNAL", None),
            ("a source outside the type", "SOMETHING_ELSE", None),
        ] {
            let found = minted_secret_arn(source, "arn:secret");
            assert_eq!(
                found, expected,
                "case {case:?}: expected {expected:?} for source {source:?}, got {found:?}"
            );
        }
    }

    /// One secret per credential the vendor needs, and only the minted ones: the
    /// rows span every vendor the configuration declares, each driven with its
    /// credentials managed, referenced, and — where the vendor needs two — mixed.
    #[test]
    fn a_vendor_configuration_reports_the_secrets_the_vault_minted() {
        let secret = |source: &str, arn: &str| StoredPaymentSecret {
            secret_arn: arn.to_string(),
            json_key: None,
            source: source.to_string(),
        };
        let cases: Vec<(&str, StoredPaymentProviderConfiguration, Vec<&str>)> = vec![
            (
                "CoinbaseCDP, both managed",
                StoredPaymentProviderConfiguration::CoinbaseCdp {
                    api_key_id: "key".to_string(),
                    api_key_secret: secret("MANAGED", "arn:api-key"),
                    wallet_secret: secret("MANAGED", "arn:wallet"),
                },
                vec!["arn:api-key", "arn:wallet"],
            ),
            (
                "StripePrivy, both managed",
                StoredPaymentProviderConfiguration::StripePrivy {
                    app_id: "app".to_string(),
                    authorization_id: "auth".to_string(),
                    app_secret: secret("MANAGED", "arn:app"),
                    authorization_private_key: secret("MANAGED", "arn:private-key"),
                },
                vec!["arn:app", "arn:private-key"],
            ),
            (
                "StripePrivy, the app secret the caller's own",
                StoredPaymentProviderConfiguration::StripePrivy {
                    app_id: "app".to_string(),
                    authorization_id: "auth".to_string(),
                    app_secret: secret("EXTERNAL", "arn:callers-app"),
                    authorization_private_key: secret("MANAGED", "arn:private-key"),
                },
                vec!["arn:private-key"],
            ),
            (
                "Stripe, managed",
                StoredPaymentProviderConfiguration::Stripe {
                    publishable_key: None,
                    restricted_key: secret("MANAGED", "arn:restricted"),
                },
                vec!["arn:restricted"],
            ),
            (
                "PayPal, the caller's own",
                StoredPaymentProviderConfiguration::PayPal {
                    client_id: "client".to_string(),
                    environment: "SANDBOX".to_string(),
                    client_secret: secret("EXTERNAL", "arn:callers-client"),
                },
                vec![],
            ),
            (
                "AmazonPay, managed",
                StoredPaymentProviderConfiguration::AmazonPay {
                    merchant_id: "merchant".to_string(),
                    store_id: "store".to_string(),
                    environment: "SANDBOX".to_string(),
                    amazon_pay_region: "NA".to_string(),
                    authorization_token: secret("MANAGED", "arn:token"),
                },
                vec!["arn:token"],
            ),
        ];
        for (case, configuration, expected) in cases {
            let found = configuration.minted_secret_arns();
            assert_eq!(
                found, expected,
                "case {case:?}: expected {expected:?}, got {found:?}"
            );
        }
    }

    /// The API key and OAuth2 planes report their one secret by the same rule.
    #[test]
    fn a_single_secret_provider_reports_the_secret_the_vault_minted() {
        for (case, source, expected) in [
            ("the service's own", "MANAGED", vec!["arn:one".to_string()]),
            ("the caller's own", "EXTERNAL", vec![]),
        ] {
            let api_key = StoredApiKeySecret {
                secret_arn: "arn:one".to_string(),
                json_key: None,
                source: source.to_string(),
            };
            let found = api_key.minted_secret_arns();
            assert_eq!(
                found, expected,
                "case {case:?}: expected {expected:?} for the API key plane, got {found:?}"
            );
            let oauth2 = StoredOauth2Secret {
                secret_arn: "arn:one".to_string(),
                json_key: None,
                source: source.to_string(),
            };
            let found = oauth2.minted_secret_arns();
            assert_eq!(
                found, expected,
                "case {case:?}: expected {expected:?} for the OAuth2 plane, got {found:?}"
            );
        }
    }
}
