// SPDX-License-Identifier: CC0-1.0

//! What a `ClientToken` names, and what a repeat under one is answered with.
//!
//! `CreateAppliance` is `@idempotent` and its `ClientToken` is the `@idempotencyToken`: "A
//! unique, case-sensitive identifier that you provide to ensure that the request is
//! idempotent". A repeat of the SAME request under a token already used is answered with the
//! appliance that token minted; the same token presented with DIFFERENT parameters is not a
//! repeat of anything, and is refused with nothing created.
//!
//! Telling the two apart needs the parameters the token was used with, so they are persisted
//! beside it as a [`CreateRequestFingerprint`]: the record the token answers under cannot be
//! re-derived from the appliance, because an update may since have changed the appliance's
//! name, role, fault tolerance, network configuration or tags, while what one token was used
//! with never changes.

use super::*;

/// The parameters one `CreateAppliance` request asked for: every member of the request except
/// the `ClientToken` itself, which identifies the request rather than describing it.
///
/// Two requests are the same request exactly when these compare equal, so a member's ORDER
/// inside a list (the DNS and NTP servers) is part of the request as much as its contents are
/// — a caller that reorders them asked for something else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateRequestFingerprint {
    /// `ApplianceName`.
    pub appliance_name: String,
    /// `EnvironmentType`.
    pub environment_type: String,
    /// `ApplianceIamRoleArn`.
    pub iam_role_arn: String,
    /// `NodeFaultTolerance`.
    pub node_fault_tolerance: i32,
    /// `NetworkConfiguration`.
    pub network_configuration: ApplianceNetworkConfig,
    /// `Tags`, keyed by tag key the way the create stores them, so one map and the same map
    /// in another order are one request.
    pub tags: BTreeMap<String, String>,
}

/// What one `ClientToken` of one Region has already answered: the appliance it minted, and
/// the parameters it was used with.
#[derive(Debug, Clone)]
pub struct CreateTokenRecord {
    /// The `ApplianceArn` of the appliance the first call under this token minted.
    pub appliance_arn: String,
    /// The parameters that call asked for ([`CreateRequestFingerprint`]).
    pub fingerprint: CreateRequestFingerprint,
}

/// What a `ClientToken` a create presented resolves to.
#[derive(Debug)]
pub enum ClientTokenAnswer<'a> {
    /// No create of this Region has been answered under this token, so the create mints an
    /// appliance.
    Unused,
    /// The same request has already been answered under this token: it is answered with the
    /// appliance that call minted, and mints no second one.
    Replay(&'a Appliance),
    /// The token has been used, with OTHER parameters: the create is refused and writes
    /// nothing ([`client_token_reused_with_other_parameters`]).
    Reused,
}

/// The `ValidationException` a create is refused with when it presents a `ClientToken` this
/// Region has already answered under, with parameters other than the ones it answered.
///
/// Entirely FIXED text: what the caller has to correct is which token it reused, and neither
/// the token nor the parameters of either request are interpolated — the token is a value the
/// caller chose to make its own request identifiable, and this service does not echo one back.
#[must_use]
pub fn client_token_reused_with_other_parameters() -> crate::ops::types::ValidationException {
    crate::ops::types::ValidationException {
        message: CLIENT_TOKEN_REUSED_MESSAGE.to_string(),
    }
}

/// See [`client_token_reused_with_other_parameters`]. The member is spelled the way the wire
/// spells it (`clientToken`), which is how this service's refusals name a member at fault.
const CLIENT_TOKEN_REUSED_MESSAGE: &str =
    "The clientToken was already used with different request parameters.";

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the refusal of a reused token states fixed text and nothing of the request.
    #[test]
    fn the_reused_token_refusal_is_fixed_text() {
        let stated = client_token_reused_with_other_parameters();
        assert_eq!(
            stated.message, CLIENT_TOKEN_REUSED_MESSAGE,
            "expected the fixed sentence, got {:?}",
            stated.message
        );
    }

    /// RULE: two requests are the same request exactly when every parameter besides the token
    /// matches — so each member, and the ORDER of each list member, decides it.
    ///
    /// The rows differ along which member is changed, including each collection member and
    /// the order inside one.
    #[test]
    fn a_fingerprint_differs_along_every_parameter_of_the_request() {
        let base = CreateRequestFingerprint {
            appliance_name: "appliance".to_string(),
            environment_type: "EC2".to_string(),
            iam_role_arn: "arn:aws:iam::000000000000:role/BackupExternalRole".to_string(),
            node_fault_tolerance: 1,
            network_configuration: ApplianceNetworkConfig {
                subnet_gateway: "10.0.0.1".to_string(),
                subnet_mask: "255.255.255.0".to_string(),
                dns_servers: vec!["10.0.0.2".to_string(), "10.0.0.3".to_string()],
                ntp_servers: vec!["10.0.0.4".to_string()],
                domain_name: None,
                search_domains: None,
            },
            tags: BTreeMap::from([("team".to_string(), "orders".to_string())]),
        };

        assert_eq!(
            base,
            base.clone(),
            "a request must be equal to itself, got {base:?}"
        );

        let mut changed: Vec<(&str, CreateRequestFingerprint)> = Vec::new();
        let mut row = base.clone();
        row.appliance_name = "renamed".to_string();
        changed.push(("the appliance name", row));
        let mut row = base.clone();
        row.environment_type = "VMWARE".to_string();
        changed.push(("the environment type", row));
        let mut row = base.clone();
        row.iam_role_arn = "arn:aws:iam::000000000000:role/Other".to_string();
        changed.push(("the role", row));
        let mut row = base.clone();
        row.node_fault_tolerance = 2;
        changed.push(("the fault tolerance", row));
        let mut row = base.clone();
        row.network_configuration.subnet_gateway = "10.1.0.1".to_string();
        changed.push(("a required network member", row));
        let mut row = base.clone();
        row.network_configuration.domain_name = Some("example.internal".to_string());
        changed.push(("an optional network member", row));
        let mut row = base.clone();
        row.network_configuration.dns_servers.reverse();
        changed.push(("the order of the DNS servers", row));
        let mut row = base.clone();
        row.network_configuration.ntp_servers.push("10.0.0.5".to_string());
        changed.push(("another NTP server", row));
        let mut row = base.clone();
        row.tags.insert("stage".to_string(), "beta".to_string());
        changed.push(("another tag", row));
        let mut row = base.clone();
        row.tags.insert("team".to_string(), "billing".to_string());
        changed.push(("a tag's value", row));
        let mut row = base.clone();
        row.tags.clear();
        changed.push(("no tag at all", row));

        for (case, other) in changed {
            assert_ne!(
                base, other,
                "case {case:?}: a request differing in {case} is another request, got {other:?}"
            );
        }
    }
}
