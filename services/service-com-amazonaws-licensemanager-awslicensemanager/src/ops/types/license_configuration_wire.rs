// SPDX-License-Identifier: CC0-1.0

//! The two shapes a license-configuration READ is reported through:
//! `GetLicenseConfigurationResponse` (the single-resource read) and
//! `LicenseConfiguration` (the element `ListLicenseConfigurations` lists).
//!
//! They are declared here rather than beside the other shapes of their operations
//! because AWS answers both with one member the published model snapshot does not
//! declare, and that snapshot is kept as shipped (see
//! `smithy-model/LOCAL-ADDITIONS.md`):
//!
//! * `ConsumedLicensesByStoppedInstances` — the number of licenses held by
//!   resources that are stopped, which AWS reports on every successful read of a
//!   license configuration, `0` for one nothing has consumed a license through.
//!   The snapshot declares no such member on either shape, so the count this
//!   service holds for a configuration could not reach the wire.
//!
//! So both types are generated, like every other modelled shape, from a model file
//! — the small overlay `smithy-model/local-additions.json`, which restates the
//! members the snapshot declares with their own targets, so every constraint is
//! captured exactly as the snapshot spells it, and adds the one it lacks. Nothing
//! about the wire is hand-written: the member names, the shape ids and the
//! constraints all come from that file.
//!
//! `tests/all/stopped_instance_consumption.rs` pins the member on the wire for both
//! read paths and the snapshot's own member lists, which these declarations must
//! cover in full.
//!
//! WHERE THIS MODULE IS DECLARED: `src/ops/types_local/mod.rs`, reached as
//! [`crate::service::types_local`]. `types/mod.rs` carries `@generated`, so a model
//! update rewrites it from the model and lists only the modules the generator
//! rendered — which drops a hand-authored module's `mod` line and stops the crate
//! building. The declaration therefore lives in the module the generator does not
//! write, and the file stays here beside the shapes it is rendered with.
#![allow(unused_imports)]

// Reached by their absolute path rather than through `super`, because this module
// is declared from `crate::service::types_local` (the module a model update does
// not rewrite) rather than from the generated `types/mod.rs`.
use crate::ops::types::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// The overlay, read again here so cargo knows this module depends on it.
///
/// `smithy_model!` reads that file during macro expansion, and a file a proc macro
/// reads is invisible to cargo's change detection: without this, an edit to the
/// overlay would leave the already-compiled declaration — and the constraints it
/// carries — in place. `include_str!` is the read cargo does see.
const _OVERLAY_MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/local-additions.json"
));

#[smithy_macros::smithy(shape = "com.amazonaws.licensemanager#GetLicenseConfigurationResponse")]
#[derive(Debug, Clone, Default)]
pub struct GetLicenseConfigurationOutput {
    pub license_configuration_id: Option<String>,
    pub license_configuration_arn: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub license_counting_type: Option<String>,
    pub license_rules: Option<Vec<String>>,
    pub license_count: Option<i64>,
    pub license_count_hard_limit: Option<bool>,
    pub consumed_licenses: Option<i64>,
    pub status: Option<String>,
    pub owner_account_id: Option<String>,
    pub consumed_license_summary_list: Option<Vec<ConsumedLicenseSummary>>,
    pub managed_resource_summary_list: Option<Vec<ManagedResourceSummary>>,
    pub tags: Option<Vec<Tag>>,
    pub product_information_list: Option<Vec<ProductInformation>>,
    pub automated_discovery_information: Option<AutomatedDiscoveryInformation>,
    pub disassociate_when_not_found: Option<bool>,
    pub license_expiry: Option<i64>,
    /// The member the snapshot does not declare: the licenses this configuration's
    /// stopped resources hold, counted alongside the modelled `ConsumedLicenses`.
    pub consumed_licenses_by_stopped_instances: Option<i64>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.licensemanager#LicenseConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct LicenseConfiguration {
    pub license_configuration_id: Option<String>,
    pub license_configuration_arn: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub license_counting_type: Option<String>,
    pub license_rules: Option<Vec<String>>,
    pub license_count: Option<i64>,
    pub license_count_hard_limit: Option<bool>,
    pub disassociate_when_not_found: Option<bool>,
    pub consumed_licenses: Option<i64>,
    pub status: Option<String>,
    pub owner_account_id: Option<String>,
    pub consumed_license_summary_list: Option<Vec<ConsumedLicenseSummary>>,
    pub managed_resource_summary_list: Option<Vec<ManagedResourceSummary>>,
    pub product_information_list: Option<Vec<ProductInformation>>,
    pub automated_discovery_information: Option<AutomatedDiscoveryInformation>,
    pub license_expiry: Option<i64>,
    /// The member the snapshot does not declare; see
    /// [`GetLicenseConfigurationOutput::consumed_licenses_by_stopped_instances`],
    /// which the listed element reports the same count through.
    pub consumed_licenses_by_stopped_instances: Option<i64>,
}
