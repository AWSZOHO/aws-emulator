// SPDX-License-Identifier: CC0-1.0

//! What every operation that addresses a DATASET refuses a request with: how this
//! service states a dataset that is absent, and the per-source-type detail a
//! dataset source has to carry.
//!
//! Both rules belong to the dataset family rather than to one operation — the read,
//! the update, the delete, the data-segment calls and the jobs that name a dataset
//! all resolve one, and the create and the update both take a `datasetSource` — so
//! each is stated ONCE here and called from every one of them, which is what keeps
//! them from wording one refusal several ways.

use super::DatasetSource;

/// The `datasetId` member, named as the model names it: what a request-validation
/// clause about it reports ([`super::modelled_id_report`]).
pub const DATASET_ID_MEMBER: &str = "datasetId";

/// The message a not-found refusal for a DATASET carries: the service names the
/// MEMBER a request addresses a dataset by and the value that member carried,
/// echoed exactly as sent.
///
/// One of the families whose own wording the service uses instead of the one form
/// every other absence takes ([`super::not_found_message`]), beside the asset, the
/// gateway and the time-series ones: the fixed text is the sentence below and the
/// only variable part is the id the request supplied.
///
/// One place, so every operation that resolves a dataset — the read, the update,
/// the delete, the data-segment listings and batches, and the jobs that name a
/// dataset as their subject or their source — words that absence identically.
#[must_use]
pub fn dataset_not_found_message(dataset_id: &str) -> String {
    format!("Dataset not found, {DATASET_ID_MEMBER}={dataset_id}")
}

/// The `DatasetSourceType` value whose per-type detail the model declares, so a
/// source naming it has a detail to carry. Source:
/// `smithy_query(query="shape", shape="DatasetSourceType")` — `KENDRA`, `SITEWISE` —
/// and `smithy_query(query="shape", shape="SourceDetail")`, whose one member is
/// `kendra`.
pub const DATASET_SOURCE_TYPE_KENDRA: &str = "KENDRA";

/// The sentence a dataset source that names the Kendra source type and carries no
/// detail for it is refused with. Entirely fixed text, naming nothing of the
/// request.
pub const SOURCE_DETAIL_REQUIRED_FOR_KENDRA: &str = "SourceDetail is required for Kendra source";

/// `Err(the sentence above)` when `source` names a source type the model declares a
/// `sourceDetail` member for and the request carries no detail of that type, `Ok(())`
/// otherwise.
///
/// `DatasetSource` makes `sourceDetail` optional while the detail of the Kendra
/// source type is where that source's knowledge base and role live
/// (`KendraSourceDetail`, whose `knowledgeBaseArn` and `roleArn` are both
/// `@required`), so a Kendra source without one names no knowledge base at all: the
/// request is incomplete, which is the modelled client-input error rather than a
/// dataset whose source resolves to nothing. A source of any other type declares no
/// detail member, so it carries none.
///
/// Asked by every operation that TAKES a `datasetSource` — the create and the
/// update — before anything is written, so neither can store a source the other
/// would refuse.
pub fn check_dataset_source(source: &DatasetSource) -> Result<(), String> {
    if source.source_type == DATASET_SOURCE_TYPE_KENDRA
        && source
            .source_detail
            .as_ref()
            .is_none_or(|detail| detail.kendra.is_none())
    {
        return Err(SOURCE_DETAIL_REQUIRED_FOR_KENDRA.to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{KendraSourceDetail, SourceDetail};

    /// RULE: a dataset's absence is stated as the member a request addresses one by
    /// and the id it carried, whatever form that id took.
    #[test]
    fn a_dataset_absence_names_the_member_and_the_id_the_request_sent() {
        let rows: [(&str, &str, &str); 3] = [
            (
                "a well-formed id",
                "5c2e1f30-8b4d-4f6e-a071-82b142f038a9",
                "Dataset not found, datasetId=5c2e1f30-8b4d-4f6e-a071-82b142f038a9",
            ),
            (
                "another id",
                "ffffffff-ffff-ffff-ffff-ffffffffffff",
                "Dataset not found, datasetId=ffffffff-ffff-ffff-ffff-ffffffffffff",
            ),
            (
                "an id of no modelled form at all",
                "kiln-floor",
                "Dataset not found, datasetId=kiln-floor",
            ),
        ];
        for (case, requested, expected) in rows {
            let actual = dataset_not_found_message(requested);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// One `KendraSourceDetail` the model admits: both members are `@required`, so a
    /// detail carries both ARNs.
    fn kendra_detail() -> KendraSourceDetail {
        KendraSourceDetail {
            knowledge_base_arn: "arn:aws:kendra:us-east-1:000000000000:index/kiln".to_string(),
            role_arn: "arn:aws:iam::000000000000:role/kiln-reader".to_string(),
        }
    }

    /// A source of `source_type` carrying `source_detail`.
    fn source(source_type: &str, source_detail: Option<SourceDetail>) -> DatasetSource {
        DatasetSource {
            source_type: source_type.to_string(),
            source_format: "KNOWLEDGE_BASE".to_string(),
            source_detail,
        }
    }

    /// RULE: a source whose type declares a detail member must carry a detail of
    /// that type; a source of any other type carries none. Driven over the whole
    /// declared value set of `DatasetSourceType`
    /// (`smithy_query(query="shape", shape="DatasetSourceType")` — KENDRA, SITEWISE).
    #[test]
    fn a_source_type_that_declares_a_detail_must_carry_one() {
        let rows: [(&str, DatasetSource, bool); 6] = [
            (
                "the Kendra source type with its detail",
                source(
                    DATASET_SOURCE_TYPE_KENDRA,
                    Some(SourceDetail {
                        kendra: Some(kendra_detail()),
                    }),
                ),
                true,
            ),
            (
                "the Kendra source type with no detail at all",
                source(DATASET_SOURCE_TYPE_KENDRA, None),
                false,
            ),
            (
                "the Kendra source type with a detail holding nothing for it",
                source(
                    DATASET_SOURCE_TYPE_KENDRA,
                    Some(SourceDetail { kendra: None }),
                ),
                false,
            ),
            ("the SiteWise source type with no detail", source("SITEWISE", None), true),
            (
                "the SiteWise source type carrying a Kendra detail",
                source(
                    "SITEWISE",
                    Some(SourceDetail {
                        kendra: Some(kendra_detail()),
                    }),
                ),
                true,
            ),
            ("a source type of no declared value", source("", None), true),
        ];
        for (case, submitted, accepted) in rows {
            let actual = check_dataset_source(&submitted);
            assert_eq!(
                actual.is_ok(),
                accepted,
                "case {case:?}: expected accepted {accepted}, got {actual:?}"
            );
            if let Err(message) = actual {
                assert_eq!(
                    message, SOURCE_DETAIL_REQUIRED_FOR_KENDRA,
                    "case {case:?}: expected {SOURCE_DETAIL_REQUIRED_FOR_KENDRA:?}, got \
                     {message:?}"
                );
            }
        }
    }
}
