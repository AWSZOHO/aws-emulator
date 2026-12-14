// SPDX-License-Identifier: CC0-1.0

//! Resolving a resource ARN to the tags this service holds for the resource it addresses.
//!
//! Amazon Personalize's tagging operations name a resource by its ARN ALONE — no member
//! says which KIND of resource that is — so the resolution is one walk over every map the
//! store holds rather than a per-kind lookup written into each tagging handler. The tags
//! themselves are persisted by the create that was given them, on the same record every
//! other read of that resource reports from, so a tag listing and a describe can never
//! disagree about one resource.

use super::{
    arn_generic_not_found_message, resource_not_found_message,
    ComAmazonawsPersonalizeAmazonpersonalizeState, MissingResource,
};
use crate::ops::types::Tag;

/// How many colon-separated fields precede an ARN's resource field:
/// `arn:<partition>:<service>:<region>:<account>:<resource>`.
const ARN_FIELDS_BEFORE_RESOURCE: usize = 5;

/// The tags this store holds for the resource `arn` addresses, or `None` when it addresses
/// no resource the store holds.
///
/// A resource the store DOES hold but keeps no tags for resolves to an empty list rather
/// than to `None`: a schema is such a resource, because `CreateSchema` takes no `tags`
/// member at all (`smithy_query(query="operation", operation="CreateSchema")`), so a
/// schema exists and holds no tags. `None` is reserved for an ARN that addresses nothing,
/// which is the only case a tagging call refuses as a missing resource.
pub fn tags_of(
    state: &ComAmazonawsPersonalizeAmazonpersonalizeState,
    arn: &str,
) -> Option<Vec<Tag>> {
    stored_tags(state, arn)
        .cloned()
        .or_else(|| state.schemas.contains_key(arn).then(Vec::new))
}

/// The tag list held on the record `arn` keys, for every kind of resource whose record
/// carries one. Each map is keyed by that resource's own ARN, so at most one of them can
/// answer.
fn stored_tags<'a>(
    state: &'a ComAmazonawsPersonalizeAmazonpersonalizeState,
    arn: &str,
) -> Option<&'a Vec<Tag>> {
    state
        .dataset_groups
        .get(arn)
        .map(|record| &record.tags)
        .or_else(|| state.datasets.get(arn).map(|record| &record.tags))
        .or_else(|| state.event_trackers.get(arn).map(|record| &record.tags))
        .or_else(|| {
            state
                .dataset_import_jobs
                .get(arn)
                .map(|record| &record.tags)
        })
        .or_else(|| {
            state
                .dataset_export_jobs
                .get(arn)
                .map(|record| &record.tags)
        })
        .or_else(|| state.solutions.get(arn).map(|record| &record.tags))
        .or_else(|| state.solution_versions.get(arn).map(|record| &record.tags))
        .or_else(|| state.campaigns.get(arn).map(|record| &record.tags))
        .or_else(|| state.filters.get(arn).map(|record| &record.tags))
}

/// The kind of resource the resource field of `arn` names, or `None` when it names none
/// this service addresses.
///
/// The kind is the resource field's first `/`-separated segment — the same segment this
/// service's own ARN minting writes ([`super::dataset_group_arn`] and the per-kind
/// minters beside it) — so an ARN's own text says what kind of resource it addresses.
pub fn resource_kind(arn: &str) -> Option<MissingResource> {
    let resource = arn
        .splitn(ARN_FIELDS_BEFORE_RESOURCE + 1, ':')
        .nth(ARN_FIELDS_BEFORE_RESOURCE)?;
    match resource.split('/').next()? {
        "schema" => Some(MissingResource::Schema),
        "dataset-group" => Some(MissingResource::DatasetGroup),
        "dataset" => Some(MissingResource::Dataset),
        // A solution and a VERSION of one are addressed inside the same `solution/...`
        // ARN space — a version's ARN is its solution's with the version id appended — and
        // both read the same not-found sentence, so either resolves as the solution it
        // names.
        "solution" => Some(MissingResource::Solution),
        "campaign" => Some(MissingResource::Campaign),
        "filter" => Some(MissingResource::Filter),
        "event-tracker" => Some(MissingResource::EventTracker),
        "dataset-import-job" => Some(MissingResource::DatasetImportJob),
        "dataset-export-job" => Some(MissingResource::DatasetExportJob),
        _ => None,
    }
}

/// What a tagging call whose ARN addresses no resource answers: the not-found sentence
/// Amazon Personalize words for the KIND the ARN names, the same sentence that kind's own
/// describe and delete read.
///
/// An ARN naming a kind this service holds no resources of reads the Arn-generic sentence,
/// so the refusal is the same whether the kind is one this emulator keeps a map for.
pub fn not_found_message(arn: &str) -> String {
    match resource_kind(arn) {
        Some(kind) => resource_not_found_message(kind, arn),
        None => arn_generic_not_found_message(arn),
    }
}

#[cfg(test)]
mod tests {
    use super::{not_found_message, resource_kind, MissingResource};

    /// Every kind of resource this service mints an ARN for, the segment its ARN carries
    /// and the kind that segment resolves to. Source: the ARN minters in `src/state.rs`,
    /// `src/state/trackers.rs`, `src/state/export.rs` and `src/state/pipeline.rs`.
    const KIND_CATALOG: &[(&str, MissingResource)] = &[
        ("schema/a-schema", MissingResource::Schema),
        ("dataset-group/a-group", MissingResource::DatasetGroup),
        ("dataset/a-group/INTERACTIONS", MissingResource::Dataset),
        ("solution/a-solution", MissingResource::Solution),
        ("solution/a-solution/00000001", MissingResource::Solution),
        ("campaign/a-campaign", MissingResource::Campaign),
        ("filter/a-filter", MissingResource::Filter),
        ("event-tracker/a-tracker", MissingResource::EventTracker),
        (
            "dataset-import-job/a-job",
            MissingResource::DatasetImportJob,
        ),
        (
            "dataset-export-job/a-job",
            MissingResource::DatasetExportJob,
        ),
    ];

    /// The resource field of an ARN says which kind of resource it addresses, for every
    /// kind this service mints an ARN for.
    #[test]
    fn an_arns_resource_field_names_its_kind() {
        for (resource, expected) in KIND_CATALOG {
            let arn = format!("arn:aws:personalize:us-east-1:000000000000:{resource}");
            let resolved = resource_kind(&arn);
            assert_eq!(
                resolved,
                Some(*expected),
                "case {resource:?}: expected the kind the resource field names, got \
                 {resolved:?}"
            );
            let message = not_found_message(&arn);
            assert!(
                message.contains(&arn),
                "case {resource:?}: the not-found sentence names the ARN asked about, got \
                 {message:?}"
            );
        }
    }

    /// A resource field naming a kind this service does not address resolves to no kind,
    /// and its not-found sentence is the Arn-generic one — so the wording never says which
    /// kinds this emulator keeps resources of.
    #[test]
    fn an_unaddressed_resource_field_reads_the_arn_generic_sentence() {
        // One kind Amazon Personalize itself has (a recommender), one of another service,
        // one with no `/` at all, and an ARN whose resource field is missing entirely.
        let cases = [
            "arn:aws:personalize:us-east-1:000000000000:recommender/a-recommender",
            "arn:aws:personalize:us-east-1:000000000000:metric-attribution/an-attribution",
            "arn:aws:personalize:us-east-1:000000000000:something",
            "arn:aws:personalize:us-east-1:000000000000",
        ];
        for case in cases {
            assert_eq!(
                resource_kind(case),
                None,
                "case {case:?}: expected no kind for a resource field this service does \
                 not address"
            );
            let message = not_found_message(case);
            assert_eq!(
                message,
                format!("Resource Arn {case} does not exist."),
                "case {case:?}: expected the Arn-generic sentence, got {message:?}"
            );
        }
    }
}
