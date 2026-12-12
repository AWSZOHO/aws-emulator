// SPDX-License-Identifier: CC0-1.0

//! How `DescribeRecommendationExportJobs` pages a selection the CLOCK moves under the walk.
//!
//! Every call goes through the shared wire harness (`tests/all/harness.rs`), i.e. the same
//! `MultiServiceRouter::dispatch` the emulator's front door uses, so what these tests prove is
//! what a client sees.
//!
//! An export job's `JobStatus` is not stored: it is DERIVED from the instant the job was
//! created, so a `JobStatus` filter selects on a value the clock moves and the membership —
//! and the order — of what one request selects changes between two pages of one walk with no
//! call in between. The rule asserted here is therefore the rule this service's other readers
//! over a sequence re-derived per call follow: a page resumes AFTER the job the previous page
//! ended with, so
//!
//! * every job the walk had not yet reached is reported exactly once, whatever leaves the
//!   selection while the walk is in flight;
//! * a job that joins the selection BEFORE the page boundary in creation order — one the walk
//!   has already run past — is not reported a second time, while one that joins AFTER it is
//!   still ahead of the walk and is reported;
//! * a walk whose remainder has emptied ends with an empty last page rather than refusing the
//!   token it minted itself;
//! * and only a token naming a job this Region reports no longer at all is refused.
//!
//! Nothing here waits for the clock. The lifecycle of a job is derived from one stored instant,
//! so each row PLACES each job at the step it wants (`ExportJobStore::set_elapsed`) — a job
//! parked at the start of its lifecycle is given an instant far enough ahead of the clock to
//! stay there for the whole suite, however loaded the host — and the walk then observes a
//! selection that moves only when the row moves it.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::{
    service_state, INVALID_NEXT_TOKEN_MESSAGE, JOB_STATUS_COMPLETE, JOB_STATUS_QUEUED,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, create_bucket, emulator_with_engine, error_code, opt_in};

/// The destination bucket the jobs below export to. Compute Optimizer does not create it; the
/// request just names it.
const BUCKET: &str = "export-job-paging";

/// The export surfaces the fixture creates one job each from, in the order it creates them:
/// "you can have only one recommendation export job in progress per Amazon Web Services
/// Region" per resource type, so a fixture that needs several jobs at a transient step of
/// their lifecycle at once creates each from a different surface.
const EXPORT_SURFACES: &[&str] = &[
    "ExportIdleRecommendations",
    "ExportEC2InstanceRecommendations",
    "ExportEBSVolumeRecommendations",
    "ExportLambdaFunctionRecommendations",
    "ExportAutoScalingGroupRecommendations",
];

/// How far into its lifecycle a job placed at its terminal `Complete` step is: well past both
/// steps of the lifecycle, so the status it reports cannot move again while the walk runs.
const SETTLED_SECS: f64 = 3_600.0;

/// How far AHEAD of the clock the creation instant of a job parked at the start of its
/// lifecycle is written, so it reports `Queued` for the whole walk however slowly the host
/// runs: a generous span, not a bound anything waits for.
const PARKED_SECS: f64 = -3_600.0;

/// How far into its lifecycle a job the seven-day reporting window has closed on is.
const EXPIRED_SECS: f64 = 8.0 * 24.0 * 60.0 * 60.0;

/// An emulator with the account opted in and the destination bucket created, plus the engine
/// its state lives in, so a row can place a job's lifecycle where it wants it.
async fn paging_emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = emulator_with_engine();
    create_bucket(&router, BUCKET).await;
    opt_in(&router).await;
    (router, engine)
}

/// One export job per surface, in creation order — the sequence the reader reports over — each
/// parked at the start of its lifecycle so no row depends on how long the fixture took.
async fn created_jobs(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
) -> Vec<String> {
    let mut created: Vec<String> = Vec::new();
    for operation in EXPORT_SURFACES {
        let (status, body) = call(
            router,
            operation,
            json!({"s3DestinationConfig": {"bucket": BUCKET}}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {operation:?}: expected the export to be accepted, got {status}: {body}"
        );
        let job_id = body["jobId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {operation:?}: an accepted export answers a jobId, got {body}")
            })
            .to_string();
        created.push(job_id);
    }
    for job_id in &created {
        place(engine, job_id, PARKED_SECS);
    }
    created
}

/// Place one stored job `elapsed` seconds into the lifecycle the clock owes it, which is what
/// decides the `JobStatus` the reader reports for it.
fn place(engine: &Arc<engine::InMemoryEngine>, job_id: &str, elapsed: f64) {
    let state = service_state(&**engine).expect("the engine bears this service's state");
    assert!(
        state.lock().export_jobs.set_elapsed(job_id, elapsed),
        "the store must hold the job {job_id:?} whose lifecycle is being placed"
    );
}

/// The job ids a `DescribeRecommendationExportJobs` body reports, in the order it reported
/// them.
fn reported_ids(case: &str, body: &Value) -> Vec<String> {
    body["recommendationExportJobs"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the reader reports a job list, got {body}"))
        .iter()
        .map(|job| job["jobId"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// One page of a walk: the request the row makes, asserted accepted — a walk that refuses the
/// token it minted itself fails here — and the ids plus the token it answered.
async fn page(
    router: &MultiServiceRouter,
    case: &str,
    filter: Option<&str>,
    page_size: i32,
    token: Option<&str>,
) -> (Vec<String>, Option<String>) {
    let mut request = json!({"maxResults": page_size});
    if let Some(status) = filter {
        request["filters"] = json!([{"name": "JobStatus", "values": [status]}]);
    }
    if let Some(token) = token {
        request["nextToken"] = json!(token);
    }
    let (http_status, body) = call(router, "DescribeRecommendationExportJobs", request.clone()).await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: expected {request} to be answered, got {http_status}: {body}"
    );
    (
        reported_ids(case, &body),
        body["nextToken"].as_str().map(ToString::to_string),
    )
}

/// What a row moves once the first page of its walk has been reported: the jobs it places at
/// their terminal `Complete` step, which is what makes them leave a `Queued` selection and
/// join a `Complete` one.
struct Row {
    /// The case this row stands for.
    case: &'static str,
    /// The `JobStatus` the walk selects on, or `None` for a walk that selects on none.
    filter: Option<&'static str>,
    /// The jobs — as places in the creation order the fixture built — already at their
    /// terminal step when the walk starts. Every other job is parked at the start of its
    /// lifecycle, i.e. `Queued`.
    settled_before: &'static [usize],
    /// The jobs placed at their terminal step after the walk's FIRST page, i.e. the move the
    /// selection makes under the walk.
    settled_after_first_page: &'static [usize],
    /// The page size the walk asks for.
    page_size: i32,
    /// The jobs the whole walk must report, in order.
    expected: &'static [usize],
}

/// A walk of a selection the clock moves reports every job it had not reached exactly once,
/// repeats none, and never refuses the token it minted.
///
/// The rows differ in HOW the selection moves under the walk — a job already reported leaves
/// it, a job joins it behind the page boundary, the whole remainder empties, nothing moves at
/// all — and in the page size and the filter the walk is taken with, because what the rule
/// turns on is that the selection is re-derived per call, not which way its membership went.
#[tokio::test]
async fn a_walk_of_a_clock_moved_selection_reports_every_job_once() {
    let rows: &[Row] = &[
        Row {
            case: "a job the first page reported leaves the selection",
            filter: Some(JOB_STATUS_QUEUED),
            settled_before: &[],
            settled_after_first_page: &[0],
            page_size: 1,
            expected: &[0, 1, 2, 3, 4],
        },
        Row {
            case: "two jobs the first page reported leave the selection",
            filter: Some(JOB_STATUS_QUEUED),
            settled_before: &[],
            settled_after_first_page: &[0, 1],
            page_size: 2,
            expected: &[0, 1, 2, 3, 4],
        },
        Row {
            case: "a job joins the selection before the page boundary in creation order",
            filter: Some(JOB_STATUS_COMPLETE),
            settled_before: &[1, 3],
            settled_after_first_page: &[0],
            page_size: 1,
            expected: &[1, 3],
        },
        Row {
            case: "a job joins the selection after the page boundary in creation order",
            filter: Some(JOB_STATUS_COMPLETE),
            settled_before: &[0, 4],
            settled_after_first_page: &[2],
            page_size: 1,
            expected: &[0, 2, 4],
        },
        Row {
            case: "the remainder of the selection empties under the walk",
            filter: Some(JOB_STATUS_QUEUED),
            settled_before: &[],
            settled_after_first_page: &[1, 2, 3, 4],
            page_size: 1,
            expected: &[0],
        },
        Row {
            case: "nothing moves, one job per page",
            filter: Some(JOB_STATUS_COMPLETE),
            settled_before: &[0, 2, 4],
            settled_after_first_page: &[],
            page_size: 1,
            expected: &[0, 2, 4],
        },
        Row {
            case: "nothing moves, no filter at all, two jobs per page",
            filter: None,
            settled_before: &[1],
            settled_after_first_page: &[],
            page_size: 2,
            expected: &[0, 1, 2, 3, 4],
        },
    ];

    for row in rows {
        let (router, engine) = paging_emulator().await;
        let created = created_jobs(&router, &engine).await;
        for place_in_order in row.settled_before {
            place(&engine, &created[*place_in_order], SETTLED_SECS);
        }

        let expected: Vec<String> = row
            .expected
            .iter()
            .map(|place_in_order| created[*place_in_order].clone())
            .collect();

        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages: usize = 0;
        loop {
            let (reported, next) =
                page(&router, row.case, row.filter, row.page_size, token.as_deref()).await;
            walked.extend(reported);
            pages += 1;
            if pages == 1 {
                for place_in_order in row.settled_after_first_page {
                    place(&engine, &created[*place_in_order], SETTLED_SECS);
                }
            }
            token = next;
            if token.is_none() {
                break;
            }
            assert!(
                pages <= created.len() + 1,
                "case {:?}: the walk does not terminate, reported {walked:?} so far",
                row.case
            );
        }

        assert_eq!(
            walked, expected,
            "case {:?}: expected the walk to report {expected:?}, got {walked:?}",
            row.case
        );
    }
}

/// A `nextToken` naming a job this Region reports no longer at all is REFUSED, with the one
/// sentence this service words that refusal with — not answered with a page that steps over
/// the jobs between.
///
/// The seven-day window a job is reported in closes by the clock, so the job a page ended with
/// can leave the reported sequence altogether; the control is the same token while the job it
/// names is still reported, which resumes the walk.
#[tokio::test]
async fn a_token_naming_a_job_past_the_reporting_window_is_refused() {
    let (router, engine) = paging_emulator().await;
    let created = created_jobs(&router, &engine).await;

    let (first, token) = page(&router, "the first page", None, 1, None).await;
    assert_eq!(
        first,
        created[..1].to_vec(),
        "the first page reports the oldest job, got {first:?}"
    );
    let token = token.expect("a one-job page of a five-job sequence hands out a token");

    // The control: the token resumes the walk while the job it names is still reported.
    let (resumed, _) = page(&router, "the token as minted", None, 1, Some(&token)).await;
    assert_eq!(
        resumed,
        created[1..2].to_vec(),
        "the resumed page reports the job after the boundary, got {resumed:?}"
    );

    // The job the token names ages out of the seven-day window, so the token names no job of
    // the sequence any more.
    place(&engine, &created[0], EXPIRED_SECS);
    let (status, body) = call(
        &router,
        "DescribeRecommendationExportJobs",
        json!({"maxResults": 1, "nextToken": token}),
    )
    .await;
    assert_eq!(
        status, 400,
        "a token naming a job outside the reporting window must be refused, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidParameterValueException",
        "expected InvalidParameterValueException, got {body}"
    );
    assert_eq!(
        body["message"].as_str().unwrap_or_default(),
        INVALID_NEXT_TOKEN_MESSAGE,
        "expected the crate's one sentence for an unresumable token, got {body}"
    );
    assert!(
        body["recommendationExportJobs"].is_null(),
        "a refused read reports no page at all, got {body}"
    );
}
