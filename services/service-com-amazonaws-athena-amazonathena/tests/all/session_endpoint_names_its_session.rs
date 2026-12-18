// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ADDRESS half of the connection grant `GetSessionEndpoint` hands
//! out: "Gets a connection endpoint and authentication token for a given session Id", whose
//! `$EndpointUrl` is "The endpoint for connecting to the session".
//!
//! THE RULE UNDER TEST: the endpoint a session is handed is composed from that SESSION's own
//! identifier and the address this emulator answers on — `https://<emulator endpoint>` then the
//! path of that session's connection, `/sessions/<SessionId>/connect` — so the value identifies
//! the session it was asked about and is dialable as it stands: two sessions of one workgroup
//! are never handed the same address, a client can recover the session from the address it was
//! given and check it against the session it asked about, and the address is served for that
//! session alone — an open of one session's endpoint presenting another session's grant opens
//! nothing.
//!
//! The rows differ along what the rule generalises over: the Region the call was made in and how
//! many sessions of the same workgroup are asked about at once.
//!
//! Nothing here waits for a fixed span: a session that has to be up is waited on by POLLING for
//! the state it reports, under a deadline far above the span that transition is due after.

use std::collections::BTreeSet;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    APACHE_SPARK_ENGINE_VERSION, SESSION_STATE_IDLE, AUTH_TOKEN_QUERY_FIELD,
};
use smithy_server_runtime::{MultiServiceRouter, UNSERVED_URL_BASE};

use crate::harness::{call_in, engine_and_router, open_endpoint};

/// How long a poll for a transition the clock owes keeps looking, and how long it waits between
/// looks. The deadline is far above the span a session's resources are due after, so the
/// CONDITION is what is waited on rather than a span of the host's own speed.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// See [`POLL_INTERVAL`].
const POLL_LOOKS: u32 = 1_200;

/// One row: the Region the whole row is called in, the workgroup its sessions run in and how
/// many sessions it starts there.
struct Row {
    case: &'static str,
    region: &'static str,
    work_group: &'static str,
    sessions: usize,
}

/// RULE: the endpoint one session is handed names THAT session — the session's own id is a
/// component of the address, on the endpoint this emulator answers on — so no two sessions share
/// one address, and the address serves that session's connection and no other's.
#[tokio::test]
async fn the_endpoint_a_session_is_handed_names_that_session() {
    let (_engine, router) = engine_and_router();

    // The rows span the Region the call was made in and the number of sessions asked about:
    // every session of every row is handed an endpoint of its own.
    let rows = [
        Row {
            case: "two sessions of one workgroup, in the Region the endpoint is published for",
            region: "us-west-2",
            work_group: "spark-endpoints-west",
            sessions: 2,
        },
        Row {
            case: "another Region",
            region: "eu-west-2",
            work_group: "spark-endpoints-london",
            sessions: 1,
        },
        Row {
            case: "a third Region, three sessions at once",
            region: "ap-southeast-2",
            work_group: "spark-endpoints-sydney",
            sessions: 3,
        },
    ];

    for Row {
        case,
        region,
        work_group,
        sessions,
    } in rows
    {
        given_spark_work_group(&router, region, work_group).await;

        // Started together, so the span their resources are due after overlaps rather than
        // adding up, and then polled for the state each one reports.
        let mut started: Vec<String> = Vec::new();
        for _ in 0..sessions {
            started.push(given_session(&router, region, work_group).await);
        }
        for session_id in &started {
            settled_in(&router, region, session_id, SESSION_STATE_IDLE).await;
        }

        let mut granted: Vec<(String, String)> = Vec::new();
        for session_id in &started {
            let (status, served) = endpoint_of(&router, region, session_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the connection must be served for {session_id}, got {status} \
                 with {served:?}"
            );
            // The composed form, written out here: the address this emulator answers on and the
            // path of this session's own connection.
            let expected = format!("{UNSERVED_URL_BASE}/sessions/{session_id}/connect");
            let endpoint_url = served["EndpointUrl"].as_str().unwrap_or_default();
            assert_eq!(
                endpoint_url, expected,
                "case {case:?}: expected the endpoint {expected}, got {endpoint_url}"
            );
            let auth_token = served["AuthToken"].as_str().unwrap_or_default().to_string();
            assert!(
                !auth_token.is_empty(),
                "case {case:?}: expected a grant token beside the address, got {served:?}"
            );
            granted.push((endpoint_url.to_string(), auth_token));
        }

        // One endpoint per session: a client that keys a connection per endpoint keeps the
        // sessions apart rather than collapsing them onto one target.
        let distinct: BTreeSet<&String> = granted.iter().map(|(url, _)| url).collect();
        assert_eq!(
            distinct.len(),
            started.len(),
            "case {case:?}: expected one endpoint per session, got {granted:?}"
        );

        // Served as handed out: opened with its own grant, each endpoint answers the session it
        // belongs to.
        for (session_id, (endpoint_url, auth_token)) in started.iter().zip(&granted) {
            let opened =
                open_endpoint(&router, endpoint_url, AUTH_TOKEN_QUERY_FIELD, auth_token).await;
            let body = String::from_utf8_lossy(&opened.body).to_string();
            assert_eq!(
                opened.status, 200,
                "case {case:?}: the endpoint handed out for {session_id} must be served, got {} \
                 with {body}",
                opened.status
            );
            let connection: Value = ::serde_json::from_slice(&opened.body).unwrap_or_else(|error| {
                panic!("case {case:?}: expected a JSON connection, got {error} in {body}")
            });
            assert_eq!(
                connection["sessionId"].as_str(),
                Some(session_id.as_str()),
                "case {case:?}: the endpoint must answer the session it names, got {connection:?}"
            );
        }

        // The address and the grant have to AGREE: one session's endpoint opened with another
        // session's grant opens nothing, which is what lets a client trust that the endpoint it
        // was handed belongs to the session it asked about.
        for (at, (endpoint_url, _)) in granted.iter().enumerate() {
            for (holder, (_, auth_token)) in granted.iter().enumerate() {
                if holder == at {
                    continue;
                }
                let refused =
                    open_endpoint(&router, endpoint_url, AUTH_TOKEN_QUERY_FIELD, auth_token).await;
                let refused_body = String::from_utf8_lossy(&refused.body).to_string();
                assert!(
                    refused.status != 200 && !refused_body.contains(&started[holder]),
                    "case {case:?}: the endpoint of {} must serve nothing to the grant of {}, \
                     got {} with {refused_body}",
                    started[at],
                    started[holder],
                    refused.status
                );
            }
        }
    }
}

/// Create the Spark enabled workgroup `work_group` in `region`.
async fn given_spark_work_group(router: &MultiServiceRouter, region: &str, work_group: &str) {
    let (status, created) = call_in(
        router,
        region,
        "CreateWorkGroup",
        &json!({
            "Name": work_group,
            "Configuration": {
                "EngineVersion": { "SelectedEngineVersion": APACHE_SPARK_ENGINE_VERSION },
                "ExecutionRole": "arn:aws:iam::000000000000:role/AthenaSparkExecution",
                "ResultConfiguration": { "OutputLocation": "s3://athena-results/sessions/" }
            }
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the Spark workgroup {work_group} must be created, got {status} with {created:?}"
    );
}

/// Start one session in `work_group` and hand back its `SessionId`.
async fn given_session(router: &MultiServiceRouter, region: &str, work_group: &str) -> String {
    let (status, started) = call_in(
        router,
        region,
        "StartSession",
        &json!({
            "WorkGroup": work_group,
            "EngineConfiguration": {
                "CoordinatorDpuSize": 1,
                "MaxConcurrentDpus": 4,
                "DefaultExecutorDpuSize": 1
            }
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "StartSession must be accepted, got {status} with {started:?}"
    );
    started["SessionId"]
        .as_str()
        .unwrap_or_else(|| panic!("StartSession must answer with a SessionId, got {started:?}"))
        .to_string()
}

/// One `GetSessionEndpoint` call for `session_id`, made in `region`.
async fn endpoint_of(
    router: &MultiServiceRouter,
    region: &str,
    session_id: &str,
) -> (u16, Value) {
    call_in(
        router,
        region,
        "GetSessionEndpoint",
        &json!({ "SessionId": session_id }),
    )
    .await
}

/// Poll until the session `session_id` reports `wanted`.
async fn settled_in(
    router: &MultiServiceRouter,
    region: &str,
    session_id: &str,
    wanted: &str,
) {
    for _ in 0..POLL_LOOKS {
        let (status, body) = call_in(
            router,
            region,
            "GetSessionStatus",
            &json!({ "SessionId": session_id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "GetSessionStatus({session_id}) must answer 200 while polling, got {status} with \
             {body:?}"
        );
        if body["Status"]["State"].as_str() == Some(wanted) {
            return;
        }
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("the session {session_id} never reached {wanted}");
}
