// SPDX-License-Identifier: CC0-1.0

//! `ContinuousDeploymentPolicyConfig`: the configuration a continuous deployment policy IS,
//! declared from this crate's own overlay model.
//!
//! The `@generated` marker is absent on purpose, and this declaration is hand-written at a
//! generated path: the published model snapshot in `smithy-model/` is kept EXACTLY as
//! shipped, and this is the shape whose published member list is not the one the service
//! serializes — CloudFront carries the policy's traffic configuration DIRECTLY on the
//! configuration, in three elements the snapshot declares nowhere on it — so the shape is
//! declared from the overlay model
//! `smithy-model/local-additions-continuous-deployment-policy-config.json` instead (see
//! `smithy-model/LOCAL-ADDITIONS.md`):
//!
//! * `Type` — which of the two traffic configurations applies, the
//!   `ContinuousDeploymentPolicyType` the snapshot declares on `TrafficConfig$Type`.
//! * `SingleWeightPolicyConfig` — the share of traffic form, the modelled
//!   `ContinuousDeploymentSingleWeightConfig` (a `Weight` and an optional
//!   `SessionStickinessConfig`).
//! * `SingleHeaderPolicyConfig` — the header form, the modelled
//!   `ContinuousDeploymentSingleHeaderConfig` (a `Header` and a `Value`).
//!
//! The snapshot's own `TrafficConfig` member is restated beside them, so a client that
//! submits the traffic configuration the way the snapshot declares it is understood and a
//! client that reads it there finds it: the three elements above and that one block carry the
//! SAME configuration, held once in state and written out in both spellings by
//! `crate::state::resolve_continuous_deployment_policy_config`.
//!
//! The overlay restates every member the snapshot declares against the snapshot's own target
//! shapes, so the member names, their targets and their `@required` traits are captured
//! exactly as the snapshot spells them, and only the three elements above are the service's.
//! Nothing about the wire is hand-written: the member names, the shape id, the element order
//! and the constraints all come from a model file.
//!
//! Each structure/union is declared exactly once across this service's `types/` modules, and
//! the generated `shared_types.rs` re-exports this one, so `use super::types::*` in a handler
//! resolves it exactly as it resolves a rendered shape.
//!
//! WHERE THIS MODULE IS DECLARED: `src/ops/types_local/mod.rs`, reached as
//! [`crate::service::types_local`]. `types/mod.rs` carries `@generated`, so a model update
//! rewrites it listing only the modules the generator rendered, which drops a hand-written
//! module's `mod` line; the declaration therefore lives in the module the generator does not
//! write, and the file stays here beside the shapes it is rendered with.
#![allow(unused_imports)]

use crate::ops::types::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json");

/// The configuration a continuous deployment policy IS: submitted whole by
/// `CreateContinuousDeploymentPolicy` and `UpdateContinuousDeploymentPolicy`, reported by
/// both reads of a policy and by every summary a listing serves. Declared from the overlay
/// model — it carries the three traffic-configuration elements the snapshot declares nowhere
/// on it (see the module docs).
#[smithy_macros::smithy(
    shape = "com.amazonaws.cloudfront#ContinuousDeploymentPolicyConfig",
    model = "smithy-model/local-additions-continuous-deployment-policy-config.json"
)]
#[derive(Debug, Clone, Default)]
pub struct ContinuousDeploymentPolicyConfig {
    pub staging_distribution_dns_names: StagingDistributionDnsNames,
    pub enabled: bool,
    /// The traffic configuration as the SNAPSHOT declares it. The single source of truth
    /// in state: every rule about the policy's routing reads this member
    /// (`crate::state::policy_config_invalid_argument`,
    /// `crate::service::edge::continuous_deployment`), and the three members below are the
    /// same configuration as the service's own wire spells it.
    pub traffic_config: Option<TrafficConfig>,
    /// One of the three elements the snapshot does not declare on this shape: which of the
    /// two traffic configurations applies.
    pub r#type: Option<String>,
    /// The share-of-traffic form of the same configuration.
    pub single_weight_policy_config: Option<ContinuousDeploymentSingleWeightConfig>,
    /// The header form of the same configuration.
    pub single_header_policy_config: Option<ContinuousDeploymentSingleHeaderConfig>,
}
