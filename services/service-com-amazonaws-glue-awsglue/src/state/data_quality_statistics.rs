// SPDX-License-Identifier: CC0-1.0

//! The data quality STATISTICS this account holds, across the two surfaces that record one.
//!
//! A statistic is one measurement of one dataset, and a datapoint of it is what that
//! measurement answered at one instant ([`super::data_quality_profiles`] is where a statistic's
//! identity and history live). Two surfaces record such a datapoint:
//!
//! * a ruleset evaluation run of THIS service measures things about its dataset on the way and
//!   records them as the datapoints of the profile it mints
//!   ([`DataQualityProfileEntry::statistics`]); and
//! * `PublishDataQualityResultV2` hands this service the statistics an evaluation that ran
//!   elsewhere measured ([`PublishedDataQualityResultEntry::statistics`]), each already naming
//!   the profile and the run its publisher measured it in.
//!
//! `ListDataQualityStatistics` reports both — "retrieves a list of data quality statistics" of
//! the account — so the two are read through ONE view ([`StoredStatistic`]) that answers the
//! members a listing narrows by, orders by and reports, whichever surface recorded the
//! datapoint.

use super::*;

use crate::ops::types::{RunIdentifier, StatisticSummary, TimestampedInclusionAnnotation};

/// One statistic datapoint this account holds, whichever surface recorded it.
///
/// Borrowed from the store rather than copied out of it, so a listing projects what is stored
/// and reports nothing computed afresh.
#[derive(Debug, Clone, Copy)]
pub enum StoredStatistic<'a> {
    /// A measurement one ruleset evaluation run of this service took, held as a datapoint of
    /// the profile that run recorded.
    Measured {
        /// The profile holding the datapoint, which is what names its `ProfileId`, the run it
        /// was measured in, the dataset it is about and the annotation written for it.
        profile: &'a DataQualityProfileEntry,
        /// The datapoint itself.
        statistic: &'a ProfileStatistic,
    },
    /// A statistic summary a publish carried, held on the published result it arrived with.
    Published {
        /// The published result holding it, whose own instant is what orders a summary that
        /// states none.
        result: &'a PublishedDataQualityResultEntry,
        /// This summary's place in the list the publish carried, which is what separates two
        /// summaries of one result in the listing's order.
        position: usize,
        /// The summary as it was published.
        statistic: &'a StatisticSummary,
    },
}

impl<'a> StoredStatistic<'a> {
    /// The `StatisticId` this datapoint is of, or `None` for a published summary that names
    /// none.
    ///
    /// Taken BY VALUE (the view is `Copy`), so the id borrows the store this datapoint was read
    /// out of rather than the view itself — which is what lets a caller collect the ids of a set
    /// of datapoints.
    pub fn statistic_id(self) -> Option<&'a str> {
        match self {
            Self::Measured { statistic, .. } => Some(statistic.statistic_id.as_str()),
            Self::Published { statistic, .. } => statistic.statistic_id.as_deref(),
        }
    }

    /// The `ProfileId` this datapoint belongs to, or `None` for a published summary that names
    /// none. Taken by value for the reason [`Self::statistic_id`] is.
    pub fn profile_id(self) -> Option<&'a str> {
        match self {
            Self::Measured { profile, .. } => Some(profile.id.as_str()),
            Self::Published { statistic, .. } => statistic.profile_id.as_deref(),
        }
    }

    /// `StatisticSummary$RecordedOn`: "the timestamp when the statistic was recorded", which is
    /// the instant a listing orders by and the one its timestamp filter is applied to.
    ///
    /// A measured datapoint was recorded when the run that took it finished. A published one
    /// states its own instant, and one that states none is ordered by when it was published —
    /// the one instant every published result has, exactly as the published results' own
    /// listing orders such a record.
    pub fn recorded_on(&self) -> SystemTime {
        match self {
            Self::Measured { profile, .. } => profile.recorded_on,
            Self::Published { result, statistic, .. } => statistic
                .recorded_on
                .as_ref()
                .and_then(date_time_instant)
                .unwrap_or(result.published_on),
        }
    }

    /// This datapoint's place in a listing of the account's statistics, as that listing's
    /// continuation token renders it: the shared history cursor ([`history_page_cursor`]) over
    /// the instant the listing orders by and an address that separates two datapoints recorded
    /// in the same nanosecond — the profile and statistic a measured one is, the result and
    /// the position a published one arrived at.
    pub fn page_cursor(&self) -> String {
        match self {
            Self::Measured { profile, statistic } => history_page_cursor(
                self.recorded_on(),
                &format!("{}:{}", profile.id, statistic.statistic_id),
            ),
            Self::Published {
                result, position, ..
            } => history_page_cursor(self.recorded_on(), &format!("{}:{position:06}", result.id)),
        }
    }

    /// The annotation this datapoint was STORED with: for a published statistic summary the
    /// one its publisher sent, and for a measurement of this service's own evaluation nothing,
    /// because a measurement is recorded unannotated.
    ///
    /// What a datapoint CARRIES is resolved over this and the writes that annotated it
    /// ([`ComAmazonawsGlueAwsglueState::stored_statistic_annotation`]); this is only what is
    /// stored.
    pub fn published_inclusion_annotation(&self) -> Option<&TimestampedInclusionAnnotation> {
        match self {
            Self::Measured { .. } => None,
            Self::Published { statistic, .. } => statistic.inclusion_annotation.as_ref(),
        }
    }

    /// This datapoint as the modelled `StatisticSummary` a listing reports, carrying
    /// `inclusion_annotation` as the annotation written over it
    /// ([`ComAmazonawsGlueAwsglueState::stored_statistic_annotation`] resolves that, because
    /// an annotation is the account's record and not the datapoint's own).
    ///
    /// A published summary is served back exactly as it was published, as every other read of a
    /// published result serves one. A measured datapoint is projected from what is stored: the
    /// ids it was recorded under, the run that measured it, the metric's own name and the level
    /// it was measured at ([`ProfileStatistic::statistic_name`]), the value and the dataset it
    /// is about. `DistributionValue` and `StatisticProperties` carry nothing, because a
    /// measurement of this service's own evaluation is one double and nothing has described it.
    pub fn to_statistic_summary(
        &self,
        inclusion_annotation: Option<TimestampedInclusionAnnotation>,
    ) -> StatisticSummary {
        match self {
            Self::Published { statistic, .. } => StatisticSummary {
                inclusion_annotation,
                ..(*statistic).clone()
            },
            Self::Measured { profile, statistic } => StatisticSummary {
                statistic_id: Some(statistic.statistic_id.clone()),
                profile_id: Some(profile.id.clone()),
                // "The Run Identifier": the evaluation run that took this measurement. It is
                // no JOB run — a run this service started is not a job run
                // ([`DataQualityResultEntry::to_result_description`] reports the same of a
                // result's job members) — so that member carries nothing.
                run_identifier: Some(RunIdentifier {
                    run_id: Some(profile.run_id.clone()),
                    job_run_id: None,
                }),
                statistic_name: Some(statistic.statistic_name().to_string()),
                double_value: statistic.value,
                distribution_value: None,
                evaluation_level: Some(statistic.evaluation_level().to_string()),
                // "The list of columns referenced by the statistic": the one column a column
                // level measurement is about, and nothing for one taken over the whole dataset.
                columns_referenced: statistic
                    .column_referenced()
                    .map(|column| vec![column.to_string()]),
                // "The list of datasets referenced by the statistic": the catalog table the run
                // measured, as that run addressed it.
                referenced_datasets: Some(vec![profile.table.table_name.clone()]),
                statistic_properties: None,
                recorded_on: Some(to_date_time(profile.recorded_on)),
                // "The inclusion annotation for the statistic": the annotation written over
                // this datapoint, by the write that named its profile or the one that named
                // the datapoint itself.
                inclusion_annotation,
            },
        }
    }
}

/// The statistics this account holds, as `ListDataQualityStatistics` reads them.
impl ComAmazonawsGlueAwsglueState {
    /// Every statistic datapoint this account holds, whichever surface recorded it.
    ///
    /// `pub(super)` rather than private, because the annotations written over these datapoints
    /// ([`super::data_quality_statistic_annotations`]) resolve against the same set: one view
    /// of the account's datapoints, read by everything that addresses one.
    pub(super) fn stored_data_quality_statistics(
        &self,
    ) -> impl Iterator<Item = StoredStatistic<'_>> {
        let measured = self.data_quality_profiles.iter().flat_map(|profile| {
            profile
                .statistics
                .iter()
                .map(move |statistic| StoredStatistic::Measured { profile, statistic })
        });
        let published = self.published_data_quality_results.iter().flat_map(|result| {
            result
                .statistics
                .iter()
                .flatten()
                .enumerate()
                .map(move |(position, statistic)| StoredStatistic::Published {
                    result,
                    position,
                    statistic,
                })
        });
        measured.chain(published)
    }

    /// Whether this account holds a data quality profile under `profile_id`.
    ///
    /// A profile is one a run of this service recorded, and it is also one a publish named for
    /// the statistics it carried — both are addresses the account holds datapoints under, so
    /// both answer this question the same way.
    pub fn holds_data_quality_profile(&self, profile_id: &str) -> bool {
        self.data_quality_profile(profile_id).is_some()
            || self
                .stored_data_quality_statistics()
                .any(|stored| stored.profile_id() == Some(profile_id))
    }

    /// The statistic datapoints a listing's criteria admit, newest recorded first, each paired
    /// with the cursor that listing pages it by.
    ///
    /// Each criterion the request names NARROWS the account's statistics and one it leaves out
    /// narrows nothing: the `ProfileId` and `StatisticId` to the datapoints recorded under
    /// them, and the `TimestampFilter` to the instant window it describes — read exactly as
    /// every other filtered listing of this service reads such a window
    /// ([`instant_window_admits`]). The order is the one this service's histories report, newest
    /// first, with the datapoint's own address breaking a tie between two recorded in the same
    /// nanosecond, so it is total and the same on every call.
    pub fn data_quality_statistics(
        &self,
        profile_id: Option<&str>,
        statistic_id: Option<&str>,
        recorded_before: Option<&::aws_smithy_types::DateTime>,
        recorded_after: Option<&::aws_smithy_types::DateTime>,
    ) -> Vec<(String, StoredStatistic<'_>)> {
        // Each admitted datapoint is paired with its ordering key ONCE, so the sort below does
        // not rebuild a key per probe.
        let mut ordered: Vec<(String, StoredStatistic<'_>)> = self
            .stored_data_quality_statistics()
            .filter(|stored| profile_id.is_none_or(|wanted| stored.profile_id() == Some(wanted)))
            .filter(|stored| {
                statistic_id.is_none_or(|wanted| stored.statistic_id() == Some(wanted))
            })
            .filter(|stored| {
                instant_window_admits(stored.recorded_on(), recorded_before, recorded_after)
            })
            .map(|stored| (stored.page_cursor(), stored))
            .collect();
        ordered.sort_by(|(left, _), (right, _)| right.cmp(left));
        ordered
    }
}
