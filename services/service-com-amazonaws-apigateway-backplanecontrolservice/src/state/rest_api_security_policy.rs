// SPDX-License-Identifier: CC0-1.0

//! Which TLS security policies a REST API may be configured with, and the sentence a
//! request asking for another one is refused with.
//!
//! The modelled `SecurityPolicy` enum (`smithy_query(query="shape",
//! shape="SecurityPolicy")`) is shared by the TWO resources of this control plane whose TLS
//! configuration a caller writes: a `RestApi` and a custom `DomainName`. Its values are not
//! one set, though — the two legacy `TLS_1_*` values are the MINIMUM TLS VERSION a custom
//! domain name negotiates under, while a REST API's endpoint is configured with one of the
//! policy FAMILY the service names `SecurityPolicy_…`
//! ([`REST_API_SECURITY_POLICY_FAMILY`]), beside the legacy policy every API carries until
//! one asks for another ([`super::DEFAULT_SECURITY_POLICY`]). A value the REST surface does
//! not offer is therefore refused on that surface even though the enum declares it, which
//! is a different refusal from the one a value OUTSIDE the enum earns
//! ([`super::INVALID_SECURITY_POLICY`]): the value is modelled, and it is this resource that
//! does not support it.
//!
//! One copy, reached by every writer of a REST API's `securityPolicy` — the create and the
//! patch of a stored API — so a policy refused by one of them cannot be stored through the
//! other.

/// The prefix of the policy family a REST API's endpoint is configured with.
///
/// The same prefix the `endpointAccessMode` member reads its own availability off
/// ("security policies that start with `SecurityPolicy_`"), under the name this rule knows
/// it by: one literal, so the family cannot be spelled two ways.
pub const REST_API_SECURITY_POLICY_FAMILY: &str = super::ENDPOINT_ACCESS_MODE_POLICY_PREFIX;

/// Whether a REST API may be configured with the modelled policy `security_policy`: one of
/// the policy family above, or the legacy policy an API carries until one asks for another.
pub fn rest_api_supports_security_policy(security_policy: &str) -> bool {
    security_policy.starts_with(REST_API_SECURITY_POLICY_FAMILY)
        || security_policy == super::DEFAULT_SECURITY_POLICY
}

/// The `BadRequestException` message for a REST API asked for a policy the surface does not
/// support: a fixed sentence naming the policy the REQUEST asked for, and nothing else of
/// the request or of the record.
pub fn unsupported_security_policy(security_policy: &str) -> String {
    format!("Specified security policy is not supported: {security_policy}")
}

/// Refuse a REST API that would be stored under `security_policy`.
///
/// Stated over the RECORD as it would be stored, the way the `endpointAccessMode` pairing is
/// ([`super::require_endpoint_access_mode_policy`]): the policy is the one the request set
/// or the service's own default, so a create that sets none is admitted exactly as one that
/// sets the default explicitly.
pub fn require_rest_api_security_policy(security_policy: &str) -> Result<(), String> {
    if rest_api_supports_security_policy(security_policy) {
        return Ok(());
    }
    Err(unsupported_security_policy(security_policy))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a REST API takes the policies of the `SecurityPolicy_` family and the legacy
    /// default it is created with; every other value the modelled enum declares is one the
    /// REST surface does not support, and is refused naming the value asked for.
    #[test]
    fn a_rest_api_takes_the_policy_family_and_the_default_it_is_created_with() {
        // Every value the model declares is a row, so no declared policy is left unjudged
        // and a value added to the enum shows up here.
        for policy in crate::ops::types::SECURITY_POLICY_VALUES {
            let supported = policy.starts_with(REST_API_SECURITY_POLICY_FAMILY)
                || *policy == super::super::DEFAULT_SECURITY_POLICY;
            assert_eq!(
                rest_api_supports_security_policy(policy),
                supported,
                "case {policy:?}: expected supported={supported}, got {}",
                rest_api_supports_security_policy(policy)
            );
            match require_rest_api_security_policy(policy) {
                Ok(()) => assert!(
                    supported,
                    "case {policy:?}: a policy the surface does not support must be refused"
                ),
                Err(message) => assert_eq!(
                    message,
                    format!("Specified security policy is not supported: {policy}"),
                    "case {policy:?}: expected the refusal to name the policy asked for, got \
                     {message:?}"
                ),
            }
        }
    }
}
