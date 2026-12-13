// SPDX-License-Identifier: CC0-1.0

//! The TWO SPELLINGS one continuous deployment policy configuration's traffic configuration
//! reaches the wire in, reduced to the one configuration the record holds.
//!
//! `ContinuousDeploymentPolicyConfig` carries "the parameters for routing production traffic
//! from your primary to staging distributions" — the configuration TYPE plus that type's own
//! parameters. CloudFront serializes them DIRECTLY on the configuration, as `Type` beside
//! `SingleWeightPolicyConfig` or `SingleHeaderPolicyConfig`, while the published model
//! snapshot declares the same three values nested in a `TrafficConfig` block (see
//! `smithy-model/LOCAL-ADDITIONS.md`); both spellings are declared on the shape
//! (`crate::ops::types::continuous_deployment_policy_config_wire`).
//!
//! Two spellings of one thing on the wire is not two things in state: a submitted
//! configuration is reduced HERE, before any rule reads it and before it is stored, so
//! everything downstream — the admission rules, the equality a repeated create is recognized
//! by, the routing the edge does — reads the ONE member the snapshot declares
//! ([`ContinuousDeploymentPolicyConfig::traffic_config`]), whichever spelling the request
//! used. The same reduction writes both spellings back onto the configuration, so every
//! answer this service serves carries the traffic configuration as CloudFront's wire spells
//! it and as the snapshot declares it, and the two can never disagree.

use super::*;

/// The configuration `submitted` describes, with its traffic configuration reduced to the one
/// member state holds it in and written out in every spelling the wire carries.
///
/// The counterpart for a continuous deployment policy of
/// [`resolve_distribution_config`](super::resolve_distribution_config): the configuration as
/// the service will run it, resolved once on the way IN — on the create path and the update
/// path alike — so a stored record never carries one spelling of a traffic configuration and
/// not the other, and a read answers from the record rather than from the request that was
/// served.
///
/// The REQUEST decides what the configuration says: a payload that nests the traffic
/// configuration under `TrafficConfig` says exactly what one that carries the three elements
/// directly says, and a payload that carries neither names no traffic configuration at all —
/// `TrafficConfig` is optional, and a policy that names none routes nothing
/// (`crate::service::edge::continuous_deployment`). A payload carrying BOTH spellings is read
/// through the snapshot's block, which is the member every rule of this service is written
/// against.
pub fn resolve_continuous_deployment_policy_config(
    mut submitted: ContinuousDeploymentPolicyConfig,
) -> ContinuousDeploymentPolicyConfig {
    let traffic = submitted
        .traffic_config
        .take()
        .or_else(|| flattened_traffic_config(&submitted));
    submitted.r#type = traffic.as_ref().map(|traffic| traffic.r#type.clone());
    submitted.single_weight_policy_config = traffic
        .as_ref()
        .and_then(|traffic| traffic.single_weight_config.clone());
    submitted.single_header_policy_config = traffic
        .as_ref()
        .and_then(|traffic| traffic.single_header_config.clone());
    submitted.traffic_config = traffic;
    submitted
}

/// The traffic configuration a payload states in the elements CloudFront's own wire carries,
/// as the block the snapshot declares — or `None` when it states none of them, which is a
/// payload that names no traffic configuration.
///
/// `Type` is what SELECTS the configuration that applies, and it is `@required` on the
/// snapshot's block, so a payload that carries one of the parameter elements and no `Type`
/// yields the block with no type named: the admission walk then refuses it naming the member,
/// exactly as it refuses a nested block whose `Type` selects a configuration that is not
/// there ([`policy_config_invalid_argument`](super::policy_config_invalid_argument)).
fn flattened_traffic_config(
    submitted: &ContinuousDeploymentPolicyConfig,
) -> Option<TrafficConfig> {
    let states_nothing = submitted.r#type.is_none()
        && submitted.single_weight_policy_config.is_none()
        && submitted.single_header_policy_config.is_none();
    if states_nothing {
        return None;
    }
    Some(TrafficConfig {
        single_weight_config: submitted.single_weight_policy_config.clone(),
        single_header_config: submitted.single_header_policy_config.clone(),
        r#type: submitted.r#type.clone().unwrap_or_default(),
    })
}
