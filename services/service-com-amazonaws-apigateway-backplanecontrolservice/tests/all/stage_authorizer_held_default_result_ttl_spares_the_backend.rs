// SPDX-License-Identifier: CC0-1.0

//! What a `CUSTOM`-authorized method answers, and what its backing function then runs, when the
//! authorizer was created WITHOUT stating a result TTL — so the documented default is in force and
//! decisions are HELD.
//!
//! THE RULE UNDER TEST, one level above the recorded case:
//!
//! > A `CreateAuthorizer` that states nothing for `authorizerResultTtlInSeconds` has the
//! > documented default of 300 seconds in force, so the result the authorizer's Lambda function
//! > returned for ONE value presented at its `identitySource` is held and decides every later
//! > request presenting that same value, while a request presenting another value reaches the
//! > function on its own. A held result decides each method exactly as the policy it carries says:
//! > a document that explicitly DENIES `execute-api:Invoke` on the method addressed refuses the
//! > request `403` with API Gateway's explicit-deny sentence however many times it is presented,
//! > one that allows the method hands the request to the integration, and one that allows the
//! > invoke nowhere refuses it with the gateway's bare sentence. For EVERY refused request the
//! > method's integration is never performed, so the backing function's own log group does not
//! > exist at all while nothing has been admitted and afterwards holds exactly one run per
//! > admitted request and nothing more — and the AUTHORIZER's own function leaves one run in its
//! > own group for each value it was ASKED about, which is the evidence that tells a refusal the
//! > authorizer made from a request that never reached it.
//!
//! Why this level needs its own suite: `Authorizer$authorizerResultTtlInSeconds` is "the TTL in
//! seconds of cached authorizer results. If it equals 0, authorization caching is disabled. If it
//! is greater than 0, API Gateway caches authorizer responses", and a create that states nothing
//! for it leaves "the default value is 300" in force (`CreateAuthorizer`'s own
//! `authorizerResultTtlInSeconds`). Every neighbouring suite disables caching with an explicit
//! `0`, so each request there reaches the function — the configuration a client who leaves the
//! member out gets is the one where a SECOND request is decided by something this emulator is
//! already holding, and a decision held under the wrong key (one identity's result deciding
//! another's, or a refusal held as an admission) is invisible to a suite that re-asks the function
//! every time. Holding is also what makes the authorizer's own run count an observable: the
//! function is asked once per value, not once per request.
//!
//! The rows differ along what the rule generalises over: WHAT the function returned for the
//! presented value (an explicit `Deny`, an `Allow` naming the method addressed, an `Allow` naming
//! another method), whether that value has been presented BEFORE (so the decision is held rather
//! than obtained), whether anything at all is presented (no identity source, which reaches no
//! function), where in the sequence the request sits (refusals before any admitted call, where the
//! backing function's group does not exist, and after one, where it exists and holds another
//! request's line), and HOW the request addresses the stage.
//!
//! What the neighbouring suites pin, and this one does not repeat:
//! [`crate::stage_authorizer_deny_blocks_the_backend`] pins the DECISIONS and the access-log
//! record's whole rendering with caching disabled,
//! [`crate::stage_authorizer_absence_holds_under_repetition`] pins that reading the evidence is not
//! an event, and [`crate::flush_stage_authorizers_cache`] pins what ENDS a held result. None of
//! them leaves the TTL member out, and none counts the authorizer function's own runs. The stage, the addressing and the reading of an answer are those suites'
//! ([`deployed_with_result_ttl`], [`Row`], [`invoke`], [`backend_runs`]) rather than a copy, so
//! none of them can disagree about the wiring under test.
//!
//! Nothing here waits a span of its own choosing: every delivery another service makes is waited
//! for by looking again until it holds, against one generous deadline.
//!
//! Only a cross-service suite can pin this: the api, the authorizer record and the stage are API
//! Gateway's, both functions and the grants that admit their invocation are AWS Lambda's, and the
//! groups every piece of evidence is read from are CloudWatch Logs' — all three on ONE engine, as
//! `core/router/src/lib.rs` mounts them.

use std::time::{Duration, Instant};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::stage_authorizer_deny_blocks_the_backend::{
    apigw, delivered, deployed_with_result_ttl, emulator, AUTHORIZER_FUNCTION, BACKEND_FUNCTION,
    BACKEND_MARKER, EXPLICIT_DENY, NOT_AUTHORIZED, UNAUTHORIZED_MESSAGE,
};
use crate::stage_authorizer_evidence_is_complete_when_the_client_is_answered::{
    backend_runs, invoke, Addressing, Row,
};

/// How long this suite waits for another service's delivery to become readable, and how often it
/// looks. Generous: the wait is on the CONDITION, and nothing here is graded on how fast the host
/// runs.
const WAIT: Duration = Duration::from_secs(30);
const LOOK: Duration = Duration::from_millis(50);

/// What opens the record of one run of a function, which is how a run of the AUTHORIZER's own
/// function is counted in its group: Lambda's platform frame for the run it served.
const RUN_OPENED: &str = "START RequestId: ";

/// One beat of the sequence: the request, and how many times the authorizer's own function has
/// been asked once that request has been answered.
struct Beat {
    request: Row,
    /// The cumulative number of runs of the AUTHORIZER's function. It does not grow for a request
    /// whose presented value already has a held result, nor for one that presents nothing at all
    /// — such a request reaches no function.
    authorizer_runs: usize,
}

/// The sequence the rule is asserted over, in the order it is driven. The authorizer's function
/// denies every value starting with `deny`, allows the method addressed for any other, and names
/// another method of the api for a value starting with `other`.
const SEQUENCE: &[Beat] = &[
    Beat {
        request: Row {
            case: "an explicit deny, obtained, before anything of the backend has ever run",
            token: Some("deny-me"),
            addressing: Addressing::InvokeHost,
            status: 403,
            message: Some(EXPLICIT_DENY),
            backend_runs: false,
        },
        authorizer_runs: 1,
    },
    Beat {
        request: Row {
            case: "the same denied value again, decided by the held result",
            token: Some("deny-me"),
            addressing: Addressing::EndpointInThePath,
            status: 403,
            message: Some(EXPLICIT_DENY),
            backend_runs: false,
        },
        authorizer_runs: 1,
    },
    Beat {
        request: Row {
            case: "another value, whose policy allows another method of the same api",
            token: Some("other-method"),
            addressing: Addressing::InvokeHost,
            status: 403,
            message: Some(NOT_AUTHORIZED),
            backend_runs: false,
        },
        authorizer_runs: 2,
    },
    Beat {
        request: Row {
            case: "nothing at the identity source, which reaches no function at all",
            token: None,
            addressing: Addressing::InvokeHost,
            status: 401,
            message: Some(UNAUTHORIZED_MESSAGE),
            backend_runs: false,
        },
        authorizer_runs: 2,
    },
    Beat {
        request: Row {
            case: "the allowed value, obtained, which brings the backend's group into being",
            token: Some("allow-me"),
            addressing: Addressing::InvokeHost,
            status: 200,
            message: None,
            backend_runs: true,
        },
        authorizer_runs: 3,
    },
    Beat {
        request: Row {
            case: "the allowed value again, decided by the held result",
            token: Some("allow-me"),
            addressing: Addressing::EndpointInThePath,
            status: 200,
            message: None,
            backend_runs: true,
        },
        authorizer_runs: 3,
    },
    Beat {
        request: Row {
            case: "the held deny again, now that the backend's group holds two runs",
            token: Some("deny-me"),
            addressing: Addressing::InvokeHost,
            status: 403,
            message: Some(EXPLICIT_DENY),
            backend_runs: false,
        },
        authorizer_runs: 3,
    },
    Beat {
        request: Row {
            case: "a value never presented before, denied, after two admitted calls",
            token: Some("deny-later"),
            addressing: Addressing::InvokeHost,
            status: 403,
            message: Some(EXPLICIT_DENY),
            backend_runs: false,
        },
        authorizer_runs: 4,
    },
];

/// The messages of `group`, once at least `owed` of them satisfy `wanted` or the deadline passes —
/// so a delivery that is owed is waited for on its own arrival, and one that is NOT owed still
/// fails the count asserted by the caller.
async fn awaited(
    router: &MultiServiceRouter,
    group: &str,
    owed: usize,
    wanted: impl Fn(&str) -> bool,
) -> Vec<String> {
    let deadline = Instant::now() + WAIT;
    loop {
        let held = delivered(router, group).await.unwrap_or_default();
        let found = held.iter().filter(|message| wanted(message)).count();
        if found >= owed || Instant::now() >= deadline {
            return held;
        }
        tokio::time::sleep(LOOK).await;
    }
}

/// How many runs of a function `messages` report, as the platform's own opening frame names one.
fn runs(messages: &[String]) -> usize {
    messages
        .iter()
        .filter(|message| message.starts_with(RUN_OPENED))
        .count()
}

/// RULE: an authorizer created without a result TTL holds each presented value's own decision for
/// the documented default span — and a held refusal refuses, a held admission admits, the function
/// is asked once per value, and the backing function runs only for the admitted calls.
#[tokio::test]
async fn a_held_default_ttl_decision_refuses_every_presentation_without_reaching_the_backend() {
    let mut router = emulator();
    // The create states nothing for the TTL, so "the default value is 300" is in force.
    let api = deployed_with_result_ttl(&router, None).await;
    let backend_group = format!("/aws/lambda/{BACKEND_FUNCTION}");
    let authorizer_group = format!("/aws/lambda/{AUTHORIZER_FUNCTION}");

    // The authorizer holds the default TTL, which is what the rest of this suite is about.
    let read = authorizer_ttl(&router, &api).await;
    assert_eq!(
        read,
        Some(300),
        "setup: expected the authorizer created with no TTL stated to hold the documented \
         default, got {read:?}"
    );

    // Nothing has been asked of the stage yet: neither function has run, so CloudWatch Logs holds
    // no group for either of them and every absence below is this run's own doing.
    for group in [&backend_group, &authorizer_group] {
        let before = delivered(&router, group).await;
        assert!(
            before.is_none(),
            "before any request: expected CloudWatch Logs to hold no group {group:?}, got \
             {before:?}"
        );
    }

    let mut admitted = 0_usize;
    for (index, beat) in SEQUENCE.iter().enumerate() {
        let row = &beat.request;
        let case = row.case;
        let marker = format!("marker-{index}");

        // The invoke is answered on a router that VERIFIES request signatures, as the emulator
        // does when it is started with request authentication on; this suite's own reads carry no
        // real signature, so verification goes back off for them.
        router.set_request_authentication(true);
        let answer = invoke(&router, &api, &marker, row).await;
        router.set_request_authentication(false);
        if row.backend_runs {
            admitted += 1;
        }

        assert_eq!(
            answer.status,
            row.status,
            "case {case:?}: expected HTTP {} from the stage, got {} with {:?}",
            row.status,
            answer.status,
            answer.text()
        );
        match row.message {
            Some(sentence) => assert_eq!(
                answer.message(),
                sentence,
                "case {case:?}: expected the refusal {sentence:?}, got {:?}",
                answer.text()
            ),
            None => assert_eq!(
                answer.json(),
                json!({ "ran": marker }),
                "case {case:?}: expected the integration's own answer for {marker:?}, got {:?}",
                answer.text()
            ),
        }

        // The AUTHORIZER's own function was asked once per value presented to it: a held decision
        // asks it nothing, and a request carrying nothing at the identity source reaches no
        // function at all.
        let asked = awaited(&router, &authorizer_group, beat.authorizer_runs, |message| {
            message.starts_with(RUN_OPENED)
        })
        .await;
        assert_eq!(
            runs(&asked),
            beat.authorizer_runs,
            "case {case:?}: expected {} run(s) of the authorizer's function in \
             {authorizer_group:?}, got {asked:?}",
            beat.authorizer_runs
        );

        // And the BACKEND ran only for the admitted calls: while nothing has been admitted its
        // group does not exist at all, and afterwards it holds exactly one line per admitted
        // request — a refusal, held or obtained, adds none.
        let wanted = format!("{BACKEND_MARKER} {marker}");
        let held = awaited(&router, &backend_group, admitted, |message| {
            message.contains(BACKEND_MARKER)
        })
        .await;
        if admitted == 0 {
            let group = delivered(&router, &backend_group).await;
            assert!(
                group.is_none(),
                "case {case:?}: expected CloudWatch Logs to still hold no group \
                 {backend_group:?} while nothing has been admitted, got {group:?}"
            );
        }
        let ran = backend_runs(&held);
        assert_eq!(
            ran.len(),
            admitted,
            "case {case:?}: expected {admitted} run(s) of the backend in {backend_group:?} after \
             {admitted} admitted request(s), got {held:?}"
        );
        assert_eq!(
            ran.iter().any(|message| message.contains(&wanted)),
            row.backend_runs,
            "case {case:?}: expected the backend to have run={} for {marker:?}, got the group \
             {backend_group:?} holding {held:?}",
            row.backend_runs
        );
    }
}

/// What `GetAuthorizer` reports for the api's one authorizer's `authorizerResultTtlInSeconds`, or
/// `None` where it reports none at all — the stored TTL a create that stated none left behind.
async fn authorizer_ttl(router: &MultiServiceRouter, api: &str) -> Option<i64> {
    let listed = apigw(
        router,
        "GetAuthorizers",
        "GET",
        &format!("/restapis/{api}/authorizers"),
        None,
        200,
    )
    .await;
    listed
        .get("item")
        .and_then(|items| items.as_array())
        .and_then(|items| items.first())
        .and_then(|authorizer| authorizer.get("authorizerResultTtlInSeconds"))
        .and_then(|ttl| ttl.as_i64())
}
