// SPDX-License-Identifier: CC0-1.0

//! The inclusion ANNOTATIONS this account holds over the datapoints of its data quality
//! statistics.
//!
//! A datapoint is one measurement of one dataset, held under the profile that recorded it
//! ([`super::data_quality_statistics`] is the view every read of a datapoint goes through).
//! Two writes annotate such a datapoint, and both say the same thing about it — whether it
//! counts when an anomaly-detection model is trained:
//!
//! * `PutDataQualityProfileAnnotation` annotates "all datapoints for a Profile", so what it
//!   writes is kept once on the profile ([`DataQualityProfileEntry::inclusion_annotation`]);
//!   and
//! * `BatchPutDataQualityStatisticAnnotation` annotates "datapoints over time for a specific
//!   data quality statistic", naming a profile AND a statistic per entry, so what it writes
//!   belongs to one datapoint and is kept HERE, keyed by that pair.
//!
//! A datapoint can therefore have been annotated by either write, and the annotation it
//! carries is the one the LAST write to it wrote ([`last_written_annotation`]): the profile's
//! own write covers every datapoint it holds, and the datapoint's own write covers that one
//! datapoint, so neither is permanently shadowed by the other. Every read of a datapoint —
//! the statistics listing, the annotations listing and the model trained over the statistic's
//! history — resolves the annotation the same way, so one write cannot be visible through one
//! read and not another.
//!
//! That ordering rule is INFERRED, not recorded: each write's own scope is documented (one
//! annotates every datapoint of a profile, the other the datapoints of one statistic) while
//! nothing states which of two writes to the same datapoint wins, so the later instant is taken
//! to win on the ground that both wrote the same thing about that datapoint. A recording that
//! shows otherwise is what would change it.

use super::*;

use crate::ops::types::{StatisticAnnotation, TimestampedInclusionAnnotation};

/// Ceiling on the datapoint annotations this account keeps.
///
/// This emulator's own capacity, NOT an AWS quota, for the reason every other ceiling here is
/// stated: a batch annotation write is reachable by any caller and each entry of it addresses
/// one datapoint, so the number of pairs one process will hold is bounded. Re-annotating a
/// pair already held keeps the count where it is; only a pair nothing has annotated yet adds
/// to it, which is the distinction the one call site enforcing this ceiling reads it by:
/// `crate::ops::batch_put_data_quality_statistic_annotation`, which counts the pairs a batch
/// would ADD ([`ComAmazonawsGlueAwsglueState::holds_data_quality_statistic_annotation`]) and
/// refuses the whole batch before any of it is written, so the write below is reached only
/// for a batch that fits.
pub const MAX_DATA_QUALITY_STATISTIC_ANNOTATIONS: usize = 10_000;

/// One inclusion annotation written over ONE datapoint.
#[derive(Debug, Clone)]
pub struct DatapointAnnotationEntry {
    /// The `InclusionAnnotationValue` the write applied to the datapoint.
    pub value: String,
    /// When it was written, which is `TimestampedInclusionAnnotation$LastModifiedOn` — "the
    /// timestamp when the inclusion annotation was last modified" — wherever a read reports
    /// this annotation.
    pub modified_on: SystemTime,
}

/// The key one datapoint's annotation is held under: the profile holding the datapoint and
/// the statistic it is a datapoint of, which together are the whole address a
/// `DatapointInclusionAnnotation` names.
fn datapoint_annotation_key(profile_id: &str, statistic_id: &str) -> (String, String) {
    (profile_id.to_string(), statistic_id.to_string())
}

/// The annotation one datapoint carries, out of the two writes that can have annotated it:
/// the one the LAST of them wrote.
///
/// Both writes annotate the same thing — the datapoint — so the later instant wins whichever
/// write it came from, and a tie goes to the write that named this datapoint alone, as the
/// more specific of the two. A datapoint neither write has touched carries no annotation at
/// all, which is what an absent `InclusionAnnotation` member reports.
fn last_written_annotation(
    datapoint: Option<(&str, SystemTime)>,
    profile_wide: Option<(&str, SystemTime)>,
) -> Option<(String, SystemTime)> {
    match (datapoint, profile_wide) {
        (Some((value, written_on)), Some((wide_value, wide_written_on))) => {
            if wide_written_on > written_on {
                Some((wide_value.to_string(), wide_written_on))
            } else {
                Some((value.to_string(), written_on))
            }
        }
        (Some((value, written_on)), None) | (None, Some((value, written_on))) => {
            Some((value.to_string(), written_on))
        }
        (None, None) => None,
    }
}

/// The annotations written over this account's statistic datapoints, as the batch write
/// records them and as every read of a datapoint resolves them.
impl ComAmazonawsGlueAwsglueState {
    /// The profiles this account holds a datapoint of the statistic `statistic_id` under.
    ///
    /// Resolved over the one view of the account's datapoints
    /// ([`ComAmazonawsGlueAwsglueState::stored_data_quality_statistics`]), so a datapoint a run
    /// measured and one a publish handed this service are both annotatable, exactly as both are
    /// listed. Answered as a SET, because a batch annotation write names one statistic across
    /// many profiles ("the list must refer to a single statisticId across multiple
    /// profileIds"): the addresses that resolve are read once per request and each entry is then
    /// a lookup, rather than a walk of the account's datapoints per entry.
    pub fn profiles_holding_data_quality_statistic(&self, statistic_id: &str) -> HashSet<&str> {
        self.stored_data_quality_statistics()
            .filter(|stored| stored.statistic_id() == Some(statistic_id))
            .filter_map(|stored| stored.profile_id())
            .collect()
    }

    /// Whether an annotation of this datapoint is already held, i.e. annotating it again
    /// REPLACES a record rather than adding one.
    pub fn holds_data_quality_statistic_annotation(
        &self,
        profile_id: &str,
        statistic_id: &str,
    ) -> bool {
        self.data_quality_statistic_annotations
            .contains_key(&datapoint_annotation_key(profile_id, statistic_id))
    }

    /// Annotate the datapoint of `statistic_id` held under `profile_id` with `value`, written
    /// at `now`.
    ///
    /// One record per datapoint: a second annotation of the same datapoint replaces the value
    /// and the instant, because `TimestampedInclusionAnnotation$LastModifiedOn` is when the
    /// annotation was LAST modified and a datapoint carries one annotation, not a history.
    pub fn annotate_data_quality_statistic(
        &mut self,
        profile_id: &str,
        statistic_id: &str,
        value: &str,
        now: SystemTime,
    ) {
        self.data_quality_statistic_annotations.insert(
            datapoint_annotation_key(profile_id, statistic_id),
            DatapointAnnotationEntry {
                value: value.to_string(),
                modified_on: now,
            },
        );
    }

    /// The annotation the datapoint at this address carries, and when it was written, or
    /// `None` while nothing has annotated it ([`last_written_annotation`] is the resolution).
    pub fn data_quality_statistic_annotation(
        &self,
        profile_id: &str,
        statistic_id: &str,
    ) -> Option<(String, SystemTime)> {
        last_written_annotation(
            self.data_quality_statistic_annotations
                .get(&datapoint_annotation_key(profile_id, statistic_id))
                .map(|entry| (entry.value.as_str(), entry.modified_on)),
            self.data_quality_profile(profile_id)
                .and_then(|profile| profile.timestamped_inclusion_annotation()),
        )
    }

    /// The annotation ONE stored datapoint carries, as the modelled
    /// `TimestampedInclusionAnnotation` every read of it reports.
    ///
    /// A datapoint nothing of this account has annotated carries what it was STORED with,
    /// which for a published statistic summary is the annotation its publisher sent and for a
    /// measured one is nothing.
    pub fn stored_statistic_annotation(
        &self,
        stored: &StoredStatistic<'_>,
    ) -> Option<TimestampedInclusionAnnotation> {
        let written = match (stored.profile_id(), stored.statistic_id()) {
            (Some(profile_id), Some(statistic_id)) => {
                self.data_quality_statistic_annotation(profile_id, statistic_id)
            }
            _ => None,
        };
        match written {
            Some((value, modified_on)) => Some(TimestampedInclusionAnnotation {
                value: Some(value),
                last_modified_on: Some(to_date_time(modified_on)),
            }),
            None => stored.published_inclusion_annotation().cloned(),
        }
    }

    /// Whether the datapoint of `statistic_id` under `profile_id` is part of what a model over
    /// that statistic's history is TRAINED on: every datapoint is, until a write annotates it
    /// out of the set ([`INCLUSION_ANNOTATION_EXCLUDE`]).
    ///
    /// The one question the model asks of an annotation, asked of the annotation the datapoint
    /// carries — so a write that named the profile and a write that named this datapoint move
    /// the training set the same way.
    pub fn data_quality_statistic_is_trained_on(
        &self,
        profile_id: &str,
        statistic_id: &str,
    ) -> bool {
        self.data_quality_statistic_annotation(profile_id, statistic_id)
            .is_none_or(|(value, _)| value != INCLUSION_ANNOTATION_EXCLUDE)
    }

    /// The annotated datapoints a listing's criteria admit, newest recorded first, each paired
    /// with the cursor that listing pages it by.
    ///
    /// "Retrieve annotations for a data quality statistic": the set is the account's
    /// datapoints that carry an annotation, narrowed and ordered exactly as the statistics
    /// listing narrows and orders the datapoints themselves
    /// ([`Self::data_quality_statistics`]) — the `ProfileId` and `StatisticId` to the
    /// datapoints recorded under them and the `TimestampFilter` to the instant window it
    /// describes, applied to the instant the statistic was RECORDED, which is the instant this
    /// listing reports as `StatisticAnnotation$StatisticRecordedOn`.
    pub fn data_quality_statistic_annotations(
        &self,
        profile_id: Option<&str>,
        statistic_id: Option<&str>,
        recorded_before: Option<&::aws_smithy_types::DateTime>,
        recorded_after: Option<&::aws_smithy_types::DateTime>,
    ) -> Vec<(String, StatisticAnnotation)> {
        self.data_quality_statistics(profile_id, statistic_id, recorded_before, recorded_after)
            .into_iter()
            .filter_map(|(cursor, stored)| {
                let annotation = self.stored_statistic_annotation(&stored)?;
                Some((
                    cursor,
                    StatisticAnnotation {
                        profile_id: stored.profile_id().map(str::to_string),
                        statistic_id: stored.statistic_id().map(str::to_string),
                        statistic_recorded_on: Some(to_date_time(stored.recorded_on())),
                        inclusion_annotation: Some(annotation),
                    },
                ))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An instant `seconds` past the epoch, as a write's own instant.
    fn at(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
    }

    /// One row of the table below: the case's name, what the datapoint's own write wrote, what
    /// the profile-wide write wrote, and the value the datapoint must carry.
    type AnnotationCase = (
        &'static str,
        Option<(&'static str, SystemTime)>,
        Option<(&'static str, SystemTime)>,
        Option<&'static str>,
    );

    /// A datapoint carries the annotation the LAST write to it wrote, whichever write that
    /// was, and none while neither has written one.
    ///
    /// The rows span the pairs of writes a datapoint can have behind it: neither, one of each
    /// alone, and both in each order plus the instant they tie on.
    #[test]
    fn a_datapoint_carries_the_annotation_the_last_write_wrote() {
        let cases: [AnnotationCase; 6] = [
            ("neither write", None, None, None),
            (
                "the datapoint's write alone",
                Some(("INCLUDE", at(10))),
                None,
                Some("INCLUDE"),
            ),
            (
                "the profile's write alone",
                None,
                Some(("EXCLUDE", at(10))),
                Some("EXCLUDE"),
            ),
            (
                "the datapoint's write last",
                Some(("INCLUDE", at(20))),
                Some(("EXCLUDE", at(10))),
                Some("INCLUDE"),
            ),
            (
                "the profile's write last",
                Some(("INCLUDE", at(10))),
                Some(("EXCLUDE", at(20))),
                Some("EXCLUDE"),
            ),
            (
                "both at the same instant",
                Some(("INCLUDE", at(10))),
                Some(("EXCLUDE", at(10))),
                Some("INCLUDE"),
            ),
        ];
        for (case, datapoint, profile_wide, expected) in cases {
            let resolved = last_written_annotation(datapoint, profile_wide);
            assert_eq!(
                resolved.as_ref().map(|(value, _)| value.as_str()),
                expected,
                "case {case:?}: expected {expected:?}, got {resolved:?}"
            );
            if let (Some((_, written_on)), Some(expected_value)) = (&resolved, expected) {
                // The instant answered is the one the winning write wrote at, so a read never
                // reports one write's value with another's timestamp.
                let winner = [datapoint, profile_wide]
                    .into_iter()
                    .flatten()
                    .find(|(value, _)| *value == expected_value)
                    .map(|(_, at)| at);
                assert_eq!(
                    Some(*written_on),
                    winner,
                    "case {case:?}: the instant must be the winning write's, got {resolved:?}"
                );
            }
        }
    }
}
