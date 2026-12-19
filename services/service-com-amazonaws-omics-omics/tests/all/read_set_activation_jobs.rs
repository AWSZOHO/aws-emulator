// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the read-set-activation slice of this service:
//! `StartReadSetActivationJob`, the job's own reader `GetReadSetActivationJob`, and the
//! store's listing `ListReadSetActivationJobs`.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! what a signed AWS SDK request observes. The emulator, store and upload helpers are the
//! ones `multipart_read_set_uploads` and `read_set_upload_parts` own.
//!
//! The rules under test:
//!
//! 1. a start stores a job of the sequence store it was started against and answers from
//!    that record: a minted `ActivationJobId`, that store's id, the modelled non-terminal
//!    `SUBMITTED` and the instant it was created — and a replayed `clientToken` answers with
//!    that same job rather than starting a second;
//! 2. the job's terminal status is what its SOURCES established — every source activated
//!    (`COMPLETED`), none activated (`FAILED`), or some of each
//!    (`COMPLETED_WITH_FAILURES`) — where a source is activated exactly when the store the
//!    job was started against still holds the read set that source names, and each source
//!    reports its own outcome, its `statusMessage` read off the state the read set it names
//!    stood in when the activation reached it (a read set an upload already formed is
//!    readable, so its source reports that no activation was needed);
//! 3. an activated read set is readable: it stands in the modelled active status and every
//!    other member of its metadata is the one it already carried, because an activation
//!    changes what a read set is reachable as and nothing about what it holds;
//! 4. the job is readable by id and listed by its store — in creation order, paged, and
//!    narrowed by the modelled filter — and an id neither resolves under is the modelled
//!    404.
//!
//! The rows differ along what rule 2 generalises over: how many sources a job names (one,
//! several, and the 20 the modelled source list admits), whether each named read set is one
//! the store holds, one no read set carries or one ANOTHER store holds, and whether two
//! sources name the same read set.

use std::time::Instant;

use serde_json::{json, Value};
use service_com_amazonaws_omics_omics::state::{
    ACTIVATION_JOB_COMPLETED_MESSAGE, ACTIVATION_SOURCE_NO_ACTIVATION_NEEDED_MESSAGE,
    ACTIVATION_SOURCE_READ_SET_ABSENT_MESSAGE, FIRST_SEQUENCE_STORE_ID,
    READ_SET_ACTIVATION_JOB_ID_OFFSET, READ_SET_ACTIVATION_JOB_NOT_FOUND_MESSAGE,
    READ_SET_ACTIVATION_JOB_STATUS_COMPLETED,
    READ_SET_ACTIVATION_JOB_STATUS_COMPLETED_WITH_FAILURES,
    READ_SET_ACTIVATION_JOB_STATUS_FAILED, READ_SET_ACTIVATION_JOB_STATUS_SUBMITTED,
    READ_SET_ACTIVATION_SOURCE_STATUS_FAILED, READ_SET_ACTIVATION_SOURCE_STATUS_FINISHED,
    READ_SET_STATUS_ACTIVE, SEQUENCE_STORE_NOT_FOUND_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::multipart_read_set_uploads::{
    create_store, create_upload, created_upload_id, emulator_holding_its_engine,
};
use crate::private_workflow_runs::{
    assert_absent, assert_members, assert_timestamp, call, error_code, page_of,
};
use crate::read_set_upload_parts::{complete_upload, parts_list, read_set_metadata, upload_all};
use crate::run_output_objects::{POLL_DEADLINE, POLL_PAUSE};

/// The published bounds of the modelled `ActivationJobId` length (10..36).
/// Source: the `id` member of `StartReadSetActivationJobResponse`.
const ACTIVATION_JOB_ID_WIDTH: (usize, usize) = (10, 36);

/// Every TERMINAL value of the modelled `ReadSetActivationJobStatus`: what a poll waits
/// for.
/// Source: `smithy_query(query="shape",shape="ReadSetActivationJobStatus")` -> SUBMITTED |
/// IN_PROGRESS | CANCELLING | CANCELLED | FAILED | COMPLETED | COMPLETED_WITH_FAILURES.
const TERMINAL_JOB_STATUSES: &[&str] = &[
    "CANCELLED",
    "FAILED",
    "COMPLETED",
    "COMPLETED_WITH_FAILURES",
];

/// The most sources one start may name, from the modelled `StartReadSetActivationJobRequest`
/// `sources` length (1..20).
const MAX_SOURCES: usize = 20;

/// A `SequenceStoreId`-shaped id (len 10..36, `^[0-9]+$`) no store of this emulator carries.
const UNHELD_STORE_ID: &str = "9999999999";

/// What one source of a start names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    /// A read set the store the job is started against holds.
    HeldHere,
    /// The read set the row's FIRST source names, again: one job may name one read set
    /// twice.
    HeldHereAgain,
    /// An id no read set of that store carries.
    Absent,
    /// A read set ANOTHER sequence store holds, which this store does not.
    OtherStore,
}

impl Source {
    /// The modelled `ReadSetActivationJobItemStatus` a source of this kind must end in.
    fn expected_status(self) -> &'static str {
        match self {
            Self::HeldHere | Self::HeldHereAgain => READ_SET_ACTIVATION_SOURCE_STATUS_FINISHED,
            Self::Absent | Self::OtherStore => READ_SET_ACTIVATION_SOURCE_STATUS_FAILED,
        }
    }

    /// The `statusMessage` it must carry: a read set this store holds was formed by an
    /// upload, so it is already readable and the source reports that it needed no
    /// activation; an id the store holds no read set under gets the statement that says so.
    fn expected_message(self) -> &'static str {
        match self {
            Self::HeldHere | Self::HeldHereAgain => {
                ACTIVATION_SOURCE_NO_ACTIVATION_NEEDED_MESSAGE
            }
            Self::Absent | Self::OtherStore => ACTIVATION_SOURCE_READ_SET_ABSENT_MESSAGE,
        }
    }
}

/// One row: the sources a start names, and the terminal status they establish.
struct JobCase {
    case: &'static str,
    sources: Vec<Source>,
    status: &'static str,
}

/// The table, varying along the source count, which read set each source names, and whether
/// one read set is named twice.
fn job_cases() -> Vec<JobCase> {
    let mut cases = vec![
        JobCase {
            case: "one read set the store holds",
            sources: vec![Source::HeldHere],
            status: READ_SET_ACTIVATION_JOB_STATUS_COMPLETED,
        },
        JobCase {
            case: "three read sets the store holds",
            sources: vec![Source::HeldHere, Source::HeldHere, Source::HeldHere],
            status: READ_SET_ACTIVATION_JOB_STATUS_COMPLETED,
        },
        JobCase {
            case: "the same read set named twice",
            sources: vec![Source::HeldHere, Source::HeldHereAgain],
            status: READ_SET_ACTIVATION_JOB_STATUS_COMPLETED,
        },
        JobCase {
            case: "an id no read set of the store carries",
            sources: vec![Source::Absent],
            status: READ_SET_ACTIVATION_JOB_STATUS_FAILED,
        },
        JobCase {
            case: "a read set another store holds",
            sources: vec![Source::OtherStore],
            status: READ_SET_ACTIVATION_JOB_STATUS_FAILED,
        },
        JobCase {
            case: "one held read set and one absent id",
            sources: vec![Source::HeldHere, Source::Absent],
            status: READ_SET_ACTIVATION_JOB_STATUS_COMPLETED_WITH_FAILURES,
        },
        JobCase {
            case: "two absent ids",
            sources: vec![Source::Absent, Source::Absent],
            status: READ_SET_ACTIVATION_JOB_STATUS_FAILED,
        },
    ];
    // The top of the modelled source list: one source the store can activate and the rest
    // naming nothing, so the widest job this service takes is graded the same way.
    let mut widest = vec![Source::HeldHere];
    widest.extend(std::iter::repeat_n(Source::Absent, MAX_SOURCES - 1));
    cases.push(JobCase {
        case: "the most sources the model admits",
        sources: widest,
        status: READ_SET_ACTIVATION_JOB_STATUS_COMPLETED_WITH_FAILURES,
    });
    cases
}

/// `POST /sequencestore/{store}/activationjob`.
async fn start_activation(
    router: &MultiServiceRouter,
    sequence_store_id: &str,
    body: &Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/sequencestore/{sequence_store_id}/activationjob"),
        Some(body),
    )
    .await
}

/// `GET /sequencestore/{store}/activationjob/{id}`.
async fn get_activation(
    router: &MultiServiceRouter,
    sequence_store_id: &str,
    id: &str,
) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/sequencestore/{sequence_store_id}/activationjob/{id}"),
        None,
    )
    .await
}

/// `POST /sequencestore/{store}/activationjobs{query}` with `filter` as the body.
async fn list_activations(
    router: &MultiServiceRouter,
    sequence_store_id: &str,
    query: &str,
    filter: Option<&Value>,
) -> (u16, Value) {
    let body = match filter {
        Some(filter) => json!({ "filter": filter }),
        None => json!({}),
    };
    call(
        router,
        "POST",
        &format!("/sequencestore/{sequence_store_id}/activationjobs{query}"),
        Some(&body),
    )
    .await
}

/// The `activationJobs` list of a 200 listing.
fn listed_jobs(case: &str, status: u16, body: &Value) -> Vec<Value> {
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ListReadSetActivationJobs, got {body:?}"
    );
    // A page that produced no item states its `activationJobs` member with null rather than
    // with an empty array (the rule `tests/all/collection_member_presence.rs` pins), so a
    // null reads as the page of none it stands for.
    page_of(case, "activationJobs", body)
}

/// The `sources` list of a job read.
fn job_sources(case: &str, body: &Value) -> Vec<Value> {
    body.get("sources")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the job carried no sources, got {body:?}"))
}

/// Form one read set in `store` and answer its id: an upload of one small part, completed.
async fn create_read_set(router: &MultiServiceRouter, store: &str, name: &str) -> String {
    let (status, body) = create_upload(
        router,
        store,
        &json!({
            "name": name,
            "sourceFileType": "FASTQ",
            "subjectId": format!("subject for {name}"),
            "sampleId": format!("sample for {name}"),
        }),
    )
    .await;
    let upload = created_upload_id(name, status, &body);
    let parts: Vec<(&'static str, i32, Vec<u8>)> =
        vec![("SOURCE1", 1, b"@r1\nACGT\n+\nIIII\n".to_vec())];
    let listed = upload_all(router, name, store, &upload, &parts).await;
    let (status, body) = complete_upload(router, store, &upload, &parts_list(&listed)).await;
    assert_eq!(
        status, 200,
        "case {name:?}: expected 200 from CompleteMultipartReadSetUpload, got {body:?}"
    );
    body.get("readSetId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {name:?}: the completion carried no readSetId, got {body:?}"))
        .to_string()
}

/// Assert `id` is the decimal the modelled `ActivationJobId` describes, minted from this
/// service's own activation-job range.
fn assert_job_id_form(case: &str, id: &str) {
    let (min, max) = ACTIVATION_JOB_ID_WIDTH;
    assert!(
        id.len() >= min && id.len() <= max && id.bytes().all(|b| b.is_ascii_digit()),
        "case {case:?}: expected a {min}..{max} digit decimal activation job id, got {id:?}"
    );
    let value: u64 = id
        .parse()
        .unwrap_or_else(|_| panic!("case {case:?}: id {id:?} does not parse as a number"));
    let floor = FIRST_SEQUENCE_STORE_ID + READ_SET_ACTIVATION_JOB_ID_OFFSET;
    assert!(
        value >= floor,
        "case {case:?}: expected an activation job id at or above {floor}, got {value}"
    );
}

/// The job once the clock has moved it to a terminal status: the CONDITION is polled, so a
/// fast machine never waits and a loaded one still settles.
async fn settled_job(
    router: &MultiServiceRouter,
    store: &str,
    id: &str,
    case: &str,
) -> Value {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let (status, body) = get_activation(router, store, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetReadSetActivationJob, got {body:?}"
        );
        let reported = body
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if TERMINAL_JOB_STATUSES.contains(&reported) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the activation job to reach a terminal status within \
             {POLL_DEADLINE:?}, last read {body:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// The read set ids a row's sources name, in the order the row names them, beside the ids of
/// the read sets this store holds that the row activated.
async fn row_sources(
    router: &MultiServiceRouter,
    store: &str,
    other_store_read_set: &str,
    row: &JobCase,
) -> Vec<String> {
    let mut named = Vec::new();
    let mut first_held: Option<String> = None;
    for (index, source) in row.sources.iter().enumerate() {
        let id = match source {
            Source::HeldHere => {
                let id =
                    create_read_set(router, store, &format!("{} source {index}", row.case)).await;
                first_held.get_or_insert(id.clone());
                id
            }
            Source::HeldHereAgain => first_held
                .clone()
                .unwrap_or_else(|| panic!("case {:?}: no earlier held source", row.case)),
            // A `ReadSetId`-shaped id (len 10..36, `^[0-9]+$`) outside every range this
            // service mints from, so no read set of any store carries it.
            Source::Absent => format!("90000000{index:02}"),
            Source::OtherStore => other_store_read_set.to_string(),
        };
        named.push(id);
    }
    named
}

/// The start body naming `read_sets` as the job's sources.
fn sources_body(read_sets: &[String], client_token: Option<&str>) -> Value {
    let sources: Vec<Value> = read_sets
        .iter()
        .map(|id| json!({ "readSetId": id }))
        .collect();
    match client_token {
        Some(token) => json!({ "sources": sources, "clientToken": token }),
        None => json!({ "sources": sources }),
    }
}

#[tokio::test]
async fn a_start_stores_a_job_of_the_store_it_was_started_against() {
    let (router, _engine) = emulator_holding_its_engine();
    let store = create_store(&router, "the store activation jobs are started against").await;
    let other = create_store(&router, "the store that holds somebody else's read set").await;
    let elsewhere = create_read_set(&router, &other, "a read set of another store").await;

    for row in job_cases() {
        let case = row.case;
        let named = row_sources(&router, &store, &elsewhere, &row).await;
        let (status, body) = start_activation(&router, &store, &sources_body(&named, None)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from StartReadSetActivationJob, got {status} {body:?} \
             ({})",
            error_code(&body)
        );
        let id = body
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the start carried no id, got {body:?}"))
            .to_string();
        assert_job_id_form(case, &id);
        assert_members(
            case,
            "StartReadSetActivationJob",
            &json!({
                "sequenceStoreId": store,
                // A job this call accepted is not finished: the status it answers with is the
                // modelled non-terminal one, whatever its sources go on to establish.
                "status": READ_SET_ACTIVATION_JOB_STATUS_SUBMITTED,
            }),
            &body,
        );
        assert_timestamp(case, "creationTime", &body);

        // The job IS in the store: its own reader resolves the id the start minted, under
        // the store the start named, and reports the same identity and creation instant.
        let (status, read) = get_activation(&router, &store, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetReadSetActivationJob, got {read:?}"
        );
        assert_members(
            case,
            "GetReadSetActivationJob",
            &json!({
                "id": id,
                "sequenceStoreId": store,
                "creationTime": body.get("creationTime").cloned().unwrap_or(Value::Null),
            }),
            &read,
        );
        // Every source the request named is reported back, in that order, so a job that
        // names one read set twice reports two sources.
        let sources = job_sources(case, &read);
        let reported: Vec<&str> = sources
            .iter()
            .map(|source| source.get("readSetId").and_then(Value::as_str).unwrap_or_default())
            .collect();
        let expected: Vec<&str> = named.iter().map(String::as_str).collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the sources the start named, got {sources:?}"
        );
    }
}

#[tokio::test]
async fn a_jobs_terminal_status_is_what_its_sources_established() {
    let (router, _engine) = emulator_holding_its_engine();
    let store = create_store(&router, "the store a graded job belongs to").await;
    let other = create_store(&router, "the store holding a read set this one does not").await;
    let elsewhere = create_read_set(&router, &other, "a read set outside the job's store").await;

    for row in job_cases() {
        let case = row.case;
        let named = row_sources(&router, &store, &elsewhere, &row).await;
        let (status, body) = start_activation(&router, &store, &sources_body(&named, None)).await;
        assert_eq!(status, 200, "case {case:?}: expected 200, got {body:?}");
        let id = body
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the start carried no id, got {body:?}"))
            .to_string();

        let settled = settled_job(&router, &store, &id, case).await;
        assert_eq!(
            settled.get("status").and_then(Value::as_str),
            Some(row.status),
            "case {case:?}: expected the job to end {}, got {settled:?}",
            row.status
        );
        // A job that reached a terminal status completed at an instant, and one that
        // finished every source says so; a job some of whose sources failed carries no
        // success message.
        assert_timestamp(case, "completionTime", &settled);
        if row.status == READ_SET_ACTIVATION_JOB_STATUS_COMPLETED {
            assert_members(
                case,
                "GetReadSetActivationJob",
                &json!({ "statusMessage": ACTIVATION_JOB_COMPLETED_MESSAGE }),
                &settled,
            );
        } else {
            assert_absent(case, &["statusMessage"], &settled);
        }

        // Each source reports its OWN outcome, in the order the start named them.
        let sources = job_sources(case, &settled);
        assert_eq!(
            sources.len(),
            row.sources.len(),
            "case {case:?}: expected one reported source per named source, got {sources:?}"
        );
        for (index, (source, reported)) in row.sources.iter().zip(&sources).enumerate() {
            assert_members(
                case,
                "GetReadSetActivationJob",
                &json!({
                    "readSetId": named[index],
                    "status": source.expected_status(),
                    "statusMessage": source.expected_message(),
                }),
                reported,
            );
        }
    }
}

#[tokio::test]
async fn an_activated_read_set_is_readable_and_otherwise_unchanged() {
    let (router, _engine) = emulator_holding_its_engine();
    let store = create_store(&router, "the store whose read sets are activated").await;

    for row in job_cases() {
        let case = row.case;
        // Only the rows that activate a read set this store holds have one to read back.
        if !row.sources.contains(&Source::HeldHere) {
            continue;
        }
        let named = row_sources(&router, &store, UNHELD_STORE_ID, &row).await;
        let activated: Vec<String> = row
            .sources
            .iter()
            .zip(&named)
            .filter(|(source, _)| **source == Source::HeldHere)
            .map(|(_, id)| id.clone())
            .collect();
        let mut before = Vec::new();
        for id in &activated {
            let (status, metadata) = read_set_metadata(&router, &store, id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from GetReadSetMetadata, got {metadata:?}"
            );
            before.push(metadata);
        }

        let (status, body) = start_activation(&router, &store, &sources_body(&named, None)).await;
        assert_eq!(status, 200, "case {case:?}: expected 200, got {body:?}");
        let id = body
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        settled_job(&router, &store, &id, case).await;

        for (read_set_id, was) in activated.iter().zip(&before) {
            let (status, metadata) = read_set_metadata(&router, &store, read_set_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from GetReadSetMetadata, got {metadata:?}"
            );
            assert_eq!(
                metadata.get("status").and_then(Value::as_str),
                Some(READ_SET_STATUS_ACTIVE),
                "case {case:?}: expected read set {read_set_id} to stand {READ_SET_STATUS_ACTIVE} \
                 once its activation finished, got {metadata:?}"
            );
            // An activation decides what a read set is reachable as, not what it holds: every
            // other member is the one the read set already carried.
            assert_eq!(
                &metadata, was,
                "case {case:?}: expected read set {read_set_id} to report the same document, \
                 got {metadata:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_replayed_client_token_answers_with_the_job_it_started() {
    let (router, _engine) = emulator_holding_its_engine();
    let store = create_store(&router, "the store a replayed token starts one job in").await;
    let elsewhere = create_store(&router, "the store the same token starts its own job in").await;
    let read_set = create_read_set(&router, &store, "the read set a replayed start names").await;
    let named = vec![read_set];

    let token = "activation-token-1";
    let (status, first) =
        start_activation(&router, &store, &sources_body(&named, Some(token))).await;
    assert_eq!(status, 200, "case \"first start\": expected 200, got {first:?}");
    let (status, again) =
        start_activation(&router, &store, &sources_body(&named, Some(token))).await;
    assert_eq!(status, 200, "case \"replayed start\": expected 200, got {again:?}");
    assert_eq!(
        again, first,
        "case \"replayed start\": expected the job the first call started, got {again:?}"
    );

    // One job, not two: the replay started nothing.
    let (status, body) = list_activations(&router, &store, "", None).await;
    let jobs = listed_jobs("replayed start", status, &body);
    assert_eq!(
        jobs.len(),
        1,
        "case \"replayed start\": expected the store to hold one job, got {jobs:?}"
    );

    // A token is scoped to the store its job belongs to: the same token presented for
    // another store names no job of that store and starts one.
    let other_read_set =
        create_read_set(&router, &elsewhere, "the read set the other store activates").await;
    let (status, other) = start_activation(
        &router,
        &elsewhere,
        &sources_body(&[other_read_set], Some(token)),
    )
    .await;
    assert_eq!(status, 200, "case \"another store\": expected 200, got {other:?}");
    assert_ne!(
        other.get("id"),
        first.get("id"),
        "case \"another store\": expected a job of its own, got {other:?}"
    );
    assert_eq!(
        other.get("sequenceStoreId").and_then(Value::as_str),
        Some(elsewhere.as_str()),
        "case \"another store\": expected the job to belong to that store, got {other:?}"
    );
}

#[tokio::test]
async fn the_listing_reports_the_stores_jobs_in_creation_order_and_pages() {
    let (router, _engine) = emulator_holding_its_engine();
    let store = create_store(&router, "the store a listing walks").await;
    let elsewhere = create_store(&router, "the store whose jobs this listing must not carry").await;
    let read_set = create_read_set(&router, &store, "the read set every listed job names").await;

    // Four jobs of this store, and one of another, so the listing is narrowed to the store
    // the request names and nothing else.
    let mut started = Vec::new();
    for round in 0..4 {
        let (status, body) =
            start_activation(
                &router,
                &store,
                &sources_body(std::slice::from_ref(&read_set), None),
            )
            .await;
        assert_eq!(status, 200, "case \"job {round}\": expected 200, got {body:?}");
        started.push(
            body.get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        );
    }
    let other_read_set = create_read_set(&router, &elsewhere, "another store's read set").await;
    let (status, body) =
        start_activation(&router, &elsewhere, &sources_body(&[other_read_set], None)).await;
    assert_eq!(status, 200, "case \"another store's job\": expected 200, got {body:?}");

    let (status, body) = list_activations(&router, &store, "", None).await;
    let jobs = listed_jobs("every job", status, &body);
    let listed: Vec<&str> = jobs
        .iter()
        .map(|job| job.get("id").and_then(Value::as_str).unwrap_or_default())
        .collect();
    let expected: Vec<&str> = started.iter().map(String::as_str).collect();
    assert_eq!(
        listed, expected,
        "case \"every job\": expected the store's jobs in creation order, got {jobs:?}"
    );
    assert_absent("every job", &["nextToken"], &body);
    for job in &jobs {
        assert_members(
            "every job",
            "ListReadSetActivationJobs",
            &json!({ "sequenceStoreId": store }),
            job,
        );
        assert_timestamp("every job", "creationTime", job);
    }

    // One job per page: the walk is the same order, every job once, and the last page
    // carries no token.
    let mut paged = Vec::new();
    let mut query = "?maxResults=1".to_string();
    loop {
        let (status, body) = list_activations(&router, &store, &query, None).await;
        let page = listed_jobs("paged", status, &body);
        assert!(
            page.len() <= 1,
            "case \"paged\": expected at most one job per page, got {page:?}"
        );
        paged.extend(
            page.iter()
                .map(|job| job.get("id").and_then(Value::as_str).unwrap_or_default().to_string()),
        );
        match body.get("nextToken").and_then(Value::as_str) {
            Some(token) => query = format!("?maxResults=1&nextToken={token}"),
            None => break,
        }
    }
    assert_eq!(
        paged, started,
        "case \"paged\": expected the same jobs in the same order, got {paged:?}"
    );

    // A token this listing did not issue resumes nothing: it is the modelled 400 rather
    // than a page.
    let (status, body) = list_activations(&router, &store, "?nextToken=rs_3130", None).await;
    assert_eq!(
        status, 400,
        "case \"foreign token\": expected 400, got {status} {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "case \"foreign token\": expected the modelled validation refusal, got {body:?}"
    );
}

#[tokio::test]
async fn the_listing_is_narrowed_by_every_member_of_the_filter() {
    let (router, _engine) = emulator_holding_its_engine();
    let store = create_store(&router, "the store a filtered listing walks").await;
    let read_set = create_read_set(&router, &store, "the read set the filtered jobs name").await;

    // One job that completes and one that fails, so a status filter has both to choose
    // between.
    let (status, completing) =
        start_activation(
            &router,
            &store,
            &sources_body(std::slice::from_ref(&read_set), None),
        )
        .await;
    assert_eq!(status, 200, "case \"completing job\": expected 200, got {completing:?}");
    let completing_id = completing
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let (status, failing) = start_activation(
        &router,
        &store,
        &sources_body(&["9000000099".to_string()], None),
    )
    .await;
    assert_eq!(status, 200, "case \"failing job\": expected 200, got {failing:?}");
    let failing_id = failing
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    settled_job(&router, &store, &completing_id, "completing job").await;
    settled_job(&router, &store, &failing_id, "failing job").await;

    // Each value of the modelled status filter selects the jobs standing in it, and a value
    // no job of the store stands in selects none.
    for (case, status_filter, expected) in [
        (
            "the completed job",
            READ_SET_ACTIVATION_JOB_STATUS_COMPLETED,
            vec![completing_id.clone()],
        ),
        (
            "the failed job",
            READ_SET_ACTIVATION_JOB_STATUS_FAILED,
            vec![failing_id.clone()],
        ),
        (
            "a status no job stands in",
            READ_SET_ACTIVATION_JOB_STATUS_SUBMITTED,
            vec![],
        ),
    ] {
        let (status, body) =
            list_activations(&router, &store, "", Some(&json!({ "status": status_filter }))).await;
        let jobs = listed_jobs(case, status, &body);
        let listed: Vec<String> = jobs
            .iter()
            .map(|job| job.get("id").and_then(Value::as_str).unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            listed, expected,
            "case {case:?}: expected the jobs standing in {status_filter}, got {jobs:?}"
        );
    }

    // The instant bounds are inclusive and bracket the jobs by their creation instant: a
    // window before every job selects none, a window containing them selects both.
    let created = completing
        .get("creationTime")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    for (case, filter, expected) in [
        (
            "a window open at the first job's own instant",
            json!({ "createdAfter": created }),
            2usize,
        ),
        (
            "a window closing before every job",
            json!({ "createdBefore": "2000-01-01T00:00:00Z" }),
            0,
        ),
        (
            "a window opening after every job",
            json!({ "createdAfter": "2999-01-01T00:00:00Z" }),
            0,
        ),
        (
            "a window around every job",
            json!({
                "createdAfter": "2000-01-01T00:00:00Z",
                "createdBefore": "2999-01-01T00:00:00Z",
            }),
            2,
        ),
    ] {
        let (status, body) = list_activations(&router, &store, "", Some(&filter)).await;
        let jobs = listed_jobs(case, status, &body);
        assert_eq!(
            jobs.len(),
            expected,
            "case {case:?}: expected {expected} job(s) for filter {filter}, got {jobs:?}"
        );
    }
}

#[tokio::test]
async fn an_activation_job_resolves_only_under_the_store_that_holds_it() {
    let (router, _engine) = emulator_holding_its_engine();
    let store = create_store(&router, "the store a job is resolved under").await;
    let elsewhere = create_store(&router, "the store the same id must not resolve under").await;
    let read_set = create_read_set(&router, &store, "the read set the resolved job names").await;
    let (status, body) =
        start_activation(&router, &store, &sources_body(&[read_set], None)).await;
    assert_eq!(status, 200, "case \"the stored job\": expected 200, got {body:?}");
    let id = body
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    // Every way a read of this slice can name nothing: the store, the job, and a job id
    // presented under a store that does not hold it.
    for (case, method, path, expected_message) in [
        (
            "a start against a store nothing holds",
            "POST",
            format!("/sequencestore/{UNHELD_STORE_ID}/activationjob"),
            SEQUENCE_STORE_NOT_FOUND_MESSAGE,
        ),
        (
            "a read against a store nothing holds",
            "GET",
            format!("/sequencestore/{UNHELD_STORE_ID}/activationjob/{id}"),
            SEQUENCE_STORE_NOT_FOUND_MESSAGE,
        ),
        (
            "a listing of a store nothing holds",
            "POST",
            format!("/sequencestore/{UNHELD_STORE_ID}/activationjobs"),
            SEQUENCE_STORE_NOT_FOUND_MESSAGE,
        ),
        (
            "an id no job of the store carries",
            "GET",
            format!("/sequencestore/{store}/activationjob/9000000123"),
            READ_SET_ACTIVATION_JOB_NOT_FOUND_MESSAGE,
        ),
        (
            "a job id presented under another store",
            "GET",
            format!("/sequencestore/{elsewhere}/activationjob/{id}"),
            READ_SET_ACTIVATION_JOB_NOT_FOUND_MESSAGE,
        ),
    ] {
        let body = (method == "POST").then(|| json!({ "sources": [{ "readSetId": "9000000124" }] }));
        let (status, answer) = call(&router, method, &path, body.as_ref()).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404, got {status} {answer:?}"
        );
        assert_eq!(
            error_code(&answer),
            "ResourceNotFoundException",
            "case {case:?}: expected the modelled not-found refusal, got {answer:?}"
        );
        assert_eq!(
            answer.get("message").and_then(Value::as_str),
            Some(expected_message),
            "case {case:?}: expected the message {expected_message:?}, got {answer:?}"
        );
    }
}

#[tokio::test]
async fn reading_a_settled_job_leaves_it_where_it_stands() {
    let (router, _engine) = emulator_holding_its_engine();
    let store = create_store(&router, "the store a repeated job read resolves against").await;
    let read_set = create_read_set(&router, &store, "the read set a re-read job names").await;
    let (status, body) =
        start_activation(&router, &store, &sources_body(&[read_set], None)).await;
    assert_eq!(status, 200, "case \"the stored job\": expected 200, got {body:?}");
    let id = body
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    let settled = settled_job(&router, &store, &id, "the stored job").await;
    // Reads report, they do not move the record: every later caller sees the same document,
    // and the listing agrees with the per-id read about it.
    let (status, again) = get_activation(&router, &store, &id).await;
    assert_eq!(status, 200, "case \"the stored job\": expected 200, got {again:?}");
    assert_eq!(
        again, settled,
        "case \"the stored job\": every later read must report the same document, got {again:?}"
    );
    let (status, body) = list_activations(&router, &store, "", None).await;
    let jobs = listed_jobs("the stored job", status, &body);
    let listed = jobs
        .first()
        .unwrap_or_else(|| panic!("case \"the stored job\": the listing carried no job"));
    assert_members(
        "the stored job",
        "ListReadSetActivationJobs",
        &json!({
            "id": id,
            "sequenceStoreId": store,
            "status": settled.get("status").cloned().unwrap_or(Value::Null),
            "creationTime": settled.get("creationTime").cloned().unwrap_or(Value::Null),
            "completionTime": settled.get("completionTime").cloned().unwrap_or(Value::Null),
        }),
        listed,
    );
}
