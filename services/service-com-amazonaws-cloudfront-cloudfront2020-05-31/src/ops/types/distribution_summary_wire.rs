// SPDX-License-Identifier: CC0-1.0

//! `DistributionSummary`: one distribution as every CloudFront distribution LISTING reports
//! it, declared from this crate's own overlay model.
//!
//! The `@generated` marker is absent on purpose, and this declaration is hand-written at a
//! generated path: the published model snapshot in `smithy-model/` is kept EXACTLY as
//! shipped, and this is the one shape whose published member list is not the one the service
//! serializes — AWS carries two elements on every distribution summary that the snapshot
//! declares nowhere on it — so the shape is declared from the overlay model
//! `smithy-model/local-additions-distribution-summary.json` instead (see
//! `smithy-model/LOCAL-ADDITIONS.md`):
//!
//! * `Logging` — the access-logging configuration the summarized distribution runs under:
//!   the same four-element block (`Enabled`, `IncludeCookies`, `Bucket`, `Prefix`) its own
//!   `DistributionConfig` carries, which is the modelled shape this member targets.
//! * `AdminEnabled` — whether the distribution is administratively enabled.
//!
//! The overlay restates every member the snapshot declares against the snapshot's own target
//! shapes, so the member names, their targets and their `@required` traits are captured
//! exactly as the snapshot spells them, and only the two elements above are the service's.
//! Nothing about the wire is hand-written: the member names, the shape id, the element order
//! and the constraints all come from a model file. The two added elements sit where the one
//! configuration shape that describes them puts them — `Logging` between `Comment` and
//! `PriceClass`, as `DistributionConfig` orders it, and `AdminEnabled` beside the
//! distribution's own `Enabled`.
//!
//! What each member HOLDS is read off the one stored record
//! (`crate::state::StoredDistribution::to_summary`), so a summary and the distribution's own
//! `GetDistribution` can never disagree.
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

/// The summary every distribution listing serves one stored distribution as. Declared from
/// the overlay model — it carries the two elements the snapshot declares nowhere (see the
/// module docs).
#[smithy_macros::smithy(
    shape = "com.amazonaws.cloudfront#DistributionSummary",
    model = "smithy-model/local-additions-distribution-summary.json"
)]
#[derive(Debug, Clone)]
pub struct DistributionSummary {
    pub id: String,
    pub arn: String,
    pub e_tag: Option<String>,
    pub status: String,
    pub last_modified_time: ::aws_smithy_types::DateTime,
    pub domain_name: String,
    pub aliases: Aliases,
    pub origins: Origins,
    pub origin_groups: Option<OriginGroups>,
    pub default_cache_behavior: DefaultCacheBehavior,
    pub cache_behaviors: CacheBehaviors,
    pub custom_error_responses: CustomErrorResponses,
    pub comment: String,
    /// One of the two elements the snapshot does not declare on this shape: the
    /// access-logging configuration this distribution runs under, as its stored
    /// `DistributionConfig` carries it.
    pub logging: Option<LoggingConfig>,
    pub price_class: String,
    pub enabled: bool,
    /// The other element the snapshot does not declare: whether the distribution is
    /// administratively enabled (`crate::state::ADMIN_ENABLED` states what decides it).
    pub admin_enabled: Option<bool>,
    pub viewer_certificate: ViewerCertificate,
    pub restrictions: Restrictions,
    pub web_acl_id: String,
    pub http_version: String,
    pub is_ipv6_enabled: bool,
    pub alias_icp_recordals: Option<Vec<AliasICPRecordal>>,
    pub staging: bool,
    pub connection_mode: Option<String>,
    pub anycast_ip_list_id: Option<String>,
    pub viewer_mtls_config: Option<ViewerMtlsConfig>,
    pub connection_function_association: Option<ConnectionFunctionAssociation>,
}
