// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListReadSetExportJobs`.
//!
//! Every case drives the real wire path — restJson1 serialization, the modelled-constraint
//! walk and the handlers — so what is asserted is what a signed AWS SDK request observes. A
//! read set export reads the files the sequence store holds and writes them into the
//! caller's own bucket, so the harness mounts this service beside Amazon S3 on ONE engine,
//! with every read set imported through this service's own `StartReadSetImportJob`.
//!
//! The rules under test:
//!
//! * a listing reports the collection ITS sequence store holds: every job
//!   `StartReadSetExportJob` stored against that store appears exactly once, in creation
//!   order, and a store holding none is an empty page rather than a refusal;
//! * every member of a listed item is the one the single stored record carries, so an item
//!   and `GetReadSetExportJob` cannot disagree, and the item carries nothing
//!   `ExportReadSetJobDetail` does not model;
//! * `maxResults` bounds one page, only a page with more behind it carries the `nextToken`
//!   that resumes exactly there, and the pages concatenate to the whole collection at any
//!   page size;
//! * a `nextToken` this listing never issued — another listing's included — is the modelled
//!   400 rather than a resume point;
//! * each `filter` member narrows the listing on its own, a member the filter leaves out
//!   narrows nothing, and the two instant bounds are inclusive;
//! * a job is held BY a sequence store: a store id the registry does not hold — one a delete
//!   took away included — is the modelled 404, and one store's jobs are never listed under
//!   another;
//! * listing is reporting-only, so a second call over a settled collection answers
//!   identically — and the one write it makes is what the clock already owed, so a client
//!   that learns HERE that an export completed finds its objects at the destination.
//!
//! The rows differ along what the rules generalise over: how many read sets a job names and
//! whether the store holds each (so the jobs span the terminal values of the modelled
//! `ReadSetExportJobStatus`), the form of the destination, the page size, the filter member
//! named, and the width and value of a store id no registry holds.

use std::time::Instant;

use serde_json::{json, Value};

use crate::private_workflow_runs::{assert_absent, error_code, page_of};
use crate::read_set_imports::{
    create_store, emulator_with_bucket, get_import_job, stage, start_import, BUCKET, ROLE_ARN,
};
use crate::run_output_objects::{Emulator, POLL_DEADLINE, POLL_PAUSE};

/// Every member `ExportReadSetJobDetail` models, so each is asserted against the one record
/// `GetReadSetExportJob` reports rather than against whichever member a single row happened
/// to carry.
/// Source: `smithy_query(query="shape",shape="ExportReadSetJobDetail")` -> completionTime |
/// creationTime | destination | id | sequenceStoreId | status.
const LIST_ITEM_MEMBERS: &[&str] = &[
    "completionTime",
    "creationTime",
    "destination",
    "id",
    "sequenceStoreId",
    "status",
];

/// Members `ExportReadSetJobDetail` does NOT model, so a listed item carries none of them
/// however much the stored job holds.
/// Source: the same shape, which models neither `statusMessage` nor `readSets`.
const NOT_ON_A_LIST_ITEM: &[&str] = &["statusMessage", "readSets"];

/// The published bounds of the modelled `maxResults` range (1..100).
/// Source: the `maxResults` member of `ListReadSetExportJobsRequest`.
const MAX_RESULTS_RANGE: (i64, i64) = (1, 100);

/// The published bounds of the modelled `SequenceStoreId` length (10..36).
/// Source: the `sequenceStoreId` member of `ListReadSetExportJobsRequest`.
const STORE_ID_WIDTH: (usize, usize) = (10, 36);

/// Every value the modelled `ReadSetExportJobStatus` admits, so the status filter is asserted
/// over the whole catalog and not only over the values this fixture reaches.
/// Source: `smithy_query(query="shape",shape="ReadSetExportJobStatus")` -> CANCELLED |
/// CANCELLING | COMPLETED | COMPLETED_WITH_FAILURES | FAILED | IN_PROGRESS | SUBMITTED.
const EVERY_JOB_STATUS: &[&str] = &[
    "CANCELLED",
    "CANCELLING",
    "COMPLETED",
    "COMPLETED_WITH_FAILURES",
    "FAILED",
    "IN_PROGRESS",
    "SUBMITTED",
];

/// The terminal values of that catalog: what a poll over the listing waits for.
const TERMINAL_JOB_STATUSES: &[&str] = &[
    "CANCELLED",
    "FAILED",
    "COMPLETED",
    "COMPLETED_WITH_FAILURES",
];

/// A read set id of the modelled `ReadSetId` width this emulator holds no read set under, so
/// it reaches the handler rather than the modelled-constraint boundary.
const UNHELD_READ_SET_ID: &str = "9999999999";

/// Another, so a job can name two read sets neither of which the store holds.
const OTHER_UNHELD_READ_SET_ID: &str = "9999999998";

/// The key the one staged FASTQ of this suite lives under, and the file itself.
const SOURCE_KEY: &str = "export-listing/first.fastq";
const SOURCE_FASTQ: &str = "@r1\nACGT\n+\nIIII\n";

/// `POST /sequencestore/{store}/exportjobs{query}` — `ListReadSetExportJobs`.
async fn list_export_jobs(
    emulator: &Emulator,
    store: &str,
    query: &str,
    filter: Option<&Value>,
) -> (u16, Value) {
    let body = match filter {
        Some(filter) => json!({ "filter": filter }),
        None => json!({}),
    };
    emulator
        .call(
            "POST",
            &format!("/sequencestore/{store}/exportjobs{query}"),
            Some(&body),
        )
        .await
}

/// `GET /sequencestore/{store}/exportjob/{id}` — `GetReadSetExportJob`.
async fn get_export_job(emulator: &Emulator, store: &str, id: &str) -> (u16, Value) {
    emulator
        .call(
            "GET",
            &format!("/sequencestore/{store}/exportjob/{id}"),
            None,
        )
        .await
}

/// The `exportJobs` of a listing page, with the page asserted to have been served at all.
fn listed(case: &str, status: u16, body: &Value) -> Vec<Value> {
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ListReadSetExportJobs, got {body:?}"
    );
    // A page that produced no item states its `exportJobs` member with null rather than with
    // an empty array (the rule `tests/all/collection_member_presence.rs` pins), so a null
    // reads as the page of none it stands for.
    page_of(case, "exportJobs", body)
}

/// The `id` of each item of a page, in the order the page carried them.
fn listed_ids(page: &[Value]) -> Vec<String> {
    page.iter()
        .map(|item| {
            item.get("id")
                .and_then(Value::as_str)
                .unwrap_or("<no id>")
                .to_string()
        })
        .collect()
}

/// One row of the fixture: the read sets a job names, where it exports them, and the terminal
/// status those read sets establish for it.
struct JobCase {
    case: &'static str,
    /// Whether the job names the read set the store HOLDS, and how many ids it holds nothing
    /// under, so the rows span every terminal `ReadSetExportJobStatus` this service reaches.
    names_held: bool,
    unheld: usize,
    /// The prefix under the bucket the destination names; empty for the bucket's own root, so
    /// the rows span both forms the modelled `S3Destination` admits.
    prefix: &'static str,
    /// The modelled `ReadSetExportJobStatus` the job settles in.
    status: &'static str,
}

/// The rows the listing is asserted over: one per way a stored job can differ, so the rules
/// are asserted over the class and not over one job.
fn job_cases() -> Vec<JobCase> {
    vec![
        JobCase {
            case: "one read set the store holds, to the bucket root",
            names_held: true,
            unheld: 0,
            prefix: "",
            status: "COMPLETED",
        },
        JobCase {
            case: "a held read set and one the store does not hold",
            names_held: true,
            unheld: 1,
            prefix: "export-listing/partial/",
            status: "COMPLETED_WITH_FAILURES",
        },
        JobCase {
            case: "one read set the store does not hold",
            names_held: false,
            unheld: 1,
            prefix: "export-listing/absent/",
            status: "FAILED",
        },
        JobCase {
            case: "the held read set under a nested prefix",
            names_held: true,
            unheld: 0,
            prefix: "export-listing/nested/under/",
            status: "COMPLETED",
        },
        JobCase {
            case: "two read sets neither of which is held",
            names_held: false,
            unheld: 2,
            prefix: "export-listing/none/",
            status: "FAILED",
        },
    ]
}

impl JobCase {
    /// The request body this row starts its export job with.
    fn start_body(&self, held_read_set_id: &str) -> Value {
        let mut sources = Vec::new();
        if self.names_held {
            sources.push(json!({ "readSetId": held_read_set_id }));
        }
        for absent in [UNHELD_READ_SET_ID, OTHER_UNHELD_READ_SET_ID]
            .iter()
            .take(self.unheld)
        {
            sources.push(json!({ "readSetId": absent }));
        }
        json!({
            "destination": format!("s3://{BUCKET}/{}", self.prefix),
            "roleArn": ROLE_ARN,
            "clientToken": format!("export-listing-{}", self.case),
            "sources": sources,
        })
    }
}

/// Import ONE read set into `store` and answer its `ReadSetId`, polled out of the import job
/// that produced it: the CONDITION is polled, so a fast machine never waits.
async fn import_one_read_set(emulator: &Emulator, store: &str) -> String {
    let (status, started) = start_import(
        emulator,
        store,
        &json!({
            "roleArn": ROLE_ARN,
            "sources": [{
                "sourceFiles": { "source1": format!("s3://{BUCKET}/{SOURCE_KEY}") },
                "sourceFileType": "FASTQ",
                "subjectId": "subject-export-listing",
                "sampleId": "sample-export-listing",
                "name": "read-set-export-listing",
            }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected 200 from StartReadSetImportJob, got {started:?}"
    );
    let job = started
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the import reported no id, got {started:?}"))
        .to_string();

    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let (status, body) = get_import_job(emulator, store, &job).await;
        assert_eq!(
            status, 200,
            "expected 200 from GetReadSetImportJob, got {body:?}"
        );
        let read_set_id = body
            .get("sources")
            .and_then(Value::as_array)
            .and_then(|sources| sources.first())
            .and_then(|source| source.get("readSetId"))
            .and_then(Value::as_str)
            .map(ToString::to_string);
        if let Some(read_set_id) = read_set_id {
            return read_set_id;
        }
        assert!(
            Instant::now() < deadline,
            "expected the import to produce a read set within {POLL_DEADLINE:?}, \
             last read {body:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// The listing once every job it reports stands in a terminal status, so every assertion
/// below is over a SETTLED collection. The CONDITION is polled.
async fn settled_listing(emulator: &Emulator, store: &str, expected: usize) -> Value {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let query = format!("?maxResults={}", MAX_RESULTS_RANGE.1);
        let (status, body) = list_export_jobs(emulator, store, &query, None).await;
        let page = listed("the settling collection", status, &body);
        let settled = page.len() == expected
            && page.iter().all(|item| {
                item.get("status")
                    .and_then(Value::as_str)
                    .is_some_and(|status| TERMINAL_JOB_STATUSES.contains(&status))
            });
        if settled {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "expected every export job to reach a terminal status within {POLL_DEADLINE:?}, \
             last read {body:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// An emulator holding the bucket, the staged file, one sequence store with one read set in
/// it, and every row of [`job_cases`] started against that store.
///
/// Answers the emulator, the store id, the read set id and the job ids in start order.
async fn fixture() -> (Emulator, String, String, Vec<String>) {
    let emulator = emulator_with_bucket().await;
    stage(&emulator, SOURCE_KEY, SOURCE_FASTQ.as_bytes()).await;
    let store = create_store(&emulator, "the listed export jobs").await;
    let read_set_id = import_one_read_set(&emulator, &store).await;

    let mut ids = Vec::new();
    for row in job_cases() {
        let (status, started) = emulator
            .call(
                "POST",
                &format!("/sequencestore/{store}/exportjob"),
                Some(&row.start_body(&read_set_id)),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from StartReadSetExportJob, got {started:?}",
            row.case
        );
        ids.push(
            started
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {:?}: the start reported no id, got {started:?}", row.case)
                })
                .to_string(),
        );
    }

    let settled = settled_listing(&emulator, &store, ids.len()).await;
    let page = listed("the fixture", 200, &settled);
    for (row, item) in job_cases().iter().zip(&page) {
        assert_eq!(
            item.get("status").and_then(Value::as_str),
            Some(row.status),
            "case {:?}: expected the job to settle {}, got {item:?}",
            row.case,
            row.status
        );
    }
    (emulator, store, read_set_id, ids)
}

/// Walk the listing from the first page to the last at `page_size`, answering every id it
/// reported in order. Follows the token the listing itself issued, so what is asserted is
/// that the pages concatenate to the whole collection.
async fn walk_listing(
    emulator: &Emulator,
    store: &str,
    case: &str,
    page_size: usize,
    total: usize,
) -> Vec<String> {
    let mut seen = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0;
    loop {
        let query = match &token {
            Some(token) => format!("?maxResults={page_size}&nextToken={token}"),
            None => format!("?maxResults={page_size}"),
        };
        let (status, body) = list_export_jobs(emulator, store, &query, None).await;
        let page = listed(case, status, &body);
        assert!(
            page.len() <= page_size,
            "case {case:?}: a page of at most {page_size} carried {} items",
            page.len()
        );
        seen.extend(listed_ids(&page));
        pages += 1;
        assert!(
            pages <= total + 1,
            "case {case:?}: paging did not terminate after {pages} pages"
        );
        match body.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    seen
}

#[tokio::test]
async fn the_listing_reports_every_persisted_job_and_pages_over_it() {
    let emulator = emulator_with_bucket().await;
    let store = create_store(&emulator, "a store with no export jobs").await;

    // A store holding no job is an empty page, not a refusal and not a token.
    let (status, body) = list_export_jobs(&emulator, &store, "", None).await;
    let page = listed("a store with no export jobs", status, &body);
    assert!(
        page.is_empty(),
        "a store holding no export job must list none, got {body:?}"
    );
    assert!(
        body.get("nextToken").is_none(),
        "an empty page must carry no nextToken, got {body:?}"
    );

    let (emulator, store, _read_set, started) = fixture().await;

    // The rule generalises over the page size: the pages concatenate to the whole collection
    // in creation order, whatever size is asked for, and only a page with more behind it
    // carries a nextToken.
    for page_size in [1usize, 2, 3, started.len(), MAX_RESULTS_RANGE.1 as usize] {
        let case = format!("page size {page_size}");
        let seen = walk_listing(&emulator, &store, &case, page_size, started.len()).await;
        assert_eq!(
            seen, started,
            "case {case:?}: expected every export job in creation order, got {seen:?}"
        );
    }

    // A page that exactly exhausts the collection has nothing behind it, so it carries no
    // token to resume from.
    let query = format!("?maxResults={}", started.len());
    let (status, body) = list_export_jobs(&emulator, &store, &query, None).await;
    let page = listed("an exact fit", status, &body);
    assert_eq!(
        page.len(),
        started.len(),
        "an exact fit must carry every export job, got {body:?}"
    );
    assert!(
        body.get("nextToken").is_none(),
        "a page with nothing behind it must carry no nextToken, got {body:?}"
    );
}

#[tokio::test]
async fn max_results_is_honoured_inside_its_published_bounds() {
    let (emulator, store, _read_set, started) = fixture().await;
    let (min, max) = MAX_RESULTS_RANGE;

    // Each published bound of the modelled range is served, bounding the page by the smaller
    // of what was asked for and what the store holds.
    for requested in [min, 2, max] {
        let query = format!("?maxResults={requested}");
        let (status, body) = list_export_jobs(&emulator, &store, &query, None).await;
        let page = listed(&format!("maxResults={requested}"), status, &body);
        let expected = (requested as usize).min(started.len());
        assert_eq!(
            page.len(),
            expected,
            "case maxResults={requested}: expected {expected} items, got {body:?}"
        );
    }

    // One past each bound is outside the modelled range, so it is refused rather than clamped.
    for requested in [min - 1, max + 1] {
        let query = format!("?maxResults={requested}");
        let (status, body) = list_export_jobs(&emulator, &store, &query, None).await;
        assert_eq!(
            status, 400,
            "case maxResults={requested}: expected 400, got {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case maxResults={requested}: expected ValidationException, got {body:?}"
        );
    }
}

#[tokio::test]
async fn a_listed_job_is_the_record_the_reader_reports() {
    let (emulator, store, _read_set, started) = fixture().await;
    let rows = job_cases();

    let (status, body) = list_export_jobs(&emulator, &store, "", None).await;
    let page = listed("the whole collection", status, &body);
    assert_eq!(
        page.len(),
        started.len(),
        "the listing must report every stored job, got {body:?}"
    );

    for (row, (id, item)) in rows.iter().zip(started.iter().zip(&page)) {
        let (status, stored) = get_export_job(&emulator, &store, id).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from GetReadSetExportJob, got {stored:?}",
            row.case
        );
        for member in LIST_ITEM_MEMBERS {
            assert_eq!(
                item.get(*member),
                stored.get(*member),
                "case {:?}: the listed {member} must be the one GetReadSetExportJob reports, \
                 got {:?} against {stored:?}",
                row.case,
                item.get(*member)
            );
        }
        assert_absent(row.case, NOT_ON_A_LIST_ITEM, item);
    }

    // Listing reports: a second call over a settled collection answers identically, so
    // nothing was moved or restamped by the read.
    let (status, again) = list_export_jobs(&emulator, &store, "", None).await;
    assert_eq!(
        status, 200,
        "expected 200 from a second listing, got {again:?}"
    );
    assert_eq!(
        again, body,
        "a second listing must report the same records, got {again:?}"
    );
}

#[tokio::test]
async fn a_next_token_this_listing_never_issued_is_refused() {
    let (emulator, store, _read_set, started) = fixture().await;

    // A token no listing issued, a tag with nothing behind it, and tokens belonging to this
    // crate's OTHER listings: none of them resumes a walk over the export jobs.
    for token in ["not-a-token", "rsej_", "rsij_3130", "rsaj_3130", "run_6a6f", "rs_3130"] {
        let query = format!("?nextToken={token}");
        let (status, body) = list_export_jobs(&emulator, &store, &query, None).await;
        assert_eq!(
            status, 400,
            "case {token:?}: an unissued nextToken must be refused, got {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {token:?}: expected ValidationException, got {body:?}"
        );
    }

    // The token this listing DID issue resumes exactly where the page stopped.
    let (status, body) = list_export_jobs(&emulator, &store, "?maxResults=2", None).await;
    let first = listed("the first page", status, &body);
    assert_eq!(
        listed_ids(&first),
        started[..2].to_vec(),
        "the first page must carry the first two stored jobs, got {body:?}"
    );
    let token = body
        .get("nextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected a ListReadSetExportJobs nextToken, got {body:?}"))
        .to_string();
    let query = format!("?nextToken={token}");
    let (status, body) = list_export_jobs(&emulator, &store, &query, None).await;
    let resumed = listed("the resumed page", status, &body);
    assert_eq!(
        listed_ids(&resumed),
        started[2..].to_vec(),
        "a nextToken must resume exactly where the page stopped, got {body:?}"
    );
}

#[tokio::test]
async fn each_filter_member_narrows_the_listing_on_its_own() {
    let (emulator, store, _read_set, started) = fixture().await;
    let rows = job_cases();

    // A filter that names no member narrows nothing.
    let (status, body) = list_export_jobs(&emulator, &store, "", Some(&json!({}))).await;
    let page = listed("a filter naming nothing", status, &body);
    assert_eq!(
        listed_ids(&page),
        started,
        "a filter naming no member must narrow nothing, got {body:?}"
    );

    // The status filter, over the WHOLE modelled catalog: each value selects exactly the jobs
    // standing in it, and a value no job of this store stands in is an empty page.
    for status_value in EVERY_JOB_STATUS {
        let expected: Vec<String> = rows
            .iter()
            .zip(&started)
            .filter(|(row, _)| row.status == *status_value)
            .map(|(_, id)| id.clone())
            .collect();
        let filter = json!({ "status": status_value });
        let (status, body) = list_export_jobs(&emulator, &store, "", Some(&filter)).await;
        let page = listed(status_value, status, &body);
        assert_eq!(
            listed_ids(&page),
            expected,
            "case {status_value:?}: expected exactly the jobs in that status, got {body:?}"
        );
    }

    // The two instant bounds, over an interval that holds every job and over one that holds
    // none: each narrows on its own and the two combine.
    let before_everything = "2000-01-01T00:00:00Z";
    let after_everything = "2100-01-01T00:00:00Z";
    for (case, filter, expected) in [
        (
            "createdAfter before every job",
            json!({ "createdAfter": before_everything }),
            started.clone(),
        ),
        (
            "createdBefore after every job",
            json!({ "createdBefore": after_everything }),
            started.clone(),
        ),
        (
            "an interval holding every job",
            json!({ "createdAfter": before_everything, "createdBefore": after_everything }),
            started.clone(),
        ),
        (
            "createdAfter after every job",
            json!({ "createdAfter": after_everything }),
            Vec::new(),
        ),
        (
            "createdBefore before every job",
            json!({ "createdBefore": before_everything }),
            Vec::new(),
        ),
        (
            "an interval holding no job",
            json!({ "createdAfter": before_everything, "createdBefore": before_everything }),
            Vec::new(),
        ),
    ] {
        let (status, body) = list_export_jobs(&emulator, &store, "", Some(&filter)).await;
        let page = listed(case, status, &body);
        assert_eq!(
            listed_ids(&page),
            expected,
            "case {case:?}: expected {expected:?}, got {body:?}"
        );
    }

    // Both bounds are INCLUSIVE: a job's own creation instant, named as either bound, selects
    // that job rather than excluding it.
    let (http_status, body) = list_export_jobs(&emulator, &store, "?maxResults=1", None).await;
    let first = listed("the first job", http_status, &body);
    let created = first[0]
        .get("creationTime")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected a creationTime on the first item, got {body:?}"))
        .to_string();
    for (case, filter) in [
        (
            "createdAfter at the job's own instant",
            json!({ "createdAfter": created }),
        ),
        (
            "createdBefore at the job's own instant",
            json!({ "createdBefore": created }),
        ),
    ] {
        let (status, body) = list_export_jobs(&emulator, &store, "", Some(&filter)).await;
        let page = listed(case, status, &body);
        assert!(
            listed_ids(&page).contains(&started[0]),
            "case {case:?}: an inclusive bound must select the job at that instant, got {body:?}"
        );
    }

    // The status filter narrows WITHIN a page, so a filter and maxResults compose: the first
    // FAILED job is a page of one with the rest behind it.
    let failed: Vec<String> = rows
        .iter()
        .zip(&started)
        .filter(|(row, _)| row.status == "FAILED")
        .map(|(_, id)| id.clone())
        .collect();
    assert!(
        failed.len() > 1,
        "the fixture must hold more than one FAILED job to page over, got {failed:?}"
    );
    let filter = json!({ "status": "FAILED" });
    let (status, body) = list_export_jobs(&emulator, &store, "?maxResults=1", Some(&filter)).await;
    let page = listed("one FAILED job at a time", status, &body);
    assert_eq!(
        listed_ids(&page),
        failed[..1].to_vec(),
        "a filtered page must carry only the filtered jobs, got {body:?}"
    );
    let token = body
        .get("nextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("a filtered page with more behind it must resume, got {body:?}"))
        .to_string();
    let query = format!("?nextToken={token}");
    let (status, body) = list_export_jobs(&emulator, &store, &query, Some(&filter)).await;
    let page = listed("the rest of the FAILED jobs", status, &body);
    assert_eq!(
        listed_ids(&page),
        failed[1..].to_vec(),
        "a filtered walk must concatenate to every filtered job, got {body:?}"
    );
}

#[tokio::test]
async fn jobs_are_listed_only_through_the_store_that_holds_them() {
    let (emulator, store, _read_set, started) = fixture().await;

    // A job is held BY a store, so another store of the same registry lists none of them.
    let other = create_store(&emulator, "another store").await;
    let (status, body) = list_export_jobs(&emulator, &other, "", None).await;
    let page = listed("another store", status, &body);
    assert!(
        page.is_empty(),
        "one store's jobs must not be listed under another, got {body:?}"
    );

    // The rule generalises over the id's width and value, across the whole modelled 10..36
    // length: a store id the registry does not hold has no job collection at all, so the
    // listing is the modelled 404 rather than an empty page.
    let (min, max) = STORE_ID_WIDTH;
    for id in [
        "0".repeat(min),
        "9".repeat(min),
        "1".repeat(max),
        "9".repeat(max),
        started[0].clone(),
    ] {
        let (status, body) = list_export_jobs(&emulator, &id, "", None).await;
        assert_eq!(
            status, 404,
            "case {id:?}: expected 404 from ListReadSetExportJobs, got {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {id:?}: expected ResourceNotFoundException, got {body:?}"
        );
    }

    // A store a delete took away is one the registry no longer holds, so its jobs — which
    // went with it — are refused the same way rather than listed. The store deleted here
    // holds a job naming a read set it never held, so the delete reclaims nothing.
    let reclaimed = create_store(&emulator, "a store that is deleted").await;
    let (status, started_there) = emulator
        .call(
            "POST",
            &format!("/sequencestore/{reclaimed}/exportjob"),
            Some(&json!({
                "destination": format!("s3://{BUCKET}/export-listing/reclaimed/"),
                "roleArn": ROLE_ARN,
                "sources": [{ "readSetId": UNHELD_READ_SET_ID }],
            })),
        )
        .await;
    assert_eq!(
        status, 200,
        "expected 200 from StartReadSetExportJob against the store to delete, \
         got {started_there:?}"
    );
    let (status, body) = list_export_jobs(&emulator, &reclaimed, "", None).await;
    let page = listed("the store to delete", status, &body);
    assert_eq!(
        page.len(),
        1,
        "the store must list the job it holds before it is deleted, got {body:?}"
    );

    let (status, body) = emulator
        .call("DELETE", &format!("/sequencestore/{reclaimed}"), None)
        .await;
    assert_eq!(
        status, 200,
        "expected 200 from DeleteSequenceStore, got {body:?}"
    );
    let (status, body) = list_export_jobs(&emulator, &reclaimed, "", None).await;
    assert_eq!(
        status, 404,
        "a deleted store must have no job collection, got {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "expected ResourceNotFoundException from a deleted store, got {body:?}"
    );

    // One store's deletion takes only ITS jobs: the store that holds the fixture's jobs still
    // lists every one of them.
    let (status, body) = list_export_jobs(&emulator, &store, "", None).await;
    let page = listed("the surviving store", status, &body);
    assert_eq!(
        listed_ids(&page),
        started,
        "a surviving store must still list its own jobs, got {body:?}"
    );
}

#[tokio::test]
async fn a_client_polling_only_the_listing_finds_the_exported_objects() {
    let emulator = emulator_with_bucket().await;
    stage(&emulator, SOURCE_KEY, SOURCE_FASTQ.as_bytes()).await;
    let store = create_store(&emulator, "the polled exports").await;
    let read_set_id = import_one_read_set(&emulator, &store).await;
    let prefix = "export-listing/polled/";

    let (status, started) = emulator
        .call(
            "POST",
            &format!("/sequencestore/{store}/exportjob"),
            Some(&json!({
                "destination": format!("s3://{BUCKET}/{prefix}"),
                "roleArn": ROLE_ARN,
                "sources": [{ "readSetId": read_set_id }],
            })),
        )
        .await;
    assert_eq!(
        status, 200,
        "expected 200 from StartReadSetExportJob, got {started:?}"
    );

    // The listing is the ONLY reader this client uses, so the objects the completed export
    // owes its destination must be in place by the time this listing reports it completed.
    let settled = settled_listing(&emulator, &store, 1).await;
    let page = listed("the polled export", 200, &settled);
    assert_eq!(
        page[0].get("status").and_then(Value::as_str),
        Some("COMPLETED"),
        "expected the export of a held read set to complete, got {settled:?}"
    );

    let listed_objects = emulator
        .s3()
        .list_objects_v2()
        .bucket(BUCKET)
        .prefix(prefix)
        .send()
        .await
        .expect("the object store lists the bucket");
    let keys: Vec<String> = listed_objects
        .contents()
        .iter()
        .filter_map(|object| object.key().map(ToString::to_string))
        .collect();
    assert!(
        keys.iter().all(|key| key.contains(&read_set_id)) && !keys.is_empty(),
        "expected the exported read set's files under {prefix}, got {keys:?}"
    );
}
