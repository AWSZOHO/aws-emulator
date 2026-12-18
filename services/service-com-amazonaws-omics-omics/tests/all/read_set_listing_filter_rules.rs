// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the one combination of `ListReadSets`' filter members this
//! service does not accept.
//!
//! The rule: a read set's SAMPLE is identified within its SUBJECT, so the `sampleId` member
//! of a read set filter narrows a listing only together with `subjectId`. A filter carrying
//! `sampleId` without `subjectId` is refused as an invalid filter — HTTP 400
//! `ValidationException` with the fixed sentence this service words that condition with —
//! and a filter that leaves `sampleId` out, or carries both, is accepted whatever else it
//! names.
//!
//! The rows therefore vary along everything the rule generalises over: which members
//! accompany `sampleId`, whether `subjectId` is among them, how many members the filter
//! carries, and the page the request asks for. The refusal is about the REQUEST, so it is
//! asserted against a store this emulator holds and against one it does not, and nothing
//! about the listing itself — which the accepted filters answer 200 for — is changed by it.
//!
//! The sentence and the status are written out here rather than read from the emulator's own
//! constants, so the test pins the wording independently of the code that produces it. That
//! a filter naming both members still NARROWS the listing is pinned by
//! `read_set_upload_parts::list_read_sets_narrows_on_every_filter_member`, over read sets
//! this store would have to hold.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::multipart_read_set_uploads::create_store;
use crate::private_workflow_runs::{emulator, error_code};
use crate::read_set_upload_parts::list_read_sets;

/// The sentence this service states for a filter naming a sample without its subject.
/// Entirely FIXED text: it names the two filter members and nothing the request carried for
/// them.
const SAMPLE_WITHOUT_SUBJECT_SENTENCE: &str = "The specified filter is invalid. Cannot have a \
     sampleId filter without an associated subjectId";

/// A sequence store id of the modelled form (`^[0-9]+$`, 10..36) that nothing in this
/// emulator holds, so the same filter can be asked of a store that is not there.
const UNHELD_STORE: &str = "9999999999";

/// One row of the filter table: the filter a case sends, the page it asks for, and whether
/// this service accepts it.
struct FilterCase {
    case: &'static str,
    filter: Value,
    /// The query string the request carries, so the refusal is shown to be about the filter
    /// and not about the page.
    query: &'static str,
    accepted: bool,
}

/// The table: filters spanning the members that may accompany `sampleId`, both sides of
/// `subjectId`'s presence, and both ends of the page the request asks for.
/// Source: `smithy_query(query="shape", shape="ReadSetFilter")` — the members a read set
/// filter carries are `name`, `status`, `referenceArn`, `createdAfter`, `createdBefore`,
/// `sampleId`, `subjectId`, `generatedFrom` and `creationType`.
fn filter_cases() -> Vec<FilterCase> {
    vec![
        FilterCase {
            case: "no filter member at all",
            filter: json!({}),
            query: "",
            accepted: true,
        },
        FilterCase {
            case: "a subject on its own",
            filter: json!({ "subjectId": "subject-alpha" }),
            query: "",
            accepted: true,
        },
        FilterCase {
            case: "a sample on its own",
            filter: json!({ "sampleId": "sample-one" }),
            query: "",
            accepted: false,
        },
        FilterCase {
            case: "a sample beside the subject it belongs to",
            filter: json!({ "subjectId": "subject-alpha", "sampleId": "sample-one" }),
            query: "",
            accepted: true,
        },
        FilterCase {
            case: "a sample beside members that are not its subject",
            filter: json!({
                "name": "a single-source FASTQ",
                "status": "ACTIVE",
                "sampleId": "sample-one",
            }),
            query: "",
            accepted: false,
        },
        FilterCase {
            case: "a sample, its subject and three members more",
            filter: json!({
                "name": "a single-source FASTQ",
                "status": "ACTIVE",
                "creationType": "UPLOAD",
                "subjectId": "subject-alpha",
                "sampleId": "sample-one",
            }),
            query: "",
            accepted: true,
        },
        FilterCase {
            case: "every member but the sample",
            filter: json!({
                "name": "a single-source FASTQ",
                "status": "ACTIVE",
                "creationType": "UPLOAD",
                "generatedFrom": "1000 Genomes",
                "referenceArn": "",
                "subjectId": "subject-alpha",
            }),
            query: "",
            accepted: true,
        },
        FilterCase {
            case: "a sample on its own, on a page of one",
            filter: json!({ "sampleId": "sample-one" }),
            query: "?maxResults=1",
            accepted: false,
        },
        FilterCase {
            case: "a sample and its subject, on a page of one",
            filter: json!({ "subjectId": "subject-alpha", "sampleId": "sample-one" }),
            query: "?maxResults=1",
            accepted: true,
        },
    ]
}

/// Assert one row against `store`, which `held` says whether this emulator holds.
async fn assert_filter(
    router: &MultiServiceRouter,
    row: &FilterCase,
    store: &str,
    held: &str,
) {
    let (status, body) = list_read_sets(router, store, row.query, Some(&row.filter)).await;
    let case = format!("{} / {held}", row.case);
    if row.accepted {
        // An accepted filter reaches the listing, which then answers about the store: the
        // held store lists what it holds, the unheld one is not found. Neither is the
        // filter's refusal.
        assert_ne!(
            status, 400,
            "case {case:?}: expected the filter to be accepted, got {status} with {body:?}"
        );
        assert_ne!(
            body.get("message").and_then(Value::as_str),
            Some(SAMPLE_WITHOUT_SUBJECT_SENTENCE),
            "case {case:?}: an accepted filter must not be refused as invalid, got {body:?}"
        );
        return;
    }
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400, got {status} with {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {body:?}"
    );
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some(SAMPLE_WITHOUT_SUBJECT_SENTENCE),
        "case {case:?}: expected the invalid-filter sentence, got {body:?}"
    );
}

#[tokio::test]
async fn a_sample_filter_needs_the_subject_it_belongs_to() {
    let router = emulator();
    let store = create_store(&router, "the filtered store").await;

    for row in filter_cases() {
        // The refusal is a fact about the request, so it is the same answer whether or not
        // the store the request names is one this emulator holds.
        assert_filter(&router, &row, &store, "a held store").await;
        assert_filter(&router, &row, UNHELD_STORE, "a store nothing holds").await;
    }
}

#[tokio::test]
async fn an_accepted_filter_still_lists_the_stores_read_sets() {
    let router = emulator();
    let store = create_store(&router, "the empty filtered store").await;

    // A store holding no read set answers the empty listing for every accepted filter: the
    // refusal above is the only thing a filter is turned away for.
    for row in filter_cases().iter().filter(|row| row.accepted) {
        let (status, body) = list_read_sets(&router, &store, row.query, Some(&row.filter)).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from ListReadSets, got {status} with {body:?}",
            row.case
        );
        assert!(
            body.get("readSets")
                .and_then(Value::as_array)
                .is_none_or(Vec::is_empty),
            "case {:?}: expected an empty listing, got {body:?}",
            row.case
        );
    }
}
