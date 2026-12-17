// SPDX-License-Identifier: CC0-1.0

//! The RULES a usage limit of a cluster is created, refused and reported under.
//!
//! One home for what a usage limit IS — the feature it meters, the limit type
//! that feature is metered by, the defaults an absent member takes, the id it is
//! identified by — and for the refusals a request that describes no limit this
//! service can meter earns: the amount, the feature-and-limit-type pairing, and
//! the one action a feature may carry only once.

use super::*;

/// `UsageLimit$Period` when `CreateUsageLimit` names none.
///
/// Source: `smithy_query(query="doc", shape="CreateUsageLimitMessage",
/// member="Period")` — "The default is monthly."
pub const DEFAULT_USAGE_LIMIT_PERIOD: &str = "monthly";

/// `UsageLimit$BreachAction` when `CreateUsageLimit` names none.
///
/// Source: `smithy_query(query="doc", shape="CreateUsageLimitMessage",
/// member="BreachAction")` — "The default is log."
pub const DEFAULT_USAGE_LIMIT_BREACH_ACTION: &str = "log";

/// The `LimitType` each `FeatureType` is limited by, which is a property of the
/// FEATURE rather than a choice: a feature metered in minutes takes `time`, one
/// metered in terabytes takes `data-scanned`.
///
/// Source: `smithy_query(query="doc", shape="CreateUsageLimitMessage",
/// member="LimitType")` — "If FeatureType is spectrum, then LimitType must be
/// data-scanned. If FeatureType is concurrency-scaling, then LimitType must be
/// time. If FeatureType is cross-region-datasharing, then LimitType must be
/// data-scanned. If FeatureType is extra-compute-for-automatic-optimization,
/// then LimitType must be time." The keys are every value of
/// `UsageLimitFeatureType`.
pub const USAGE_LIMIT_FEATURE_LIMIT_TYPES: [(&str, &str); 4] = [
    ("spectrum", "data-scanned"),
    ("concurrency-scaling", "time"),
    ("cross-region-datasharing", "data-scanned"),
    ("extra-compute-for-automatic-optimization", "time"),
];

/// The one `LimitType` this feature may be limited by, or `None` for a feature
/// the model does not declare.
pub fn usage_limit_type_of_feature(feature_type: &str) -> Option<&'static str> {
    USAGE_LIMIT_FEATURE_LIMIT_TYPES
        .iter()
        .find(|(feature, _)| *feature == feature_type)
        .map(|(_, limit_type)| *limit_type)
}

/// A fresh `UsageLimitId`.
///
/// A usage limit is "identified by the returned usage limit identifier"
/// (`smithy_query(query="doc", operation="CreateUsageLimit")`): the id is minted
/// by the service, carries nothing from the request, and is what every later
/// call names the limit by — so it is drawn per call rather than derived from
/// the limit's own values, and the minted id is STORED so every read of that
/// limit reports the same one.
///
/// Minted by the same generator this crate already uses for its other
/// wire-visible 8-4-4-4-12 lowercase-hex value, the awsQuery envelope's
/// `<RequestId>`: a per-process sequence number digested with the wall clock, so
/// two limits created in the same nanosecond still get different ids and no new
/// dependency is needed.
pub fn new_usage_limit_id() -> String {
    crate::service::query_error_envelope::new_request_id()
}

/// Why an `Amount` of nought or less is refused.
///
/// Amazon Redshift's own wording for this error class: fixed text with no
/// variable part at all — the sentence is about the member's domain ("The value
/// must be a positive number", `smithy_query(query="doc",
/// shape="CreateUsageLimitMessage", member="Amount")`) rather than about the
/// value the request carried, so a caller matching it sees the same sentence
/// whatever non-positive amount it sent.
pub const USAGE_LIMIT_NON_POSITIVE_AMOUNT: &str =
    "Usage limit amount can not be a non-positive value.";

/// One value of `UsageLimitFeatureType` / `UsageLimitLimitType` as the refusals
/// of this family spell it: upper case, with the hyphens of the wire value as
/// underscores (`spectrum` -> `SPECTRUM`, `data-scanned` -> `DATA_SCANNED`).
fn usage_limit_enum_spelling(value: &str) -> String {
    value.to_ascii_uppercase().replace('-', "_")
}

/// Why a `LimitType` that is not the one its `FeatureType` is metered by is
/// refused.
///
/// Amazon Redshift's wording for this error class names the FEATURE and the
/// limit types that feature supports, rather than the value the request
/// carried: the limit type is a property of the feature
/// ([`USAGE_LIMIT_FEATURE_LIMIT_TYPES`]), so the sentence states what the
/// feature admits and the caller compares its own request against it. Both the
/// feature and the limit types are spelled as this family spells enum values
/// ([`usage_limit_enum_spelling`]), and the list is bracketed because a feature
/// may admit more than one.
pub fn usage_limit_limit_type_refusal(feature_type: &str) -> String {
    let admitted: Vec<String> = USAGE_LIMIT_FEATURE_LIMIT_TYPES
        .iter()
        .filter(|(feature, _)| *feature == feature_type)
        .map(|(_, limit_type)| usage_limit_enum_spelling(limit_type))
        .collect();
    format!(
        "{} feature supports only following LimitTypes: [{}]",
        usage_limit_enum_spelling(feature_type),
        admitted.join(", ")
    )
}

/// The `BreachAction` that turns the feature off for the rest of the period:
/// "disable - To disable the feature until the next usage period begins"
/// (`smithy_query(query="doc", shape="UsageLimit", member="BreachAction")`).
pub const USAGE_LIMIT_BREACH_ACTION_DISABLE: &str = "disable";

/// Whether `limits` already holds a limit on this cluster's feature that
/// DISABLES the feature when it is breached.
///
/// A cluster carries as many usage limits per feature as a caller cares to set
/// — repeating a configuration mints another limit rather than being refused —
/// but only ONE of them can be the limit that turns the feature off: two limits
/// disabling one feature at different amounts describe no state the feature can
/// be in. So this is the one condition a create or a modify that would add a
/// second such limit is refused on
/// ([`USAGE_LIMIT_ONE_DISABLE_PER_FEATURE`]).
pub fn feature_already_has_a_disabling_limit(
    limits: &[CreateUsageLimitOutput],
    cluster_identifier: &str,
    feature_type: &str,
) -> bool {
    limits.iter().any(|limit| {
        limit.cluster_identifier.as_deref() == Some(cluster_identifier)
            && limit.feature_type.as_deref() == Some(feature_type)
            && limit.breach_action.as_deref() == Some(USAGE_LIMIT_BREACH_ACTION_DISABLE)
    })
}

/// Why a second limit that disables the same feature of the same cluster is
/// refused ([`feature_already_has_a_disabling_limit`]).
///
/// Amazon Redshift's own wording for this error class: fixed text with no
/// variable part and no trailing period, naming the action in the spelling this
/// family's refusals use ([`usage_limit_enum_spelling`]) — the sentence is about
/// the rule rather than about the limit the request would have added, so a
/// caller matching it sees the same sentence for every feature and cluster.
pub const USAGE_LIMIT_ONE_DISABLE_PER_FEATURE: &str =
    "Only one DISABLE usage limit allowed per feature";

/// `DescribeUsageLimits`'s own `MaxRecords` window.
///
/// The bounds are the family's ([`MAX_RECORDS_WINDOW`]) — the operation
/// publishes the same 20..100 page size every paginated `Describe*` of this
/// service does — but a page size ABOVE the maximum is REFUSED here rather than
/// served clamped ([`AboveWindowMaximum::Refused`]): recorded behaviour, which
/// is what distinguishes this window from the rest of the family's, and the
/// refusal is the same out-of-window sentence a page size below the minimum
/// earns ([`max_records_out_of_window_message`]).
pub const USAGE_LIMIT_MAX_RECORDS_WINDOW: MaxRecordsWindow = MaxRecordsWindow {
    above_maximum: AboveWindowMaximum::Refused,
    ..MAX_RECORDS_WINDOW
};
