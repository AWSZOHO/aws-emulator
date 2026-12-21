// SPDX-License-Identifier: CC0-1.0

//! The group metrics collection enabled for an Auto Scaling group: which of the service's
//! own group metrics one group aggregates to CloudWatch, and at what granularity.
//!
//! Metrics collection is a fact about ONE group, so it is stored on [`StoredGroup`] itself
//! ([`StoredGroup::enabled_metrics`]): the one collection `EnableMetricsCollection` writes
//! into, `DisableMetricsCollection` takes out of, `DescribeAutoScalingGroups` projects
//! from, and the group's own delete takes with the group. Nothing in this crate holds a
//! second copy.
//!
//! # What a request names
//!
//! The metrics a request may name are the service's own catalog
//! ([`super::METRIC_COLLECTION_TYPES`], the same set `DescribeMetricCollectionTypes`
//! publishes, checked through [`super::is_valid_metric_collection_type`]), and a request
//! that names none names every one of them: "if you specify Granularity and don't specify
//! any metrics, all metrics are enabled" (`EnableMetricsCollectionQuery$Metrics`) and "if
//! you omit this property, all metrics are disabled"
//! (`DisableMetricsCollectionQuery$Metrics`). A name outside the catalog names no metric of
//! this service, so the request is refused and nothing is written
//! ([`MetricsRefusal::UnknownMetrics`]).
//!
//! The granularity an enable asks for is checked the same way, against the granularities
//! the same catalog publishes ([`super::METRIC_GRANULARITIES`]): "the only valid value is
//! 1Minute" (`EnableMetricsCollectionQuery$Granularity`) — after the LENGTH this service holds
//! that member to ([`MAX_GRANULARITY_LENGTH`]), since a value no `Granularity` could carry is
//! refused by the clause about that bound rather than by the enumeration of the valid ones.
//!
//! # What the collection holds
//!
//! It is keyed by metric name, so naming a metric twice in one request, or naming one a
//! later request names again, leaves ONE entry: a metric is either collected or it is not.
//! Beside the name it holds the granularity that metric is collected at, which is what the
//! group reports for it. Disabling a metric that is not collected takes nothing out, and is
//! served rather than refused — the group is left in the state the request asked for either
//! way.

use std::collections::BTreeMap;

use crate::ops::types::EnabledMetric;

use super::StoredGroup;

/// The group metrics collected for ONE group: the granularity each is collected at, keyed
/// by the metric name.
///
/// A map rather than a list, because a metric is either collected or it is not: a request
/// naming the same metric twice enables one, and the group reports one entry per collected
/// metric.
pub type EnabledMetrics = BTreeMap<String, String>;

/// Why a metrics-collection change could not be recorded, for the operation to answer the
/// error class the situation belongs to.
///
/// A value-set refusal carries nothing from the request: this service answers a request that
/// names a value outside an enumerated member's own set by reporting that set
/// ([`valid_metric_collection_types_message`], [`valid_metrics_granularity_message`]), the
/// same form it refuses an unserved policy type with. A value past a member's own LENGTH is a
/// different class — the constraint clause states the value it counted
/// ([`MetricsRefusal::GranularityTooLong`]) — and is decided first.
#[derive(Debug, PartialEq, Eq)]
pub enum MetricsRefusal {
    /// The request names at least one metric outside this service's own catalog.
    UnknownMetrics,
    /// The request asks for a granularity the service does not aggregate at.
    UnknownGranularity,
    /// The `Granularity` the request carries is longer than the bound this service holds that
    /// member to ([`MAX_GRANULARITY_LENGTH`]); carries the value, which that clause quotes.
    GranularityTooLong(String),
}

impl MetricsRefusal {
    /// What the caller is told. ONE spelling per situation, so no two writers of a group's
    /// metrics collection refuse the same request differently.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::UnknownMetrics => valid_metric_collection_types_message(),
            Self::UnknownGranularity => valid_metrics_granularity_message(),
            Self::GranularityTooLong(granularity) => {
                granularity_too_long_message(granularity)
            }
        }
    }
}

impl StoredGroup {
    /// Collect the metrics `requested` names — or every metric of the catalog when it names
    /// none — at `granularity`.
    ///
    /// The granularity and every metric name are checked BEFORE the first write, so a
    /// refused request leaves the group's metrics collection exactly as it was. A metric
    /// already collected is left collected, at the granularity this request asks for.
    pub fn enable_metrics_collection(
        &mut self,
        requested: &[String],
        granularity: &str,
    ) -> Result<(), MetricsRefusal> {
        validate_metrics_collection_members(requested, Some(granularity))?;
        for metric in named_metrics(requested)? {
            self.enabled_metrics
                .insert(metric, granularity.to_string());
        }
        Ok(())
    }

    /// Stop collecting the metrics `requested` names — or every metric of the catalog when
    /// it names none.
    ///
    /// Every name is checked BEFORE the first write, for the same reason. A metric that is
    /// not collected is left uncollected.
    pub fn disable_metrics_collection(
        &mut self,
        requested: &[String],
    ) -> Result<(), MetricsRefusal> {
        validate_metrics_collection_members(requested, None)?;
        let named = named_metrics(requested)?;
        for metric in named {
            self.enabled_metrics.remove(&metric);
        }
        Ok(())
    }

    /// This group's metrics collection as the API reports it — one `EnabledMetric` each.
    ///
    /// THE ONE projection of a stored entry onto the wire shape, so every read of the group
    /// reports a collected metric identically. Reported in the order the service's own
    /// catalog publishes the metrics, so what a group reports depends on which metrics are
    /// collected and never on the order the requests that enabled them arrived in.
    #[must_use]
    pub fn enabled_metric_views(&self) -> Vec<EnabledMetric> {
        super::METRIC_COLLECTION_TYPES
            .iter()
            .filter_map(|metric| {
                self.enabled_metrics
                    .get(*metric)
                    .map(|granularity| EnabledMetric {
                        metric: Some((*metric).to_string()),
                        granularity: Some(granularity.clone()),
                    })
            })
            .collect()
    }
}

/// The values a request carries for a group's metrics collection, checked against the rules
/// that are about the REQUEST rather than about the group it names: the granularity against
/// the bound this service holds that member to and then against the ones it aggregates at,
/// where the request states one, and every metric name against the catalog it publishes
/// ([`named_metrics`]).
///
/// The ORDER of the two granularity rules is part of the contract: a member's own LENGTH is a
/// constraint on the request, so a value past it is refused with the constraint clause naming
/// that bound, and the enumeration of the values the service aggregates at is only reached by
/// a value the member could have carried at all. A caller fixing the fault it is told about
/// otherwise trims nothing and re-sends the same over-long value.
///
/// Separate from the writers below because a request's own values are checked BEFORE the
/// group it names is resolved, so an unusable value is refused with that value's own
/// sentence rather than reported as the group another member names; both writers call it
/// too, so a caller that has the group in hand cannot skip a rule.
pub fn validate_metrics_collection_members(
    requested: &[String],
    granularity: Option<&str>,
) -> Result<(), MetricsRefusal> {
    if let Some(granularity) = granularity {
        if granularity.chars().count() > MAX_GRANULARITY_LENGTH {
            return Err(MetricsRefusal::GranularityTooLong(granularity.to_string()));
        }
        if !super::is_valid_metric_granularity(granularity) {
            return Err(MetricsRefusal::UnknownGranularity);
        }
    }
    named_metrics(requested)?;
    Ok(())
}

/// How long a `Granularity` this service will read at all: the bound Amazon EC2 Auto Scaling
/// holds that member to, which is TIGHTER than the `XmlStringMaxLen255` the model declares for
/// it, so the boundary validator admits a value this bound refuses.
///
/// Counted in CHARACTERS, which is what a `@length` counts.
pub const MAX_GRANULARITY_LENGTH: usize = 63;

/// The sentence a request whose `Granularity` is longer than [`MAX_GRANULARITY_LENGTH`] is
/// refused with: the standard clause this service states for a value outside the bounds it has
/// to satisfy ([`super::constraint_violation_message`]), quoting the value the request carried,
/// naming the member as the wire names it, and stating the bound it missed.
#[must_use]
pub fn granularity_too_long_message(granularity: &str) -> String {
    super::constraint_violation_message(
        granularity,
        "granularity",
        &format!("Member must have length less than or equal to {MAX_GRANULARITY_LENGTH}"),
    )
}

/// The metrics a request names: the ones it listed, or the whole catalog when it listed
/// none.
///
/// A name outside the catalog is refused here, so neither an enable nor a disable can write
/// a metric this service does not have.
pub fn named_metrics(requested: &[String]) -> Result<Vec<String>, MetricsRefusal> {
    if requested.is_empty() {
        return Ok(super::METRIC_COLLECTION_TYPES
            .iter()
            .map(|metric| (*metric).to_string())
            .collect());
    }
    if requested
        .iter()
        .any(|candidate| !super::is_valid_metric_collection_type(candidate))
    {
        return Err(MetricsRefusal::UnknownMetrics);
    }
    Ok(requested.to_vec())
}

/// The sentence a request naming a metric outside this service's own catalog is refused
/// with: the metric-collection types the caller has to choose from, read in order from the
/// catalog the service publishes ([`super::METRIC_COLLECTION_TYPES`]), and nothing from the
/// request.
///
/// The sentence around the bracketed set is this service's own fixed text for the refusal
/// class — the member's valid values named by the kind of value they are — so only the set
/// and its order vary, with the catalog.
#[must_use]
pub fn valid_metric_collection_types_message() -> String {
    format!(
        "Valid metrics collection types are: [{}].",
        super::METRIC_COLLECTION_TYPES.join(", ")
    )
}

/// The sentence a request asking for a granularity this service does not aggregate at is
/// refused with.
///
/// The counterpart of [`valid_metric_collection_types_message`] for the granularity member,
/// in the wording this refusal class carries: the subject stays plural (`metrics`) while the
/// thing named is singular (`granularity type is`). Every word of it is fixed text; its ONE
/// variable part is the bracketed enumeration of the granularities the service accepts, read
/// from the catalog it publishes ([`super::METRIC_GRANULARITIES`], what
/// `DescribeMetricCollectionTypes` reports as `Granularities`) rather than written out
/// here, so the sentence states the very set the request was checked against.
#[must_use]
pub fn valid_metrics_granularity_message() -> String {
    format!(
        "Valid metrics granularity type is: [{}].",
        super::METRIC_GRANULARITIES.join(", ")
    )
}
