// SPDX-License-Identifier: CC0-1.0

//! WHICH of this API's planes is serving the request, for the refusal wording that is a fact
//! about the OPERATION rather than about the constraint it refused.
//!
//! This model is not served on one endpoint: every operation declares the host prefix of the
//! plane that serves it, and this API has five — `workflows-` for the run and workflow plane
//! ([`WORKFLOWS_PLANE`]), `storage-` and `control-storage-` for the sequence- and
//! reference-store planes, `analytics-` for the variant, annotation and share plane, and
//! `tags-` for the resource-tagging plane. Those planes do not word a boundary refusal alike
//! ([`super::validation`]), and the member path a refusal carries cannot tell them apart:
//! `maxResults` is a parameter of nearly every listing this API has, across every one of
//! those planes, so a decision keyed on the member name alone states one plane's refusal in
//! another plane's words.
//!
//! The operation serving the request is put in scope by the layer every request of this
//! service is served through ([`super::data_plane`]) and read back here, because the refusal
//! seam is handed no request.

use service_common::restated_refusal::served_operation;

/// The operations this model serves on its own `workflows-` endpoint: the run and workflow
/// plane, as opposed to the storage, analytics and tagging planes.
///
/// Source: the `@endpoint` trait of each operation
/// (`smithy_query(query="operation", operation="<op>")` reports it as
/// `endpoint.hostPrefix`). Every operation this model binds under `/run`, `/runBatch`,
/// `/runCache`, `/runGroup`, `/workflow` and `/configuration` declares `workflows-`, and no
/// operation outside those six resource paths does. Sorted by operation name, which
/// [`serves_the_workflows_plane`] relies on for `binary_search` and
/// `the_workflows_plane_is_sorted` pins.
pub(crate) const WORKFLOWS_PLANE: &[&str] = &[
    "CancelRun",
    "CancelRunBatch",
    "CreateConfiguration",
    "CreateRunCache",
    "CreateRunGroup",
    "CreateWorkflow",
    "CreateWorkflowVersion",
    "DeleteBatch",
    "DeleteConfiguration",
    "DeleteRun",
    "DeleteRunBatch",
    "DeleteRunCache",
    "DeleteRunGroup",
    "DeleteWorkflow",
    "DeleteWorkflowVersion",
    "GetBatch",
    "GetConfiguration",
    "GetRun",
    "GetRunCache",
    "GetRunGroup",
    "GetRunTask",
    "GetWorkflow",
    "GetWorkflowVersion",
    "ListBatch",
    "ListConfigurations",
    "ListRunCaches",
    "ListRunGroups",
    "ListRunTasks",
    "ListRuns",
    "ListRunsInBatch",
    "ListWorkflowVersions",
    "ListWorkflows",
    "StartRun",
    "StartRunBatch",
    "UpdateRunCache",
    "UpdateRunGroup",
    "UpdateWorkflow",
    "UpdateWorkflowVersion",
];

/// Whether `routing_key` names an operation of this API's run and workflow plane
/// ([`WORKFLOWS_PLANE`]).
pub(crate) fn serves_the_workflows_plane(routing_key: &str) -> bool {
    WORKFLOWS_PLANE.binary_search(&routing_key).is_ok()
}

/// Whether the plane serving THIS request states a constraint refusal with the value the
/// request carried quoted back.
///
/// The run and workflow plane does; every other plane of this API states the member and the
/// requirement alone ([`super::validation`]). `false` when nothing is being served — the
/// refusal the router raises before an operation is reached, which no plane worded.
pub(crate) fn the_served_plane_quotes_the_refused_value() -> bool {
    served_operation().is_some_and(|served| serves_the_workflows_plane(&served))
}

#[cfg(test)]
mod tests {
    use super::*;
    use service_common::restated_refusal::serving;

    /// RULE: the run and workflow plane is the set of operations the model serves on its own
    /// `workflows-` endpoint. The rows span every resource path that plane owns and every
    /// other plane of this API — the storage data plane, both store control planes, the
    /// analytics plane and the tagging plane.
    #[test]
    fn only_a_workflows_endpoint_operation_serves_the_run_and_workflow_plane() {
        // (the operation, whether the model serves it on the `workflows-` endpoint)
        let rows: &[(&str, bool)] = &[
            ("StartRun", true),
            ("ListRuns", true),
            ("GetRunTask", true),
            ("StartRunBatch", true),
            ("ListRunsInBatch", true),
            ("CreateRunCache", true),
            ("UpdateRunGroup", true),
            ("CreateWorkflowVersion", true),
            ("ListConfigurations", true),
            ("GetReadSet", false),
            ("UploadReadSetPart", false),
            ("ListReadSets", false),
            ("ListReferenceStores", false),
            ("StartReferenceImportJob", false),
            ("DeleteSequenceStore", false),
            ("ListShares", false),
            ("DeleteVariantStore", false),
            ("CancelAnnotationImportJob", false),
            ("TagResource", false),
            ("ListTagsForResource", false),
        ];
        for (operation, serves) in rows {
            assert_eq!(
                serves_the_workflows_plane(operation),
                *serves,
                "case {operation:?}: expected serves_the_workflows_plane = {serves}"
            );
        }
    }

    /// [`WORKFLOWS_PLANE`] is searched by `binary_search`, which a list out of order answers
    /// wrongly for.
    #[test]
    fn the_workflows_plane_is_sorted() {
        let mut sorted = WORKFLOWS_PLANE.to_vec();
        sorted.sort_unstable();
        assert_eq!(
            WORKFLOWS_PLANE, sorted,
            "expected the plane's operations sorted, got {WORKFLOWS_PLANE:?}"
        );
    }

    /// The value half follows the plane the operation in scope belongs to, and outside a
    /// served operation no plane worded anything.
    #[tokio::test]
    async fn the_value_half_follows_the_served_operations_plane() {
        assert!(
            !the_served_plane_quotes_the_refused_value(),
            "expected no plane's wording outside a served operation"
        );
        for (operation, quotes) in [("StartRun", true), ("ListReferenceStores", false)] {
            let seen = serving(operation, async {
                the_served_plane_quotes_the_refused_value()
            })
            .await;
            assert_eq!(
                seen, quotes,
                "case {operation:?}: expected the value to be quoted = {quotes}"
            );
        }
    }
}
