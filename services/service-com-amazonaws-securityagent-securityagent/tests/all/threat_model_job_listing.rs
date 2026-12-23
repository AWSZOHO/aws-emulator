// SPDX-License-Identifier: CC0-1.0

//! What `ListThreatModelJobs` REPORTS, end to end over the wire: the jobs the store holds
//! for ONE threat model of ONE agent space, paged.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots, as a
//! `restJson1` `POST /<OperationName>` with a JSON body signed for the `securityagent`
//! signing name; the harness is `crate::support`. So nothing in this file can pass against
//! a handler that answers a canned body: a summary must come back out of the shared store,
//! under the records `StartThreatModelJob` persisted there.
//!
//! The rules this suite owns:
//!
//! * a listing reports every job the named threat model of the named agent space holds and
//!   nothing else, each summary carrying the members `ThreatModelJobSummary` declares, read
//!   off the stored record — so a summary agrees with what the batch read of that job id
//!   reports, including the status the clock has made due on it;
//! * a page holds at most `maxResults` summaries and `nextToken` resumes exactly where the
//!   page ended, so paging reaches every job once whatever the page size, and listing
//!   changes nothing a later caller sees;
//! * an agent space or a threat model the account does not hold has no jobs to list, and a
//!   page request the service cannot act on is refused rather than served.
//!
//! Each case asserts its rule over a TABLE of inputs: the rows differ along how many jobs
//! the listed threat model holds, the page size asked for (one, several, the exact count,
//! past the count, absent, past the service's ceiling), which threat model and which agent
//! space is listed, which status the listed jobs have reached, and which unusable page
//! request is sent.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_securityagent_securityagent::state::{
    AGENT_SPACE_NOT_FOUND, JOB_STATUS_COMPLETED, JOB_STATUS_IN_PROGRESS, JOB_STATUS_STOPPED,
    MAX_PAGE_SIZE, THREAT_MODEL_NOT_FOUND,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{array, call, emulator, member, ok, Answer};

/// The IAM role the agent spaces of this suite associate with themselves
/// (`AWSResources$iamRoles`), and so the role a threat model created in one may run as.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreatModelJobs";

/// How long a poll for a status the clock owes keeps looking before it gives up.
///
/// Generous on purpose: the condition it waits for is a stored due instant (the service's
/// own settle span) and not the speed of the host, so the deadline only has to be far above
/// the span, never tight. Nothing here asserts on elapsed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long the poll waits between two reads while the clock has not made the outcome due
/// yet.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The members `ThreatModelJobSummary` declares, and the only ones a summary may carry
/// (source: `smithy_query(query="shape",shape="ThreatModelJobSummary")` — `threatModelJobId`
/// and `threatModelId` `@required`, `agentSpaceId`, `title`, `status`, `createdAt` and
/// `updatedAt` optional).
const SUMMARY_MEMBERS: [&str; 7] = [
    "threatModelJobId",
    "threatModelId",
    "agentSpaceId",
    "title",
    "status",
    "createdAt",
    "updatedAt",
];

/// One threat model job as a summary reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Summary {
    threat_model_job_id: String,
    threat_model_id: String,
    agent_space_id: String,
    title: String,
    status: String,
    created_at: String,
    updated_at: String,
}

/// `CreateAgentSpace` listing [`LISTED_ROLE`], as the id of the record it minted.
async fn create_agent_space(router: &MultiServiceRouter, name: &str, case: &str) -> String {
    let created = ok(
        router,
        "CreateAgentSpace",
        &json!({
            "name": name,
            "awsResources": {"iamRoles": [LISTED_ROLE]},
        }),
        case,
    )
    .await;
    member(&created, "agentSpaceId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateAgentSpace returned no agentSpaceId"))
}

/// One stored threat model in `agent_space_id`, as the id the create minted.
///
/// The configuration names material the analysis READS — a source code repository — since a
/// threat model that names none of `scopeDocs`, `assets.sourceCode` or
/// `assets.integratedRepositories` has nothing to analyse and is refused rather than stored
/// (`tests/all/threat_model_analysable_inputs.rs` owns that rule).
async fn create_threat_model(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    title: &str,
    case: &str,
) -> String {
    let created = ok(
        router,
        "CreateThreatModel",
        &json!({
            "agentSpaceId": agent_space_id,
            "title": title,
            "serviceRole": LISTED_ROLE,
            "assets": {
                "sourceCode": [{"s3Location": format!("s3://sec-agent/{title}.zip")}],
            },
        }),
        case,
    )
    .await;
    member(&created, "threatModelId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateThreatModel returned no threatModelId"))
}

/// One job of `threat_model_id`, as the id the start minted.
async fn start_job(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_model_id: &str,
    case: &str,
) -> String {
    let started = ok(
        router,
        "StartThreatModelJob",
        &json!({"agentSpaceId": agent_space_id, "threatModelId": threat_model_id}),
        case,
    )
    .await;
    member(&started, "threatModelJobId")
        .unwrap_or_else(|| panic!("case {case:?}: the start returned no threatModelJobId"))
}

/// One `ListThreatModelJobs` call, as the whole answer the emulator gave.
async fn list_page(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_model_id: &str,
    page_size: Option<i32>,
    token: Option<&str>,
) -> Answer {
    let mut request = json!({
        "agentSpaceId": agent_space_id,
        "threatModelId": threat_model_id,
    });
    if let Some(size) = page_size {
        request["maxResults"] = json!(size);
    }
    if let Some(token) = token {
        request["nextToken"] = json!(token);
    }
    call(router, "ListThreatModelJobs", &request).await
}

/// A string member a summary must carry.
fn text(entry: &Value, name: &str, case: &str) -> String {
    member(entry, name)
        .unwrap_or_else(|| panic!("case {case:?}: expected a string {name} on {entry}"))
}

/// RULE: a `@timestampFormat("date-time")` member travels as an RFC 3339 instant STRING on
/// this service's restJson1 wire, never as an epoch number, so the value a summary carries
/// parses as one.
fn instant(entry: &Value, name: &str, case: &str) -> String {
    let text = text(entry, name, case);
    DateTime::from_str(&text, Format::DateTime).unwrap_or_else(|e| {
        panic!("case {case:?}: expected {name} to be an RFC 3339 instant, got {text:?} ({e})")
    });
    text
}

/// The summaries one 200 page reported, read off the payload.
///
/// Also the place the SHAPE of a summary is checked: `threatModelJobSummaries` is present on
/// every answer — even an empty one — and each entry carries only the members
/// [`SUMMARY_MEMBERS`] names.
fn page_summaries(payload: &Value, case: &str) -> Vec<Summary> {
    array(payload, "threatModelJobSummaries", case)
        .iter()
        .map(|entry| {
            let object = entry
                .as_object()
                .unwrap_or_else(|| panic!("case {case:?}: a summary is not an object: {entry}"));
            for name in object.keys() {
                assert!(
                    SUMMARY_MEMBERS.contains(&name.as_str()),
                    "case {case:?}: a summary carries the undeclared member {name:?}: {entry}"
                );
            }
            Summary {
                threat_model_job_id: text(entry, "threatModelJobId", case),
                threat_model_id: text(entry, "threatModelId", case),
                agent_space_id: text(entry, "agentSpaceId", case),
                title: text(entry, "title", case),
                status: text(entry, "status", case),
                created_at: instant(entry, "createdAt", case),
                updated_at: instant(entry, "updatedAt", case),
            }
        })
        .collect()
}

/// Every summary a threat model's listing reports, walked page by page with `page_size`:
/// the cursor is followed until the answer carries none.
///
/// Each page is required to hold at most `page_size` summaries and to carry a `nextToken`
/// exactly when another record remains, which is what makes the walk terminate.
async fn walk(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_model_id: &str,
    page_size: Option<i32>,
    case: &str,
) -> Vec<Summary> {
    let mut collected = Vec::new();
    let mut token: Option<String> = None;
    // A page always carries at least one record when one remains, so a threat model holding
    // its quota of jobs needs at most that many pages; one more than the page ceiling bounds
    // the walk whatever the page size.
    for _ in 0..=MAX_PAGE_SIZE {
        let answer = list_page(
            router,
            agent_space_id,
            threat_model_id,
            page_size,
            token.as_deref(),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected ListThreatModelJobs to answer 200, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        let summaries = page_summaries(&answer.body, case);
        if let Some(size) = page_size {
            assert!(
                summaries.len() <= size.max(0) as usize,
                "case {case:?}: expected at most {size} summaries on a page, got {}",
                summaries.len()
            );
        }
        collected.extend(summaries);
        token = member(&answer.body, "nextToken");
        if token.is_none() {
            return collected;
        }
    }
    panic!("case {case:?}: paging ListThreatModelJobs did not terminate")
}

/// The one job `threat_model_job_id` names, as `BatchGetThreatModelJobs` reports it.
async fn read_job(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_model_job_id: &str,
    case: &str,
) -> Value {
    let payload = ok(
        router,
        "BatchGetThreatModelJobs",
        &json!({
            "agentSpaceId": agent_space_id,
            "threatModelJobIds": [threat_model_job_id],
        }),
        case,
    )
    .await;
    array(&payload, "threatModelJobs", case)
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the job {threat_model_job_id} must read back"))
}

/// List until the summary of `threat_model_job_id` reports `status`, or give up after
/// [`SETTLE_DEADLINE`].
///
/// Waits for the CONDITION rather than for a span: the outcome is due at an instant the
/// store holds, so this looks again until the listing reports it.
async fn poll_listing_until_status(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_model_id: &str,
    threat_model_job_id: &str,
    status: &str,
    case: &str,
) -> Summary {
    let give_up_at = Instant::now() + SETTLE_DEADLINE;
    loop {
        let summaries = walk(router, agent_space_id, threat_model_id, None, case).await;
        let found = summaries
            .iter()
            .find(|summary| summary.threat_model_job_id == threat_model_job_id)
            .unwrap_or_else(|| {
                panic!("case {case:?}: the listing reported no summary for {threat_model_job_id}")
            });
        if found.status == status {
            return found.clone();
        }
        assert!(
            Instant::now() < give_up_at,
            "case {case:?}: expected the listed job to reach {status}, it is still {found:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: a listing reports every job the named threat model of the named agent space holds
/// and nothing else, each summary projected from the stored record — so what it reports for
/// a job id is what the batch read of that id reports, member for member.
#[tokio::test]
async fn a_listing_reports_the_jobs_of_the_named_threat_model_from_the_stored_records() {
    // The rows differ along how many jobs the listed threat model holds, beside a
    // neighbouring threat model of the same space and a threat model of another space, each
    // of which always holds two jobs of its own.
    for held in [0_usize, 1, 2, 5] {
        let case = format!("{held} jobs held");
        let router = emulator();
        let listed_space = create_agent_space(&router, "listed-space", &case).await;
        let other_space = create_agent_space(&router, "other-space", &case).await;
        let listed_model = create_threat_model(&router, &listed_space, "listed", &case).await;
        let sibling_model = create_threat_model(&router, &listed_space, "sibling", &case).await;
        let far_model = create_threat_model(&router, &other_space, "far", &case).await;

        let mut started = Vec::new();
        for _ in 0..held {
            started.push(start_job(&router, &listed_space, &listed_model, &case).await);
        }
        let mut elsewhere = Vec::new();
        for _ in 0..2 {
            elsewhere.push(start_job(&router, &listed_space, &sibling_model, &case).await);
            elsewhere.push(start_job(&router, &other_space, &far_model, &case).await);
        }

        let summaries = walk(&router, &listed_space, &listed_model, None, &case).await;
        let reported: Vec<String> = summaries
            .iter()
            .map(|summary| summary.threat_model_job_id.clone())
            .collect();
        assert_eq!(
            reported.iter().collect::<BTreeSet<_>>(),
            started.iter().collect::<BTreeSet<_>>(),
            "case {case:?}: expected the listing to report exactly the jobs the threat model \
             holds, got {reported:?}"
        );
        for id in &elsewhere {
            assert!(
                !reported.contains(id),
                "case {case:?}: the listing reported {id:?}, a job of another threat model: \
                 {reported:?}"
            );
        }

        // Every summary is the stored record, narrowed: the batch read of that job reports
        // the same seven values.
        for job_id in &started {
            let record = read_job(&router, &listed_space, job_id, &case).await;
            let expected = Summary {
                threat_model_job_id: text(&record, "threatModelJobId", &case),
                threat_model_id: text(&record, "threatModelId", &case),
                agent_space_id: text(&record, "agentSpaceId", &case),
                title: text(&record, "title", &case),
                status: text(&record, "status", &case),
                created_at: text(&record, "createdAt", &case),
                updated_at: text(&record, "updatedAt", &case),
            };
            let actual = summaries
                .iter()
                .find(|summary| summary.threat_model_job_id == *job_id)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the listing reported no summary for {job_id:?}")
                });
            assert_eq!(
                *actual, expected,
                "case {case:?}: expected the summary of {job_id:?} to be the stored record, got \
                 {actual:?}"
            );
            assert_eq!(
                actual.threat_model_id, listed_model,
                "case {case:?}: expected the summary to name the threat model it runs, got \
                 {actual:?}"
            );
            assert_eq!(
                actual.agent_space_id, listed_space,
                "case {case:?}: expected the summary to name the space that holds it, got \
                 {actual:?}"
            );
        }
    }
}

/// RULE: a page holds at most `maxResults` summaries and `nextToken` resumes exactly where
/// the page ended, so paging any way reaches every job of the threat model exactly once, in
/// one order, and no listing changes what a later caller sees.
#[tokio::test]
async fn paging_reaches_every_job_of_the_threat_model_exactly_once() {
    let case = "paging";
    let router = emulator();
    let space = create_agent_space(&router, "paged-space", case).await;
    let model = create_threat_model(&router, &space, "paged", case).await;
    let held = 4;
    for _ in 0..held {
        start_job(&router, &space, &model, case).await;
    }

    // One page per call, the exact count, past the count, absent, and past the service's own
    // ceiling (clamped rather than refused).
    let whole = walk(&router, &space, &model, None, case).await;
    assert_eq!(
        whole.len(),
        held,
        "case {case:?}: expected {held} summaries in all, got {}",
        whole.len()
    );
    for page_size in [
        Some(1),
        Some(2),
        Some(3),
        Some(held as i32),
        Some(held as i32 + 1),
        Some(MAX_PAGE_SIZE + 1),
        None,
    ] {
        let paged = walk(&router, &space, &model, page_size, case).await;
        let ids: Vec<&String> = paged
            .iter()
            .map(|summary| &summary.threat_model_job_id)
            .collect();
        let expected: Vec<&String> = whole
            .iter()
            .map(|summary| &summary.threat_model_job_id)
            .collect();
        assert_eq!(
            ids, expected,
            "case {case:?}: expected paging with maxResults {page_size:?} to report the same \
             jobs in the same order, got {ids:?}"
        );
    }

    // Listing is REPORTING: a page read and abandoned mid-cursor leaves the store reporting
    // exactly the jobs it did before, in the same order.
    let first = list_page(&router, &space, &model, Some(1), None).await;
    assert_eq!(
        first.status, 200,
        "case {case:?}: expected a first page, got {} with {}",
        first.status, first.body
    );
    assert!(
        member(&first.body, "nextToken").is_some(),
        "case {case:?}: expected a nextToken while {held} jobs remain, got {}",
        first.body
    );
    let after: Vec<String> = walk(&router, &space, &model, None, case)
        .await
        .iter()
        .map(|summary| summary.threat_model_job_id.clone())
        .collect();
    let before: Vec<String> = whole
        .iter()
        .map(|summary| summary.threat_model_job_id.clone())
        .collect();
    assert_eq!(
        after, before,
        "case {case:?}: expected the listing to be unchanged by reading it, got {after:?}"
    );
}

/// RULE: a listing tracks the store, so a job started appears in it and the status a summary
/// reports is the one the stored record carries — including the terminal status the clock
/// has made due, and the one a stop left behind.
#[tokio::test]
async fn a_listing_tracks_the_status_the_stored_job_carries() {
    let case = "status tracking";
    let router = emulator();
    let space = create_agent_space(&router, "status-space", case).await;
    let model = create_threat_model(&router, &space, "status", case).await;

    // A job that runs to the end of its own work, and one the caller stops: two different
    // terminal statuses the same listing has to report.
    let completing = start_job(&router, &space, &model, case).await;
    let stopping = start_job(&router, &space, &model, case).await;

    // Both are running the moment they are started, so the listing reports the transient
    // status before anything settles.
    let running = walk(&router, &space, &model, None, case).await;
    for summary in &running {
        assert_eq!(
            summary.status, JOB_STATUS_IN_PROGRESS,
            "case {case:?}: expected a job just started to be listed as running, got {summary:?}"
        );
    }

    ok(
        &router,
        "StopThreatModelJob",
        &json!({"agentSpaceId": space, "threatModelJobId": stopping}),
        case,
    )
    .await;

    // Each job reaches the outcome its own history owes it, and the listing reports what the
    // batch read of that job reports.
    for (job_id, status) in [
        (&completing, JOB_STATUS_COMPLETED),
        (&stopping, JOB_STATUS_STOPPED),
    ] {
        let listed =
            poll_listing_until_status(&router, &space, &model, job_id, status, case).await;
        let record = read_job(&router, &space, job_id, case).await;
        assert_eq!(
            member(&record, "status").as_deref(),
            Some(status),
            "case {case:?}: expected the stored job {job_id:?} to carry {status}, got {record}"
        );
        assert_eq!(
            listed.updated_at,
            text(&record, "updatedAt", case),
            "case {case:?}: expected the summary of {job_id:?} to report the stored record's \
             updatedAt, got {listed:?}"
        );
    }
}

/// RULE: a listing of an agent space or of a threat model the account does not hold is
/// refused with the service's own `ResourceNotFoundException` rather than answered with an
/// empty page, and a page request the service cannot act on is refused naming the member at
/// fault.
#[tokio::test]
async fn a_page_request_the_service_cannot_serve_is_refused() {
    let router = emulator();
    let space = create_agent_space(&router, "refusal-space", "setup").await;
    let other_space = create_agent_space(&router, "other-space", "setup").await;
    let model = create_threat_model(&router, &space, "refused", "setup").await;
    let sibling = create_threat_model(&router, &space, "refused-sibling", "setup").await;
    let far_model = create_threat_model(&router, &other_space, "refused-far", "setup").await;
    for _ in 0..2 {
        start_job(&router, &space, &model, "setup").await;
        start_job(&router, &space, &sibling, "setup").await;
        start_job(&router, &other_space, &far_model, "setup").await;
    }

    // A cursor this listing minted FOR ANOTHER threat model of the same space, and one it
    // minted for a threat model of ANOTHER space: resume points in walks whose jobs are not
    // in this one.
    let sibling_token = member(
        &list_page(&router, &space, &sibling, Some(1), None).await.body,
        "nextToken",
    )
    .expect("a one-job page of a threat model holding two jobs carries a cursor");
    let far_token = member(
        &list_page(&router, &other_space, &far_model, Some(1), None)
            .await
            .body,
        "nextToken",
    )
    .expect("a one-job page of a threat model holding two jobs carries a cursor");

    // A cursor ANOTHER listing of this service minted: `ListThreatModels` pages the threat
    // models themselves, a key space of its own.
    let models_page = ok(
        &router,
        "ListThreatModels",
        &json!({"agentSpaceId": space, "maxResults": 1}),
        "setup",
    )
    .await;
    let threat_model_token = member(&models_page, "nextToken")
        .expect("ListThreatModels pages two threat models one at a time");

    // Each row: the request, and the error code and the member path (when the refusal names
    // one) the service answers it with.
    let rows: Vec<(String, Value, &str, Option<&str>)> = vec![
        (
            "an agentSpaceId that resolves to no agent space".to_string(),
            json!({
                "agentSpaceId": "as-00000000-0000-4000-8000-000000000000",
                "threatModelId": model,
            }),
            "ResourceNotFoundException",
            None,
        ),
        (
            "a threatModelId that resolves to no threat model".to_string(),
            json!({
                "agentSpaceId": space,
                "threatModelId": "tm-00000000-0000-4000-8000-000000000000",
            }),
            "ResourceNotFoundException",
            None,
        ),
        (
            "a threat model of another agent space".to_string(),
            json!({"agentSpaceId": space, "threatModelId": far_model}),
            "ResourceNotFoundException",
            None,
        ),
        (
            "an empty agentSpaceId".to_string(),
            json!({"agentSpaceId": "", "threatModelId": model}),
            "ValidationException",
            Some("agentSpaceId"),
        ),
        (
            "an empty threatModelId".to_string(),
            json!({"agentSpaceId": space, "threatModelId": ""}),
            "ValidationException",
            Some("threatModelId"),
        ),
        (
            "a zero maxResults".to_string(),
            json!({"agentSpaceId": space, "threatModelId": model, "maxResults": 0}),
            "ValidationException",
            Some("maxResults"),
        ),
        (
            "a negative maxResults".to_string(),
            json!({"agentSpaceId": space, "threatModelId": model, "maxResults": -1}),
            "ValidationException",
            Some("maxResults"),
        ),
        (
            "a nextToken nothing minted".to_string(),
            json!({"agentSpaceId": space, "threatModelId": model, "nextToken": "not-a-cursor"}),
            "ValidationException",
            Some("nextToken"),
        ),
        (
            "an empty nextToken".to_string(),
            json!({"agentSpaceId": space, "threatModelId": model, "nextToken": ""}),
            "ValidationException",
            Some("nextToken"),
        ),
        (
            "a nextToken another listing of this service minted".to_string(),
            json!({
                "agentSpaceId": space,
                "threatModelId": model,
                "nextToken": threat_model_token,
            }),
            "ValidationException",
            Some("nextToken"),
        ),
        (
            "a nextToken this listing minted for another threat model".to_string(),
            json!({"agentSpaceId": space, "threatModelId": model, "nextToken": sibling_token}),
            "ValidationException",
            Some("nextToken"),
        ),
        (
            "a nextToken this listing minted for another agent space".to_string(),
            json!({"agentSpaceId": space, "threatModelId": model, "nextToken": far_token}),
            "ValidationException",
            Some("nextToken"),
        ),
    ];

    for (case, request, error_code, path) in rows {
        let answer = call(&router, "ListThreatModelJobs", &request).await;
        let expected_status = if error_code == "ResourceNotFoundException" {
            404
        } else {
            400
        };
        assert_eq!(
            answer.status, expected_status,
            "case {case:?}: expected {error_code} to answer {expected_status}, got {} ({}) with \
             {}",
            answer.status, answer.error_code, answer.body
        );
        assert_eq!(
            answer.error_code, error_code,
            "case {case:?}: expected the {error_code} shape, got {} with {}",
            answer.error_code, answer.body
        );
        assert!(
            answer.body.get("threatModelJobSummaries").is_none(),
            "case {case:?}: a refusal reported summaries: {}",
            answer.body
        );
        match path {
            // A member refusal names the member it is about, so a client can point at it.
            Some(path) => {
                let fields = array(&answer.body, "fieldList", &case);
                let named: Vec<String> = fields
                    .iter()
                    .filter_map(|field| member(field, "path"))
                    .collect();
                assert_eq!(
                    named,
                    vec![path.to_string()],
                    "case {case:?}: expected the refusal to name {path:?}, got {}",
                    answer.body
                );
            }
            // The sentence a refusal states is the service's own for the class of resource
            // it could not resolve, shared by every operation that resolves one.
            None => {
                let expected = if request
                    .get("agentSpaceId")
                    .and_then(Value::as_str)
                    .is_some_and(|id| id == space)
                {
                    THREAT_MODEL_NOT_FOUND
                } else {
                    AGENT_SPACE_NOT_FOUND
                };
                assert_eq!(
                    member(&answer.body, "message").as_deref(),
                    Some(expected),
                    "case {case:?}: expected the service's sentence for the resource it cannot \
                     resolve, got {}",
                    answer.body
                );
            }
        }
    }
}
