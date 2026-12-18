// SPDX-License-Identifier: CC0-1.0

//! WHERE a disabled default `execute-api` endpoint refuses: ahead of the route's integration,
//! so the BACKEND behind that route records no run for a refused request.
//!
//! `disabled_execute_api_endpoint_backend.rs` asserts what the CALLER reads — the `404`
//! `{"message":"Not Found"}` on the disabled api's own address while a twin api over the same
//! function keeps answering that function's `200`. What a client cannot tell from the answer
//! alone is whether the function RAN and its response was thrown away: a gateway that invoked
//! the backend and then refused the caller is indistinguishable, on the wire, from one that
//! refused first. That is the half this file adds, read from the one place the run itself is
//! recorded — the function's own log group.
//!
//! The rule these cases assert:
//!
//! > While an api has `DisableExecuteApiEndpoint` set, its default endpoint refuses every
//! > request to it BEFORE the route's integration is reached — "to require that clients use a
//! > custom domain name to invoke your API, disable the default endpoint"
//! > (`Api$DisableExecuteApiEndpoint`) — so the function behind the route records no run for a
//! > refused request, while a twin api over the SAME function records one for every request it
//! > serves in the same instant. Clearing the member makes that address serve the function
//! > again, and that invocation IS recorded.
//!
//! What makes "no run was recorded" an observation rather than a wait: each round sends the
//! twin's request AFTER the refused one, and the twin's run is the ordering barrier — once the
//! line the twin's invocation logs is in the group, an invocation the gateway had made for the
//! refused request before it would be there too. So nothing here waits a fixed time for an
//! absence; it waits for a CONDITION (the later run's line) and then reads the group.
//!
//! The rows span what the rule generalises over: the form of the value each request is told
//! apart by (a dashed identifier, a long hex run, one carrying upper case, and a short digit
//! run) and the ORDER the two apis are addressed in within a round, since the claim is that the
//! refusal reaches no backend whatever else is in flight beside it.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::http_api_access_logging::{delivered_to, emulator};
use crate::http_api_backend_dispatch::{control, given_api, given_function, lambda_integration};
use crate::websocket_handshake_data_plane::{message, send, Answer};

/// The function both apis front, and the log group AWS Lambda holds its runs' output in
/// (`/aws/lambda/{function-name}`).
const FUNCTION: &str = "disabled-endpoint-unreached-backend";
const LOG_GROUP: &str = "/aws/lambda/disabled-endpoint-unreached-backend";

/// The field each request carries the value its run is told apart by, and the prefix the
/// handler logs it under.
const RUN_FIELD: &str = "x-run-id";
const LOGGED_PREFIX: &str = "RUN=";

/// The handler: it logs the value the request carried and answers the marker, so a `200`
/// carrying that marker is the function's own answer and the logged line is the record of the
/// run that produced it.
const LOGS_THE_RUN: &str = "def lambda_handler(event, context):\n\
     \x20   headers = event.get('headers') or {}\n\
     \x20   print('RUN=' + str(headers.get('x-run-id', '')))\n\
     \x20   return {'statusCode': 200,\n\
     \x20           'headers': {'content-type': 'text/plain'},\n\
     \x20           'body': 'served-by-the-backend'}\n";

/// The body that handler answers with.
const MARKER: &str = "served-by-the-backend";

/// The status an answer carrying the function's own body has.
const SERVED: u16 = 200;

/// The gateway's own answer for a request its endpoint has nothing for, which is every request
/// to an api that turned its default endpoint off.
const NOT_FOUND: u16 = 404;
const NOT_FOUND_MESSAGE: &str = "Not Found";

/// The statuses the gateway answers while the backend's runtime is still starting, which a step
/// waiting for the function's own answer looks past ([`served_eventually`]).
const INTEGRATION_FAULT: u16 = 500;
const TIMED_OUT: u16 = 503;

/// The route both apis carry, and the path a client reaches it at on the stage that serves the
/// api's root.
const ROUTE_KEY: &str = "GET /hit";
const ROUTE_PATH: &str = "/hit";

/// How long a step looks for a condition it waits on — a run's line reaching the group, the
/// function's own answer arriving — and how often. Generous on purpose: nothing here asserts on
/// elapsed time, and every wait ends as soon as the condition holds.
const WAIT_FOR: Duration = Duration::from_secs(120);
const LOOK_INTERVAL: Duration = Duration::from_millis(50);

/// One round: the values the refused and the served request of that round are told apart by,
/// and whether the twin is addressed before or after the disabled api.
struct Round {
    case: &'static str,
    /// The value the request to the DISABLED api carries, which no run may ever log.
    refused: &'static str,
    /// The value the request to the TWIN carries, whose run is the round's ordering barrier.
    served: &'static str,
    /// Whether the twin is addressed FIRST, so the barrier of the previous round is what the
    /// absence is read against.
    twin_first: bool,
}

const ROUNDS: &[Round] = &[
    Round {
        case: "a dashed identifier, the disabled api addressed first",
        refused: "refused-6f1c2a44-0e5b-4d7a-9c31-2b8e5a0d4417",
        served: "served-6f1c2a44-0e5b-4d7a-9c31-2b8e5a0d4418",
        twin_first: false,
    },
    Round {
        case: "a long hex run, the twin addressed first",
        refused: "9f2d41b7c6a80e5d3f1a7b9c2e4d6081a3c5e7f9",
        served: "1a3c5e7f92b4d6081f9c2e4d6a80e5d39f2d41b7",
        twin_first: true,
    },
    Round {
        case: "a value carrying upper case, the disabled api addressed first",
        refused: "Refused-RUN-A",
        served: "Served-RUN-A",
        twin_first: false,
    },
    Round {
        case: "a short digit run, the twin addressed first",
        refused: "4071",
        served: "4072",
        twin_first: true,
    },
];

/// One api of the pair: its id, and the host and path a client of it addresses — the address it
/// published, taken as given.
struct Addressed {
    api_id: String,
    host: String,
}

/// Stand up one api over `function`: one `AWS_PROXY` route on the `$default` stage, which "is
/// the stage that serves an api's root" and so is reached with no stage segment at all.
async fn given_one(emulator: &MultiServiceRouter, case: &str, function: &str) -> Addressed {
    let (api_id, host) = given_api(
        emulator,
        case,
        lambda_integration(function, "2.0"),
        ROUTE_KEY,
        json!({ "stageName": "$default", "autoDeploy": true }),
    )
    .await;
    Addressed { api_id, host }
}

/// Set `DisableExecuteApiEndpoint` on the api and read the member back off the answer, so each
/// step starts from a value the control plane reports.
async fn set_disabled(emulator: &MultiServiceRouter, case: &str, api_id: &str, disabled: bool) {
    let (status, updated) = control(
        emulator,
        "PATCH",
        &format!("/v2/apis/{api_id}"),
        Some(json!({ "disableExecuteApiEndpoint": disabled })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: UpdateApi answered {status} {updated}"
    );
    assert_eq!(
        updated
            .get("disableExecuteApiEndpoint")
            .and_then(Value::as_bool),
        Some(disabled),
        "case {case:?}: UpdateApi must report the member it was given, got {updated}"
    );
    let (status, fetched) = control(emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetApi answered {status} {fetched}"
    );
    assert_eq!(
        fetched
            .get("disableExecuteApiEndpoint")
            .and_then(Value::as_bool),
        Some(disabled),
        "case {case:?}: GetApi must report disableExecuteApiEndpoint={disabled}, got {fetched}"
    );
}

/// One request to `at`, carrying the value its run would be told apart by and no credential.
async fn requested(emulator: &MultiServiceRouter, at: &Addressed, run_id: &str) -> Answer {
    send(
        emulator,
        &at.host,
        "GET",
        ROUTE_PATH,
        &[(RUN_FIELD, run_id)],
    )
    .await
}

/// The route's answer once the backend produced one: looked at again while the gateway is still
/// answering for a runtime that had not started, and never past the deadline.
async fn served_eventually(emulator: &MultiServiceRouter, at: &Addressed, run_id: &str) -> Answer {
    let deadline = Instant::now() + WAIT_FOR;
    loop {
        let answer = requested(emulator, at, run_id).await;
        let starting = answer.status == INTEGRATION_FAULT || answer.status == TIMED_OUT;
        if !starting || Instant::now() >= deadline {
            return answer;
        }
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// Every line the function's own log group holds, or none at all when the account holds no such
/// group — which is what "no run of this function was ever recorded" looks like to a client.
async fn runs(emulator: &MultiServiceRouter) -> Vec<String> {
    delivered_to(emulator, LOG_GROUP).await.unwrap_or_default()
}

/// Whether the group holds the line a run of `run_id` logs.
async fn recorded(emulator: &MultiServiceRouter, run_id: &str) -> bool {
    let line = format!("{LOGGED_PREFIX}{run_id}");
    runs(emulator).await.iter().any(|held| held.contains(&line))
}

/// Wait until the group holds the line the run of `run_id` logs — the condition a served request
/// owes, and the ordering barrier an absence is read against.
async fn recorded_eventually(emulator: &MultiServiceRouter, case: &str, run_id: &str) {
    let deadline = Instant::now() + WAIT_FOR;
    while Instant::now() < deadline {
        if recorded(emulator, run_id).await {
            return;
        }
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
    let held = runs(emulator).await;
    panic!(
        "case {case:?}: a served request's invocation must be recorded, so {LOG_GROUP:?} must \
         come to hold the line the run of {run_id:?} logs; it holds {held:?}"
    );
}

/// Assert the backend's own answer reached the client.
fn assert_served(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, SERVED,
        "case {case:?}: expected the backend's own {SERVED}, got {}",
        answer.summary()
    );
    assert_eq!(
        answer.text, MARKER,
        "case {case:?}: expected the backend's own body {MARKER:?}, got {}",
        answer.summary()
    );
}

/// Assert the endpoint refused the request itself, carrying nothing of the backend.
fn assert_refused(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, NOT_FOUND,
        "case {case:?}: expected {NOT_FOUND} on a disabled default endpoint, got {}",
        answer.summary()
    );
    assert_eq!(
        message(answer),
        NOT_FOUND_MESSAGE,
        "case {case:?}: expected the {NOT_FOUND_MESSAGE:?} body, got {}",
        answer.summary()
    );
    assert!(
        !answer.text.contains(MARKER),
        "case {case:?}: a refusal carries nothing of the backend behind the route, got {}",
        answer.summary()
    );
}

/// RULE: a disabled default endpoint refuses ahead of the integration, so the backend records no
/// run for a refused request while a twin api over the same backend records one for every
/// request it serves — and clearing the member puts both the answer and the run back.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_request_never_reaches_the_backend_a_twin_api_keeps_running() {
    let (emulator, engine) = emulator();
    let setup = "an AWS_PROXY route two apis share";
    let function = given_function(&emulator, &engine, setup, FUNCTION, LOGS_THE_RUN).await;
    let target = given_one(&emulator, setup, &function).await;
    let twin = given_one(&emulator, setup, &function).await;

    // The positive control: both apis are served by the route's own function, and each of those
    // runs is recorded under the value its request carried.
    for (which, at, run_id) in [
        ("the target", &target, "control-target"),
        ("the twin", &twin, "control-twin"),
    ] {
        let case = format!("{setup} [{which}, the endpoint enabled]");
        assert_served(&case, &served_eventually(&emulator, at, run_id).await);
        recorded_eventually(&emulator, &case, run_id).await;
    }

    // The target turns its default endpoint off. Its own address then serves nothing of it,
    // while the twin over the same function answers in the same instant — and the refusal
    // reaches no run of the backend, whichever order the two are addressed in.
    set_disabled(&emulator, setup, &target.api_id, true).await;
    for round in ROUNDS {
        let case = round.case;
        if round.twin_first {
            assert_served(case, &requested(&emulator, &twin, round.served).await);
            assert_refused(case, &requested(&emulator, &target, round.refused).await);
        } else {
            assert_refused(case, &requested(&emulator, &target, round.refused).await);
            assert_served(case, &requested(&emulator, &twin, round.served).await);
        }
        // The twin's run is the barrier: once its line is in the group, a run the gateway had
        // made for the refused request would be in it too.
        recorded_eventually(&emulator, case, round.served).await;
        assert!(
            !recorded(&emulator, round.refused).await,
            "case {case:?}: the endpoint refuses ahead of the integration, so no run of \
             {refused:?} may ever be recorded in {LOG_GROUP:?}; it holds {held:?}",
            refused = round.refused,
            held = runs(&emulator).await
        );
    }

    // And clearing the member restores the backend's answer on the SAME address, with no
    // redeployment and nothing else changed — and that invocation IS recorded.
    set_disabled(&emulator, setup, &target.api_id, false).await;
    let case = format!("{setup} [the target, endpoint restored]");
    assert_served(
        &case,
        &served_eventually(&emulator, &target, "restored-target").await,
    );
    recorded_eventually(&emulator, &case, "restored-target").await;

    // Nothing the refused rounds sent is in the group at the end either: the absence is the
    // whole window, not one read of it.
    for round in ROUNDS {
        assert!(
            !recorded(&emulator, round.refused).await,
            "case {case:?}: no refused request's run may be recorded once the endpoint serves \
             again, yet {LOG_GROUP:?} holds the line of {refused:?}: {held:?}",
            case = round.case,
            refused = round.refused,
            held = runs(&emulator).await
        );
    }
}
