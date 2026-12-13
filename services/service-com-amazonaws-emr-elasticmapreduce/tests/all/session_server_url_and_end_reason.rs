// SPDX-License-Identifier: CC0-1.0

//! The two members a Spark Connect session carries because of what HAPPENED to it, end to
//! end over the wire: the server URL a client dials it at, and the reason it left its
//! running state.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the harness
//! `tests/all/job_flow_lifecycle.rs` owns, and reads every session back through BOTH reads
//! of the session surface, `GetSession` and `ListSessions`, so these are evidence that one
//! record answers both.
//!
//! THE RULE: a session reports the consequences of its own life, not just its request.
//!
//! * `Session$ServerUrl` — "the Spark Connect server URL for the session. Use this URL with
//!   the `Credentials` returned by `GetSessionEndpoint` to connect directly to the session
//!   over VPC peering" (its Smithy doc) — is the address of the server a client of the
//!   session connects to: every read of a session reports it, at every point of that
//!   session's life, the end included. It is an address under the base this emulator is
//!   served at, naming the session — the one place this emulator reaches that session at, so
//!   it is what the endpoint read answers with too, and one session's is nobody else's.
//! * `Session$StateChangeReason` — "a human-readable message describing the most recent
//!   state change" — explains the END of a session: a caller asking for it, the session's
//!   own idle timeout firing (`tests/all/session_idle_timeout.rs` drives that one), or the
//!   cluster hosting it going away. A session that is still coming up or up and running
//!   explains nothing, and carries none.
//!
//! The rows span what the rule generalises over: the request a session was started with
//! (bare, named, fully configured), how far along the session was when it was read (coming
//! up, up and idle, ending, ended), and what ended it (a caller's request, with the session
//! started and with it still coming up; the end of its cluster).

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_emr_elasticmapreduce::state::SESSION_CLUSTER_TERMINATED_REASON;

use crate::cluster_sessions::{await_session_state, launch_request, ready_cluster};
use crate::job_flow_lifecycle::{at, await_cluster_state, Emr};
use crate::session_termination::{get_session, listed_sessions, start_session};

/// The `StateChangeReason` a session a caller terminated reports.
///
/// Recorded behavior for the text: fixed, with no variable part. Spelled out here rather
/// than imported from the crate because it is Amazon EMR's own wording for that class and
/// not a value this emulator chooses.
const USER_REQUESTED_TERMINATION: &str = "User requested termination";

/// The state a session that is up and running no work rests in.
const IDLE: &str = "IDLE";

/// The state a session that has ended reports.
const TERMINATED: &str = "TERMINATED";

/// The scheme the base this emulator is served at carries, which the address a session
/// reports is under.
const SERVED_SCHEME: &str = "https://";

/// The `Session` `ListSessions` reports for `session_id` under `cluster_id`.
async fn listed_session(emr: &Emr, cluster_id: &str, session_id: &str) -> Value {
    listed_sessions(emr, cluster_id, None)
        .await
        .into_iter()
        .find(|session| session["Id"].as_str() == Some(session_id))
        .unwrap_or_else(|| {
            panic!("ListSessions must report the session {session_id:?} of {cluster_id:?}")
        })
}

/// The `ServerUrl` a session reports, or `None` where it reports none.
fn server_url(session: &Value) -> Option<String> {
    at(session, &["ServerUrl"]).as_str().map(str::to_string)
}

/// Assert that `session` reports the address of the server a client of it connects to — under
/// the base this emulator is served at, naming the session — and answer that value.
///
/// The invariant holds at every point of a session's life, whichever read reported it: the
/// address is reported from the session's first read rather than from a state it reaches.
fn assert_server_url(case: &str, cluster_id: &str, session: &Value) -> String {
    let url = server_url(session).unwrap_or_else(|| {
        panic!("case {case:?}: every session reports the URL of its server, got {session}")
    });
    let session_id = at(session, &["Id"]).as_str().unwrap_or_default().to_string();
    assert!(
        url.starts_with(SERVED_SCHEME),
        "case {case:?}: expected an address under the base this emulator is served at, \
         got {url:?} in {session}"
    );
    assert!(
        url.ends_with(&format!("/clusters/{cluster_id}/sessions/{session_id}")),
        "case {case:?}: expected the session's own path under that base, \
         got {url:?} in {session}"
    );
    url
}

/// THE RULE's URL half: every session reports the address of the server a client of it
/// connects to, both reads report the same one, it is the address the endpoint read answers
/// with, every read of it answers the same value, and no two sessions share one.
#[tokio::test]
async fn a_session_reports_the_address_of_the_server_a_client_of_it_connects_to() {
    // The rows differ along the request the session was started with, which the rule
    // generalises over: the address is where the session is reached, not something its
    // request asked for.
    let emr = Emr::new();
    let cluster_id = ready_cluster(
        &emr,
        "the session-enabled cluster the rows run on",
        launch_request("session server urls", Some(true)),
    )
    .await;

    let requests: [(&str, Value); 3] = [
        ("a bare start", json!({ "ClusterId": cluster_id.clone() })),
        (
            "a named start",
            json!({ "ClusterId": cluster_id.clone(), "Name": "analysis" }),
        ),
        (
            "a fully configured start",
            json!({
                "ClusterId": cluster_id.clone(),
                "Name": "configured",
                "ExecutionRoleArn": "arn:aws:iam::000000000000:role/EMR_Session_Role",
                "SessionIdleTimeoutInMinutes": 30,
                "Tags": [{ "Key": "team", "Value": "data" }],
            }),
        ),
    ];

    // Every row's session is started before any wait, so the waits below overlap.
    let mut sessions: Vec<(&str, String, String)> = Vec::new();
    for (label, request) in &requests {
        let answer = emr.ok("StartSession", request.clone()).await;
        let session_id = answer["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {label:?}: StartSession answers an Id, got {answer}"))
            .to_string();
        // Read straight away, wherever the clock has got the session to: the server is
        // reported before the session has started as well as after.
        let fresh = get_session(&emr, &cluster_id, &session_id).await;
        let minted = assert_server_url(label, &cluster_id, &fresh);
        sessions.push((label, session_id, minted));
    }

    let mut urls: BTreeSet<String> = BTreeSet::new();
    for (label, session_id, minted) in &sessions {
        let session = await_session_state(&emr, &cluster_id, session_id, label, IDLE).await;
        let url = assert_server_url(label, &cluster_id, &session);
        assert_eq!(
            &url, minted,
            "case {label:?}: the address a session reports does not change as it comes up, \
             got {session}"
        );

        // The listing reports the SAME record, so it reports the same server.
        let listed = listed_session(&emr, &cluster_id, session_id).await;
        assert_eq!(
            server_url(&listed).as_deref(),
            Some(url.as_str()),
            "case {label:?}: ListSessions reports what GetSession reports, got {listed}"
        );

        // "Use this URL with the Credentials returned by GetSessionEndpoint": the endpoint
        // read answers for the same session, and this emulator reaches it in one place, so
        // the two members name that one address.
        let endpoint = emr
            .ok(
                "GetSessionEndpoint",
                json!({ "ClusterId": cluster_id.clone(), "SessionId": session_id.clone() }),
            )
            .await;
        assert_eq!(
            at(&endpoint, &["Endpoint"]).as_str(),
            Some(url.as_str()),
            "case {label:?}: expected the session's one address {url:?}, got {endpoint}"
        );

        // Reading it again answers the same value: the server is persisted, not minted per
        // call.
        let again = get_session(&emr, &cluster_id, session_id).await;
        assert_eq!(
            server_url(&again).as_deref(),
            Some(url.as_str()),
            "case {label:?}: every read reports the same address, got {again}"
        );
        urls.insert(url);
    }
    // One session is reached in one place, and two sessions are two places.
    assert_eq!(
        urls.len(),
        sessions.len(),
        "each session reports an address of its own, got {urls:?}"
    );
}

/// What ended a row's session, and the `StateChangeReason` that end reports.
struct Ending {
    label: &'static str,
    /// Whether the session is waited to its ready state before it is ended.
    idle_first: bool,
    /// Whether the END comes from the CLUSTER going away rather than from a caller asking
    /// for this one session.
    with_the_cluster: bool,
    /// The message the ended session must report.
    reason: &'static str,
}

/// THE RULE's reason half: a session that is still up explains nothing, and a session that
/// has ended reports WHY — the caller's request or the end of its cluster — through both
/// reads, while still reporting the address it was reached at.
#[tokio::test]
async fn the_reason_a_session_ended_is_reported_by_both_reads() {
    let rows = [
        Ending {
            label: "ended by the caller once it had started",
            idle_first: true,
            with_the_cluster: false,
            reason: USER_REQUESTED_TERMINATION,
        },
        Ending {
            label: "ended by the caller while it was still coming up",
            idle_first: false,
            with_the_cluster: false,
            reason: USER_REQUESTED_TERMINATION,
        },
        Ending {
            label: "ended because its cluster terminated",
            idle_first: true,
            with_the_cluster: true,
            reason: SESSION_CLUSTER_TERMINATED_REASON,
        },
    ];

    let emr = Emr::new();
    // The rows a caller ends share one cluster; the row whose CLUSTER ends gets its own, so
    // the shared one outlives the whole table.
    let shared = ready_cluster(
        &emr,
        "the cluster the caller-ended rows run on",
        launch_request("session end reasons", Some(true)),
    )
    .await;

    let mut sessions: Vec<(&Ending, String, String)> = Vec::new();
    for row in &rows {
        let cluster_id = if row.with_the_cluster {
            ready_cluster(
                &emr,
                row.label,
                launch_request("a cluster that ends under its session", Some(true)),
            )
            .await
        } else {
            shared.clone()
        };
        let session_id = start_session(&emr, &cluster_id, row.label).await;
        sessions.push((row, cluster_id, session_id));
    }

    for (row, cluster_id, session_id) in &sessions {
        let label = row.label;
        if row.idle_first {
            let up = await_session_state(&emr, cluster_id, session_id, label, IDLE).await;
            // A session that is up has nothing to explain: the states of coming up are the
            // walk the start itself asked for.
            assert!(
                at(&up, &["StateChangeReason"]).is_null(),
                "case {label:?}: a session that is up reports no StateChangeReason, got {up}"
            );
        }

        if row.with_the_cluster {
            emr.ok(
                "TerminateJobFlows",
                json!({ "JobFlowIds": [cluster_id.clone()] }),
            )
            .await;
            await_cluster_state(&emr, cluster_id, label, TERMINATED).await;
        } else {
            emr.ok(
                "TerminateSession",
                json!({ "ClusterId": cluster_id.clone(), "SessionId": session_id.clone() }),
            )
            .await;
        }

        let ended = await_session_state(&emr, cluster_id, session_id, label, TERMINATED).await;
        assert_eq!(
            at(&ended, &["StateChangeReason"]).as_str(),
            Some(row.reason),
            "case {label:?}: the ended session reports why it ended, got {ended}"
        );
        // A session that has ended still reports the address it was reached at: the record
        // keeps what the session had.
        let url = assert_server_url(label, cluster_id, &ended);

        // The listing reports the same record: the same reason and the same address.
        let listed = listed_session(&emr, cluster_id, session_id).await;
        assert_eq!(
            at(&listed, &["StateChangeReason"]).as_str(),
            Some(row.reason),
            "case {label:?}: ListSessions reports the reason GetSession reports, got {listed}"
        );
        assert_eq!(
            server_url(&listed).as_deref(),
            Some(url.as_str()),
            "case {label:?}: ListSessions reports the address GetSession reports, got {listed}"
        );
    }

    // The two ends are told apart by nothing but this message, which is what
    // session-supervision logic branches on.
    assert_ne!(
        USER_REQUESTED_TERMINATION, SESSION_CLUSTER_TERMINATED_REASON,
        "a caller's end and the end of a cluster report different reasons"
    );
}
