// SPDX-License-Identifier: CC0-1.0

//! What EMR Serverless answers a call its application's STATUS does not admit: the
//! submit gates (`StartJobRun`, `StartSession`) and the update gate
//! (`UpdateApplication`), end to end over HTTP.
//!
//! Every case goes through the real router (restJson1, SigV4 signing name
//! `emr-serverless`), so each one exercises routing, the handler's gate, the persisted
//! record and serialization — the same path an SDK client takes.
//!
//! Two rules are under test, each asserted over a TABLE rather than over one recorded
//! request:
//!
//! 1. A submit refused because the application it names is in a status that runs nothing
//!    at all states the WORK that could not be started and the STATUS the application is
//!    in — "<Work item> cannot be started as Application is in <status> state" — and
//!    nothing else: the application's id is no part of the sentence. The rows differ along
//!    the work submitted (a job run, an interactive session) and along how the application
//!    came to that status (a delete the clock has completed, a record standing on it).
//! 2. An update refused because the application's status does not admit one states the
//!    application the request asked for, the bracketed list of the statuses that WOULD
//!    admit it, and the status the application is currently in. The rows differ along that
//!    current status, over every value of `ApplicationState` outside the admitted set, and
//!    the admitted statuses are asserted in the same table so the sentence belongs to the
//!    gate and not to the operation.
//!
//! The sibling gate on `StartApplication` is pinned in `application_status_gates.rs` and
//! the auto-start gate — the OTHER refusal of a submit, for an application that is merely
//! not running — in `refusal_wording.rs`; neither is re-tabled here.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::application_lifecycle::{
    call, create_application, delete_application, emulator_with_engine, get_application, Answer,
    EXECUTION_ROLE,
};
use super::application_status_gates::park_on;

/// How long a row waits for a status it polls for before it gives up. Generous: every
/// status this suite waits for is owed within one clock-owed transition span, so this
/// budget is only ever spent on a host that has stopped making progress.
const BUDGET: Duration = Duration::from_secs(30);

/// How often a row looks again while it waits for a status.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The release the applications here run, and the interactive configuration they carry:
/// `StartSession` is "supported for EMR release 7.13.0 and later" and needs an application
/// with "interactive sessions enabled", so one application body serves both submits.
const SESSION_RELEASE: &str = "emr-7.13.0";

/// The statuses an update is admitted from, as a refused update's own sentence renders
/// them. Written out here rather than read from `crate::state`, so a wrong set in `src/`
/// cannot make this suite pass. Source: `UpdateApplication`'s documentation — "An
/// application has to be in a stopped or created state in order to be updated" — and the
/// recorded refusal, which lists exactly those two.
const UPDATABLE: [&str; 2] = ["CREATED", "STOPPED"];

/// The `message` an answer carries, or the empty string when there is none.
fn message(answer: &Answer) -> &str {
    answer.body["message"].as_str().unwrap_or_default()
}

/// Both renderings of an allowed-status pair: the service names the pair in either order,
/// so a row accepts either.
fn bracketed_orders(states: &[&str; 2]) -> Vec<String> {
    vec![
        format!("[{}, {}]", states[0], states[1]),
        format!("[{}, {}]", states[1], states[0]),
    ]
}

/// The statuses a sentence names between its brackets, as a set.
fn statuses_named_by(sentence: &str) -> BTreeSet<String> {
    sentence
        .split_once('[')
        .and_then(|(_, rest)| rest.split_once(']'))
        .map(|(list, _)| {
            list.split(',')
                .map(|status| status.trim().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// A `CreateApplication` body for an application that serves both a job run and an
/// interactive session and never stops itself, so a row's expectation is about the status
/// the row put the application in and nothing else.
fn create_body(token: &str) -> Value {
    json!({
        "clientToken": token,
        "releaseLabel": SESSION_RELEASE,
        "type": "SPARK",
        "autoStopConfiguration": { "enabled": false },
        "interactiveConfiguration": { "sessionEnabled": true },
    })
}

/// Create one application and answer its id.
async fn create(router: &MultiServiceRouter, case: &str, token: &str) -> String {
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
    assert!(
        !id.is_empty(),
        "case {case:?}: CreateApplication must answer an application id, got {:?}",
        created.body
    );
    id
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

/// The status a row reads off the application before it submits, so the sentence is judged
/// against the application's OWN status rather than against a status the row wrote out.
async fn reported_status(router: &MultiServiceRouter, case: &str, application_id: &str) -> String {
    let answer = get_application(router, application_id).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: GetApplication expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
        .at("/application/state")
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// One submission a status gate stops: the collection it is posted to, the body it
/// carries, the member its success would answer with, and the word the refusal names the
/// work by.
struct Submit {
    work: &'static str,
    collection: &'static str,
    body: fn(&str) -> Value,
    answered_member: &'static str,
    named_as: &'static str,
}

/// The two submits an application's status gates judge.
fn submits() -> [Submit; 2] {
    [
        Submit {
            work: "a job run",
            collection: "jobruns",
            body: |token| {
                json!({
                    "clientToken": token,
                    "executionRoleArn": EXECUTION_ROLE,
                    "jobDriver": { "sparkSubmit": { "entryPoint": "s3://bucket/app.py" } },
                })
            },
            answered_member: "/jobRunId",
            named_as: "Job run",
        },
        Submit {
            work: "an interactive session",
            collection: "sessions",
            body: |token| {
                json!({
                    "clientToken": token,
                    "executionRoleArn": EXECUTION_ROLE,
                })
            },
            answered_member: "/sessionId",
            named_as: "Session",
        },
    ]
}

/// Post one submission to `application_id`.
async fn submit(
    router: &MultiServiceRouter,
    submission: &Submit,
    application_id: &str,
    token: &str,
) -> Answer {
    call(
        router,
        "POST",
        &format!("/applications/{application_id}/{}", submission.collection),
        Some((submission.body)(token)),
    )
    .await
}

/// How many resources of this submission's kind the application holds, read back through
/// the listing of that collection.
async fn listed(router: &MultiServiceRouter, submission: &Submit, application_id: &str) -> usize {
    let answer = call(
        router,
        "GET",
        &format!("/applications/{application_id}/{}", submission.collection),
        None,
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {:?}: listing the collection expected 200, got {} with {:?}",
        submission.work, answer.status, answer.body
    );
    let pointer = match submission.collection {
        "jobruns" => "/jobRuns",
        _ => "/sessions",
    };
    answer
        .at(pointer)
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

/// Rule 1: a submit to an application whose status runs nothing at all is refused with the
/// sentence that states the work and that status, naming no application.
///
/// A decoy application is minted first, so the id under test is not the first id the store
/// hands out: an id inside a refusal sentence could then only have come from the request
/// that carried it.
#[tokio::test]
async fn a_submit_to_an_application_that_runs_nothing_states_the_work_and_the_status() {
    // How the application reached the status that runs nothing: the delete the clock has
    // completed, and a record standing on that status with nothing owed. The sentence is
    // the gate's, so it cannot depend on which of the two put the application there.
    for parked in [false, true] {
        for submission in submits() {
            let case = format!(
                "{} on an application {}",
                submission.work,
                if parked {
                    "standing on TERMINATED"
                } else {
                    "a delete has terminated"
                }
            );
            let (router, engine) = emulator_with_engine();
            let decoy = create(&router, &case, "tok-decoy").await;
            let application_id = create(&router, &case, "tok-subject").await;
            assert_ne!(
                decoy, application_id,
                "case {case:?}: two creates must mint two applications"
            );

            if parked {
                park_on(&engine, &application_id, "TERMINATED");
            } else {
                poll_until_state(&router, &case, &application_id, "CREATED").await;
                let deleted = delete_application(&router, &application_id).await;
                assert_eq!(
                    deleted.status, 200,
                    "case {case:?}: DeleteApplication expected 200, got {} with {:?}",
                    deleted.status, deleted.body
                );
                poll_until_state(&router, &case, &application_id, "TERMINATED").await;
            }

            // The status the sentence must name is the one the application itself reports.
            let status = reported_status(&router, &case, &application_id).await;
            let expected = format!(
                "{} cannot be started as Application is in {status} state",
                submission.named_as
            );

            let answer = submit(&router, &submission, &application_id, "tok-submit").await;
            assert_eq!(
                answer.status, 400,
                "case {case:?}: expected 400, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error_code(),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {:?}",
                answer.body
            );
            assert_eq!(
                message(&answer),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                message(&answer)
            );
            for (named, id) in [
                ("the application asked for", &application_id),
                ("the decoy", &decoy),
            ] {
                assert!(
                    !message(&answer).contains(id.as_str()),
                    "case {case:?}: the sentence must not name {named} ({id}), got {:?}",
                    message(&answer)
                );
            }
            // The refusal started nothing: the application holds no resource of the kind
            // the submit asked for, and the answer carries no id for one.
            assert_eq!(
                answer.at(submission.answered_member),
                Value::Null,
                "case {case:?}: a refused submit must answer no id, got {:?}",
                answer.at(submission.answered_member)
            );
            let held = listed(&router, &submission, &application_id).await;
            assert_eq!(
                held, 0,
                "case {case:?}: a refused submit must store nothing, got {held} stored"
            );
        }
    }
}

/// Rule 2: an update is admitted exactly from the statuses its refusal names, and from
/// every other settled status it is refused with the sentence that names the application,
/// those statuses and the status the application is in.
///
/// The rows walk every value of `ApplicationState`. `STARTED` is left to
/// `update_application_while_started.rs`: a running application admits the documented
/// subset of members and so answers the OTHER sentence, which that suite pins.
#[tokio::test]
async fn an_update_refused_on_its_status_names_the_application_the_statuses_and_the_status() {
    // (the settled status the gate finds the application on, whether an update is admitted
    // from it). Source: the `ApplicationState` enum (`CREATING`, `CREATED`, `STARTING`,
    // `STARTED`, `STOPPING`, `STOPPED`, `TERMINATED`) minus `STARTED`.
    for (settled_status, admitted) in [
        ("CREATING", false),
        ("CREATED", true),
        ("STARTING", false),
        ("STOPPING", false),
        ("STOPPED", true),
        ("TERMINATED", false),
    ] {
        let case = format!("an application standing on {settled_status}");
        let (router, engine) = emulator_with_engine();
        let decoy = create(&router, &case, "tok-decoy").await;
        let application_id = create(&router, &case, "tok-subject").await;
        park_on(&engine, &application_id, settled_status);

        let before = get_application(&router, &application_id).await;
        assert_eq!(
            before.at("/application/state"),
            json!(settled_status),
            "case {case:?}: the application must stand on that status before the update, got {:?}",
            before.at("/application/state")
        );

        let answer = call(
            &router,
            "PATCH",
            &format!("/applications/{application_id}"),
            Some(json!({
                "clientToken": "tok-update",
                "maximumCapacity": { "cpu": "8 vCPU", "memory": "32 GB" },
            })),
        )
        .await;

        if admitted {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: an admitted update expected 200, got {} with {:?}",
                answer.status, answer.body
            );
            // The admitted update is BACKED: the member it named is what a later read
            // reports.
            let after = get_application(&router, &application_id).await;
            assert_eq!(
                after.at("/application/maximumCapacity"),
                json!({ "cpu": "8 vCPU", "memory": "32 GB" }),
                "case {case:?}: the admitted update must apply the member it named, got {:?}",
                after.at("/application/maximumCapacity")
            );
            continue;
        }

        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {:?}",
            answer.body
        );
        let expected: Vec<String> = bracketed_orders(&UPDATABLE)
            .into_iter()
            .map(|statuses| {
                format!(
                    "Application {application_id} must be in one of the statuses to be \
                     updated: {statuses}. Current status: {settled_status}"
                )
            })
            .collect();
        assert!(
            expected.iter().any(|sentence| sentence == message(&answer)),
            "case {case:?}: expected one of {expected:?}, got {:?}",
            message(&answer)
        );
        assert_eq!(
            statuses_named_by(message(&answer)),
            UPDATABLE.iter().map(|s| s.to_string()).collect(),
            "case {case:?}: the sentence must name the statuses an update is admitted from, \
             got {:?}",
            message(&answer)
        );
        assert!(
            !message(&answer).contains(decoy.as_str()),
            "case {case:?}: the sentence must name the application the request asked for and \
             not another ({decoy}), got {:?}",
            message(&answer)
        );
        // A refused update is not a mutation: the member it named is as it was.
        let after = get_application(&router, &application_id).await;
        assert_eq!(
            after.at("/application/maximumCapacity"),
            before.at("/application/maximumCapacity"),
            "case {case:?}: a refused update must change nothing, got {:?} against {:?}",
            after.at("/application/maximumCapacity"),
            before.at("/application/maximumCapacity")
        );
    }
}
