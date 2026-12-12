// SPDX-License-Identifier: CC0-1.0

//! What an invocation is answered when the AFTER-RESTORE runtime hook of the environment it
//! would have run in RAISES.
//!
//! RULE: a refusal's `Message` carries the fixed sentence the service emits on that path, and
//! for a restore whose after-restore runtime hook raised that sentence is the runtime's own
//! report of the failed restore hook — "Runtime restore hook has encountered an error during
//! the execution. Please see your CloudWatch logs for more detail" — never the error shape's
//! API-reference documentation prose, which describes the error class rather than reporting
//! the failure. The status and code are the modelled ones
//! (`smithy_query(query="shape", shape="SnapStartException")`: a client error at HTTP 400).
//!
//! The sentence is FIXED: nothing of the hook's own exception, of the function or of the
//! version reaches it — the detail is left to the logs — and the refusal belongs to the
//! VERSION whose snapshot could not be restored, so a sibling version whose hook returns keeps
//! serving and the broken version keeps being refused the same way however often it is asked.
//!
//! The rows differ along what the rule generalises over: what the hook raises (a built-in
//! exception with its own text, one raised from a nested call, one raised by the second of two
//! registered hooks), the invoking entry point (`Invoke` and `InvokeWithResponseStream`, which
//! both declare that error), and which version of a function is invoked.
//!
//! Every row drives real HTTP requests through the production router against a real deployment
//! package, so the hooks are registered by the package's own module-level code and really run.

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{await_function_active, call, router_on, Answer};

/// Where the function operations are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `InvokeWithResponseStream` is bound
/// (`POST /2021-11-15/functions/{FunctionName}/response-streaming-invocations`).
const RESPONSE_STREAMING_URI: &str = "/2021-11-15/functions";

/// The execution role every function of this suite runs as.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The runtime these functions run: a release SnapStart is supported on, and the one whose
/// runtime hooks are a Python module.
const RUNTIME: &str = "python3.12";

/// The handler every package of this suite ships, at the entry
/// [`crate::synchronous_invoke_run::package`] writes the source as.
const HANDLER: &str = "lambda_function.lambda_handler";

/// The modelled status and wire code of an invocation whose after-restore hook raised
/// (`smithy_query(query="shape", shape="SnapStartException")`: a client error at HTTP 400).
const REFUSAL_STATUS: u16 = 400;
/// See [`REFUSAL_STATUS`].
const REFUSAL_CODE: &str = "SnapStartException";

/// The sentence AWS words that refusal with: the runtime's own report of a restore hook that
/// failed, fixed text with no variable part, pointing the caller at the logs for the detail.
const REFUSAL_MESSAGE: &str = "Runtime restore hook has encountered an error during the \
                               execution. Please see your CloudWatch logs for more detail";

/// The API-reference documentation sentence of the `SnapStartException` shape, which describes
/// the error class and is NOT what the wire carries for a hook that raised.
const DOCUMENTATION_SENTENCE: &str = "The afterRestore() runtime hook encountered an error.";

/// The variable the mode-driven package reads to decide whether its after-restore hook raises.
const MODE_VARIABLE: &str = "RESUME_MODE";
/// The value of [`MODE_VARIABLE`] that makes that hook raise.
const MODE_RAISE: &str = "raise";
/// The value of [`MODE_VARIABLE`] that makes it return.
const MODE_PASS: &str = "pass";

/// The longest this suite waits for a version to leave `Pending`.
///
/// A ceiling on PATIENCE, never a span anything here counts on: the settle is owed by the
/// clock, and the snapshot before it stands a real Python interpreter up, so every wait below
/// looks again until its CONDITION holds or this budget runs out.
const SETTLE_BUDGET: Duration = Duration::from_secs(120);

/// How long this suite waits between two readings while it waits for a condition.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The `State` a version reports while its snapshot is still being taken, and the one it
/// settles into once the snapshot was taken.
const PENDING: &str = "Pending";
/// See [`PENDING`].
const ACTIVE: &str = "Active";

/// A package whose after-restore hook raises a built-in exception carrying its own text.
const RAISES_VALUE_ERROR: &str = r#"
from snapshot_restore_py import register_after_restore


@register_after_restore
def after_restore():
    raise ValueError("the hook's own words, which no refusal carries")


def lambda_handler(event, context):
    return {"ran": True}
"#;

/// A package whose after-restore hook raises from a NESTED call, so what failed is deeper than
/// the hook itself.
const RAISES_FROM_A_NESTED_CALL: &str = r#"
from snapshot_restore_py import register_after_restore


def reconnect():
    raise RuntimeError("a connection the restore could not remake")


@register_after_restore
def after_restore():
    reconnect()


def lambda_handler(event, context):
    return {"ran": True}
"#;

/// A package registering TWO after-restore hooks, the first of which returns and the second of
/// which raises: one hook that fails fails the restore.
const SECOND_HOOK_RAISES: &str = r#"
from snapshot_restore_py import register_after_restore

STATE = {"first": 0}


@register_after_restore
def first():
    STATE["first"] += 1


@register_after_restore
def second():
    raise KeyError("absent")


def lambda_handler(event, context):
    return {"ran": True, "first": STATE["first"]}
"#;

/// A package whose after-restore hook raises or returns according to the environment the
/// version it was snapshotted for states, which is how one function carries a broken version
/// beside a working one.
const MODE_DRIVEN: &str = r#"
import os

from snapshot_restore_py import register_after_restore

STATE = {"resumed": False}


@register_after_restore
def after_restore():
    if os.environ.get("RESUME_MODE", "pass") == "raise":
        raise RuntimeError("the hook refuses to resume")
    STATE["resumed"] = True


def lambda_handler(event, context):
    return {"resumed": STATE["resumed"], "version": context.function_version}
"#;

/// Lambda alone, on its own engine: everything this suite drives is this service's own.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    router_on(&engine)
}

/// Create the function `name` running `source` with SnapStart applied and the environment
/// `variables` states, and wait out the provisioning window the create documents.
async fn given_snap_start_function(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    source: &str,
    variables: Value,
) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": 20,
            "MemorySize": 512,
            "SnapStart": { "ApplyOn": "PublishedVersions" },
            "Environment": { "Variables": variables },
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(crate::synchronous_invoke_run::package(source)),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        created.text()
    );
    await_function_active(router, case, name).await;
}

/// `PublishVersion` of `name`, waited until the version it created has LEFT `Pending`, and
/// answered as the label of that version.
///
/// The condition is what is waited for: the snapshot of a SnapStart version is taken before the
/// version settles, so a reading is taken again until the state is no longer the transitional
/// one or the budget runs out.
async fn given_published_version(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let published = call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/versions"),
        &json!({}),
    )
    .await;
    assert_eq!(
        published.status,
        201,
        "case {case:?}: PublishVersion {name:?} must answer 201, got {} {}",
        published.status,
        published.text()
    );
    let version = published
        .string("Version")
        .unwrap_or_else(|| panic!("case {case:?}: no Version in {}", published.text()));
    let deadline = Instant::now() + SETTLE_BUDGET;
    loop {
        let read = call(
            router,
            "GET",
            &format!("{FUNCTIONS_URI}/{name}/configuration?Qualifier={version}"),
            &Value::Null,
        )
        .await;
        let state = read.string("State");
        if state.as_deref() != Some(PENDING) {
            assert_eq!(
                state.as_deref(),
                Some(ACTIVE),
                "case {case:?}: version {version} of {name:?} must settle {ACTIVE}, got {}",
                read.text()
            );
            return version;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: version {version} of {name:?} must leave {PENDING}, last read {}",
            read.text()
        );
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Which entry point a row invokes through — both declare `SnapStartException`, so both answer
/// a failed restore the same way.
#[derive(Clone, Copy, Debug)]
enum EntryPoint {
    /// `Invoke` (`POST /2015-03-31/functions/{FunctionName}/invocations`).
    Invoke,
    /// `InvokeWithResponseStream`.
    InvokeWithResponseStream,
}

impl EntryPoint {
    /// The route this entry point is bound to, for `function` at `qualifier`.
    fn uri(self, function: &str, qualifier: &str) -> String {
        match self {
            Self::Invoke => {
                format!("{FUNCTIONS_URI}/{function}/invocations?Qualifier={qualifier}")
            }
            Self::InvokeWithResponseStream => format!(
                "{RESPONSE_STREAMING_URI}/{function}/response-streaming-invocations\
                 ?Qualifier={qualifier}"
            ),
        }
    }
}

/// One invocation of `function` at `qualifier` through `entry`.
async fn invoke(
    router: &MultiServiceRouter,
    entry: EntryPoint,
    function: &str,
    qualifier: &str,
) -> Answer {
    call(router, "POST", &entry.uri(function, qualifier), &json!({})).await
}

/// The `Message` a refusal carries, read from the member the wire names it in.
fn message(answered: &Answer) -> Option<String> {
    answered
        .string("Message")
        .or_else(|| answered.string("message"))
}

/// Assert that `answered` is the modelled refusal of a restore whose hook raised, worded the
/// way the runtime reports it.
fn assert_hook_failure(case: &str, answered: &Answer) {
    assert_eq!(
        (
            answered.status,
            answered.error_code().contains(REFUSAL_CODE)
        ),
        (REFUSAL_STATUS, true),
        "case {case:?}: a restore whose hook raised must be refused {REFUSAL_STATUS} \
         {REFUSAL_CODE}, got {} {}",
        answered.status,
        answered.text()
    );
    let carried = message(answered);
    assert_eq!(
        carried.as_deref(),
        Some(REFUSAL_MESSAGE),
        "case {case:?}: expected the sentence the runtime reports a failed restore hook with, \
         got {carried:?}"
    );
    assert!(
        !carried.unwrap_or_default().contains(DOCUMENTATION_SENTENCE),
        "case {case:?}: the refusal must not carry the error shape's documentation prose, got {}",
        answered.text()
    );
}

/// RULE: however the after-restore hook of a restored environment fails, the invocation is
/// refused 400 `SnapStartException` carrying the runtime's own fixed report of the failed
/// restore hook — nothing of the hook's own exception reaches it.
#[tokio::test]
async fn a_raising_after_restore_hook_refuses_the_invocation_with_the_runtimes_report() {
    let router = router();

    // (case, the package's source)
    let rows: [(&str, &str); 3] = [
        (
            "an after-restore hook raising a built-in exception of its own",
            RAISES_VALUE_ERROR,
        ),
        (
            "an after-restore hook raising from a nested call",
            RAISES_FROM_A_NESTED_CALL,
        ),
        (
            "the second of two registered after-restore hooks raising",
            SECOND_HOOK_RAISES,
        ),
    ];

    for (index, (case, source)) in rows.into_iter().enumerate() {
        let name = format!("snapstart-hook-raises-{index}");
        given_snap_start_function(&router, case, &name, source, json!({})).await;
        let version = given_published_version(&router, case, &name).await;
        let refused = invoke(&router, EntryPoint::Invoke, &name, &version).await;
        assert_hook_failure(case, &refused);
    }
}

/// RULE: the refusal belongs to the VERSION whose snapshot could not be restored, and its
/// sentence is fixed — so a version republished with a hook that returns resumes and serves,
/// the broken version keeps being refused with that same sentence however often it is asked,
/// and every entry point that declares the error answers it alike.
#[tokio::test]
async fn the_restore_hook_refusal_is_the_versions_and_is_worded_alike_everywhere() {
    const CASE: &str = "a version whose hook raises beside one republished with a hook that \
                        returns";
    const FUNCTION: &str = "snapstart-hook-resume-mode";

    let router = router();
    given_snap_start_function(
        &router,
        CASE,
        FUNCTION,
        MODE_DRIVEN,
        json!({ MODE_VARIABLE: MODE_RAISE }),
    )
    .await;
    let broken = given_published_version(&router, CASE, FUNCTION).await;

    // Both entry points declare the error, so both answer the broken version the same way —
    // and the second ask of each is refused exactly like the first: a refused invocation
    // changes nothing about the version.
    for entry in [EntryPoint::Invoke, EntryPoint::InvokeWithResponseStream] {
        for attempt in 1..=2 {
            let refused = invoke(&router, entry, FUNCTION, &broken).await;
            let case = format!("{CASE}, through {entry:?}, attempt {attempt}");
            assert_hook_failure(&case, &refused);
        }
    }

    // Republished with a hook that RETURNS, the new version resumes and serves.
    let updated = call(
        &router,
        "PUT",
        &format!("{FUNCTIONS_URI}/{FUNCTION}/configuration"),
        &json!({ "Environment": { "Variables": { MODE_VARIABLE: MODE_PASS } } }),
    )
    .await;
    assert_eq!(
        updated.status,
        200,
        "case {CASE:?}: UpdateFunctionConfiguration must answer 200, got {} {}",
        updated.status,
        updated.text()
    );
    await_function_active(&router, CASE, FUNCTION).await;
    let working = given_published_version(&router, CASE, FUNCTION).await;
    assert_ne!(
        working, broken,
        "case {CASE:?}: the republish must mint a second version, got {working} twice"
    );
    let served = invoke(&router, EntryPoint::Invoke, FUNCTION, &working).await;
    assert_eq!(
        (served.status, served.json()),
        (
            200,
            json!({ "resumed": true, "version": working.clone() })
        ),
        "case {CASE:?}: the republished version must resume and serve, got {} {}",
        served.status,
        served.text()
    );

    // And the broken version is still refused the same way, which is what says the refusal is
    // that version's own.
    let refused_again = invoke(&router, EntryPoint::Invoke, FUNCTION, &broken).await;
    assert_hook_failure(&format!("{CASE}, after the republish"), &refused_again);
}
