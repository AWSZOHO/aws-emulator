// SPDX-License-Identifier: CC0-1.0

//! The ID SPACES this service mints resource ids from, end to end over HTTP.
//!
//! Every case goes through the real router (restJson1, SigV4 signing name
//! `emr-serverless`), so each id is the one an SDK client is handed.
//!
//! The rule under test: each resource kind of this API is identified from its OWN id
//! space, so an id the service issues for one kind is never an id it issues for another
//! and never one it issues twice for the same kind — a bare id a client keys a map, a log
//! index or a request by names one resource, of one kind. The rows span the three kinds
//! this service mints (application, job run, interactive session), several resources of
//! each, and resources spread over two applications, because the rule generalises over
//! exactly that: the kind the id belongs to and the resource it names, not the order the
//! calls came in.
//!
//! Every minted id is also asserted against the model's own form, and a request that
//! carries an id of the WRONG kind is asserted to resolve to nothing rather than to the
//! resource that happens to carry the same number.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::application_lifecycle::{
    call, cancel_job_run, create_application, emulator, get_application, get_job_run,
    matches_resource_id, start_application, Answer, EXECUTION_ROLE,
};

/// How long a row waits for a status it polls for before it gives up. Generous: every
/// status this suite waits for is owed within one clock-owed transition span, so this
/// budget is only ever spent on a host that has stopped making progress.
const BUDGET: Duration = Duration::from_secs(30);

/// How often a row looks again while it waits for a status.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The release the applications here run: `StartSession` is "supported for EMR release
/// 7.13.0 and later", so one application body serves a job run and a session alike.
const SESSION_RELEASE: &str = "emr-7.13.0";

/// The one width every id this service mints carries, written out here rather than read
/// from the crate, so a wrong width in `src/` cannot make this suite pass. Source: the ids
/// `CreateApplication`, `StartJobRun` and `StartSession` answer with.
const ID_WIDTH: usize = 16;

/// What a `ResourceNotFoundException` says when the job-run id names no run of an existing
/// application. Source: the recorded refusal of a job-run read.
const JOB_RUN_NOT_FOUND: &str = "Job Run with given ID doesn't exist";

/// The same, for an application id that names no application.
const APPLICATION_NOT_FOUND: &str = "Application does not exist";

/// The `message` an answer carries, or the empty string when there is none.
fn message(answer: &Answer) -> &str {
    answer.body["message"].as_str().unwrap_or_default()
}

/// A `CreateApplication` body for an application that serves both a job run and an
/// interactive session and never stops itself.
fn create_body(token: &str) -> Value {
    json!({
        "clientToken": token,
        "releaseLabel": SESSION_RELEASE,
        "type": "SPARK",
        "autoStopConfiguration": { "enabled": false },
        "interactiveConfiguration": { "sessionEnabled": true },
    })
}

/// Poll `GetApplication` until the application reports `want`.
///
/// The wait is on the CONDITION, not on a span: it looks again every [`POLL_INTERVAL`]
/// until the status is there or the generous [`BUDGET`] passes.
async fn poll_until_state(
    router: &MultiServiceRouter,
    case: &str,
    application_id: &str,
    want: &str,
) {
    let deadline = Instant::now() + BUDGET;
    loop {
        let answer = get_application(router, application_id).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: GetApplication expected 200, got {} with {:?}",
            answer.status, answer.body
        );
        let state = answer
            .at("/application/state")
            .as_str()
            .unwrap_or_default()
            .to_string();
        if state == want {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the application must reach {want:?}, last saw {state:?}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Create an application, bring it to `STARTED`, and answer its id.
async fn started_application(router: &MultiServiceRouter, case: &str, token: &str) -> String {
    let created = create_application(router, create_body(token)).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateApplication expected 200, got {} with {:?}",
        created.status, created.body
    );
    let id = created
        .at("/applicationId")
        .as_str()
        .unwrap_or_default()
        .to_string();
    poll_until_state(router, case, &id, "CREATED").await;
    let started = start_application(router, &id).await;
    assert_eq!(
        started.status, 200,
        "case {case:?}: StartApplication expected 200, got {} with {:?}",
        started.status, started.body
    );
    poll_until_state(router, case, &id, "STARTED").await;
    id
}

/// Start one job run and answer its id.
async fn job_run(
    router: &MultiServiceRouter,
    case: &str,
    application_id: &str,
    token: &str,
) -> String {
    let answer = call(
        router,
        "POST",
        &format!("/applications/{application_id}/jobruns"),
        Some(json!({
            "clientToken": token,
            "executionRoleArn": EXECUTION_ROLE,
            "jobDriver": { "sparkSubmit": { "entryPoint": "s3://bucket/app.py" } },
        })),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: StartJobRun expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
        .at("/jobRunId")
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Start one interactive session and answer its id.
async fn session(
    router: &MultiServiceRouter,
    case: &str,
    application_id: &str,
    token: &str,
) -> String {
    let answer = call(
        router,
        "POST",
        &format!("/applications/{application_id}/sessions"),
        Some(json!({
            "clientToken": token,
            "executionRoleArn": EXECUTION_ROLE,
        })),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: StartSession expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
        .at("/sessionId")
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The ids one kind was minted, as a set, asserting that no two of them are the same.
fn distinct(kind: &str, ids: &[String]) -> BTreeSet<String> {
    let set: BTreeSet<String> = ids.iter().cloned().collect();
    assert_eq!(
        set.len(),
        ids.len(),
        "case {kind:?}: every id of one kind must name one resource, got {ids:?}"
    );
    set
}

/// Rule: an id this service mints names ONE resource of ONE kind — the kinds' id spaces
/// are disjoint, and no kind issues an id twice — and every minted id satisfies the form
/// the model gives it.
#[tokio::test]
async fn an_id_this_service_mints_names_one_resource_of_one_kind() {
    let case = "two applications, their job runs and their sessions";
    let router = emulator();

    // Two applications, so a child id is compared against an application that did not own
    // it as well as against the one that did.
    let owner = started_application(&router, case, "tok-owner").await;
    let other = started_application(&router, case, "tok-other").await;

    // Several children of each kind, under both applications: the first id each counter
    // hands out is the one that used to collide with an application id, and the later ones
    // are what show the spaces stay apart as the counters run on.
    let job_runs = vec![
        job_run(&router, case, &owner, "tok-run-a").await,
        job_run(&router, case, &owner, "tok-run-b").await,
        job_run(&router, case, &other, "tok-run-c").await,
    ];
    let sessions = vec![
        session(&router, case, &owner, "tok-session-a").await,
        session(&router, case, &owner, "tok-session-b").await,
        session(&router, case, &other, "tok-session-c").await,
    ];
    let applications = vec![owner.clone(), other.clone()];

    // Every id the model's own form admits: `ApplicationId` / `JobRunId` / `SessionId` are
    // `length 1..64`, `pattern ^[0-9a-z]+$`, and this service mints every one of them to
    // one width.
    for (kind, ids) in [
        ("application", &applications),
        ("job run", &job_runs),
        ("session", &sessions),
    ] {
        for id in ids {
            assert!(
                matches_resource_id(id),
                "case {kind:?}: the id {id:?} must satisfy the modelled id pattern"
            );
            assert_eq!(
                id.chars().count(),
                ID_WIDTH,
                "case {kind:?}: an id this service mints is {ID_WIDTH} characters, got {id:?}"
            );
        }
    }

    // No kind issues an id twice ...
    let application_ids = distinct("application", &applications);
    let job_run_ids = distinct("job run", &job_runs);
    let session_ids = distinct("session", &sessions);

    // ... and no two kinds issue the same id.
    for (left_kind, left, right_kind, right) in [
        ("application", &application_ids, "job run", &job_run_ids),
        ("application", &application_ids, "session", &session_ids),
        ("job run", &job_run_ids, "session", &session_ids),
    ] {
        let shared: Vec<&String> = left.intersection(right).collect();
        assert!(
            shared.is_empty(),
            "case {left_kind:?} against {right_kind:?}: the two kinds must share no id, got \
             {shared:?} in {left:?} and {right:?}"
        );
    }

    // What the disjoint spaces are FOR: an id of the wrong kind resolves to nothing rather
    // than to the resource that happens to carry the same number.
    let misdirected: Vec<(String, Answer, &str)> = vec![
        (
            "GetApplication with a job-run id".to_string(),
            get_application(&router, &job_runs[0]).await,
            APPLICATION_NOT_FOUND,
        ),
        (
            "GetApplication with a session id".to_string(),
            get_application(&router, &sessions[0]).await,
            APPLICATION_NOT_FOUND,
        ),
        (
            "GetJobRun with a session id".to_string(),
            get_job_run(&router, &owner, &sessions[0]).await,
            JOB_RUN_NOT_FOUND,
        ),
        (
            "GetJobRun with an application id".to_string(),
            get_job_run(&router, &owner, &other).await,
            JOB_RUN_NOT_FOUND,
        ),
        (
            // A run of one application is not a run of another, so the read under the
            // application that does not hold it answers the same not-found.
            "GetJobRun under the application that does not hold the run".to_string(),
            get_job_run(&router, &other, &job_runs[0]).await,
            JOB_RUN_NOT_FOUND,
        ),
        (
            "CancelJobRun under the application that does not hold the run".to_string(),
            cancel_job_run(&router, &other, &job_runs[0], "").await,
            JOB_RUN_NOT_FOUND,
        ),
    ];

    for (case, answer, expected) in misdirected {
        assert_eq!(
            answer.status, 404,
            "case {case:?}: expected 404, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {:?}",
            answer.body
        );
        assert_eq!(
            message(&answer),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            message(&answer)
        );
    }

    // And each child is still readable under the application that DOES hold it: the ids
    // above address real resources, so the refusals are about the kind and the owner and
    // not about an id that names nothing at all.
    for (index, id) in job_runs.iter().enumerate() {
        let holder = if index == 2 { &other } else { &owner };
        let read = get_job_run(&router, holder, id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetJobRun for {id:?} expected 200, got {} with {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.at("/jobRun/jobRunId").as_str(),
            Some(id.as_str()),
            "case {case:?}: GetJobRun must report the run asked for, got {:?}",
            read.at("/jobRun/jobRunId")
        );
    }
    for (index, id) in sessions.iter().enumerate() {
        let holder = if index == 2 { &other } else { &owner };
        let read = call(
            &router,
            "GET",
            &format!("/applications/{holder}/sessions/{id}"),
            None,
        )
        .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetSession for {id:?} expected 200, got {} with {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.at("/session/sessionId").as_str(),
            Some(id.as_str()),
            "case {case:?}: GetSession must report the session asked for, got {:?}",
            read.at("/session/sessionId")
        );
    }
}
