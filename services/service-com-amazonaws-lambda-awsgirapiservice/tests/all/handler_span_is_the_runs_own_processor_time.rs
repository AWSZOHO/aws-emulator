// SPDX-License-Identifier: CC0-1.0

//! What a function's `Timeout` is SPENT BY: `CreateFunction` then simultaneous `Invoke`
//! (`POST /2015-03-31/functions/{FunctionName}/invocations`) over the router.
//!
//! The rule under test: **a function's `Timeout` — "the amount of time (in seconds) that Lambda
//! allows a function to run before stopping it" — is spent by the HANDLER's own doing, which is
//! the waits it asks for, the invocations it waits on and the processor time its own code really
//! takes, and never by the wall clock this process spends scheduling the other runs and the other
//! suites beside it.** So the same bounded handler answers inside every `Timeout` the model
//! admits — down to the smallest one — while a crowd of invocations is being served at the same
//! time, and what it answers is the value its own work produced.
//!
//! Why it matters, and why the rows are driven SIMULTANEOUSLY: this emulator runs a handler in an
//! interpreter of its own, on a host shared with every other run of this process. A span of that
//! host's wall clock is therefore a reading of how busy the host is rather than of what the
//! handler did — a handler whose work is bounded would be reported as having outlasted a
//! `Timeout` it never reached whenever the host happened to be loaded, which is the one way a
//! bounded conversion can appear to fail ([`crate::handler_package_work_inside_its_span`]).
//! Processor time is given to a thread only while that thread is running, so it is the figure
//! that says what the handler's own code did.
//!
//! The rows differ along what the rule generalises over: the `Timeout` the create states — the
//! smallest the model allows (`smithy_query(query="shape",shape="Timeout")`: `@range(min: 1)`),
//! the documented default a create that states none takes, and a generous one — with the same
//! bounded work driven under each while the crowd runs beside it. The other half of the rule,
//! that a handler which WAITS past its span is still stopped on it, is
//! [`crate::handler_span_is_the_guests_own_work`]'s.
//!
//! The suite RUNS handlers, so it takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{call, create_running_function, router_with_queues, Answer};
use crate::invoke_request_id::{is_host_bound, one_invocation_stream_at_a_time};

/// Where `Invoke` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The smallest `Timeout` the model allows (`smithy_query(query="shape",shape="Timeout")`:
/// `@range(min: 1)`), the default a create that states none takes ("the default is 3 seconds",
/// `FunctionConfiguration$Timeout`), and a generous one.
const SMALLEST_TIMEOUT: i64 = 1;
/// See [`SMALLEST_TIMEOUT`].
const DEFAULT_TIMEOUT: i64 = 3;
/// See [`SMALLEST_TIMEOUT`].
const GENEROUS_TIMEOUT: i64 = 30;

/// How many rounds of its own arithmetic the handler below does: real interpreted work, bounded
/// by the event rather than by anything of the host's, so what it costs is a property of the
/// handler and the same on every host.
const ROUNDS: u64 = 30_000;

/// How many further invocations are in flight beside the rows under test, so that each row's run
/// is competing for this host with runs of its own kind.
const CROWD: u32 = 11;

/// A handler whose whole work is its OWN arithmetic: no wait, no call, and a result that depends
/// on every round of it, so an answer proves the work really ran.
const BOUNDED_WORK: &str = "def lambda_handler(event, context):\n    \
     rounds = event['rounds']\n    \
     total = 0\n    \
     for index in range(rounds):\n        \
         total += len(str(index % 97)) * (index % 13)\n    \
     return {'rounds': rounds, 'total': total}\n";

/// The same arithmetic, so the value a run answers is checked against what the work comes to
/// rather than against itself.
fn total_of(rounds: u64) -> u64 {
    (0..rounds)
        .map(|index| (index % 97).to_string().len() as u64 * (index % 13))
        .sum()
}

/// How many times a row's `Invoke` is made again while the answer reports one of this PROCESS's
/// own host bounds rather than what the run came to ([`is_host_bound`]).
const HOST_BOUND_ATTEMPTS: usize = 4;

/// `Invoke` `function` with the work event, re-driven while the answer reports one of this
/// process's own host bounds instead of a run.
///
/// Those bounds are the test binary's as a whole and say nothing about the rule under test: the
/// run slots every suite competes for and the resident size it guards the whole process with. A
/// row answered with one has nothing of a run to read, so it is made again.
async fn invoke_the_work(router: &MultiServiceRouter, function: &str) -> Answer {
    let uri = format!("{FUNCTIONS_URI}/{function}/invocations");
    let event = json!({ "rounds": ROUNDS });
    let mut answered = call(router, "POST", &uri, &event).await;
    for _ in 1..HOST_BOUND_ATTEMPTS {
        if !is_host_bound(answered.status, &answered.text()) {
            break;
        }
        answered = call(router, "POST", &uri, &event).await;
    }
    answered
}

/// RULE: the span a function's `Timeout` allows is spent by the handler's own work, so bounded
/// work gets through every span a create may state while this process is serving a crowd of
/// invocations beside it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn bounded_work_fits_every_span_while_the_host_is_busy() {
    let _stream = one_invocation_stream_at_a_time().await;
    let router = router_with_queues();

    // (case, the `Timeout` the create states)
    let rows: &[(&str, i64)] = &[
        ("the smallest Timeout the model allows", SMALLEST_TIMEOUT),
        ("the default Timeout a create takes", DEFAULT_TIMEOUT),
        ("a generous Timeout", GENEROUS_TIMEOUT),
    ];
    for (index, (case, timeout)) in rows.iter().enumerate() {
        create_running_function(
            &router,
            case,
            &format!("own-work-{index}"),
            BOUNDED_WORK,
            *timeout,
            &json!({}),
        )
        .await;
    }
    // The crowd: invocations of the most generously configured function, in flight while every
    // row is being served, so each row's run is one of several interpreters this host is
    // scheduling at once.
    let crowded = format!("own-work-{}", rows.len() - 1);
    let mut callers = ::tokio::task::JoinSet::new();
    for _ in 0..CROWD {
        let router = router.clone();
        let function = crowded.clone();
        callers.spawn(async move { invoke_the_work(&router, &function).await });
    }
    for (index, (case, timeout)) in rows.iter().enumerate() {
        let router = router.clone();
        let function = format!("own-work-{index}");
        let case = (*case).to_string();
        let timeout = *timeout;
        callers.spawn(async move {
            let answered = invoke_the_work(&router, &function).await;
            assert_eq!(
                (answered.status, answered.header("x-amz-function-error")),
                (200, None),
                "case {case:?}: work bounded by the event must get through a Timeout of \
                 {timeout}s however busy this host is, got {} {:?} {}",
                answered.status,
                answered.header("x-amz-function-error"),
                answered.text()
            );
            let reported: Value = answered.json();
            assert_eq!(
                reported,
                json!({ "rounds": ROUNDS, "total": total_of(ROUNDS) }),
                "case {case:?}: expected the value the handler's own work comes to, got {reported}"
            );
            answered
        });
    }
    let mut served = 0_usize;
    while let Some(joined) = callers.join_next().await {
        let answered = joined.expect("an invoking task must not panic");
        if answered.status == 200 {
            served += 1;
        }
    }
    assert!(
        served >= rows.len(),
        "expected at least the {} rows under test to be served, got {served} answers of a run",
        rows.len()
    );
}
