// SPDX-License-Identifier: CC0-1.0

//! The HOST NAME a running program reads for the machine it is on, end to end over the wire:
//! `CreateFunction` then `Invoke` of a `python3.x` function whose handler imports `socket` and
//! asks it for that name.
//!
//! # The rule under test
//!
//! `socket.gethostname()` is documented as "a string containing the hostname of the machine
//! where the Python interpreter is currently executing", and `socket.getfqdn(name='')` as "a
//! fully qualified domain name for name. If name is omitted or empty, it is interpreted as the
//! local host". Neither resolves a name or opens anything: both READ where the program is
//! running. So a program this emulator runs is told the name of the host it runs it ON — the one
//! the runtime that started it states in the program's environment, which is the same name the
//! `hostname` utility of a shell in the same place answers — and a run whose environment states
//! no name is told the only host such a program has, this process's own loopback host. Neither
//! call fails for a program that has no network to reach: a host still has a name.
//!
//! Why it matters beyond this crate: the engine behind these calls is the ONE contained Python
//! this workspace embeds, so the same `socket` answers a container's program (Amazon ECS runs an
//! AWS Batch job's container on it, and the name is the task's own hostname), a Systems Manager
//! command's program and a SageMaker job's. A call that raised there ended every program that
//! labels its work with the host that did it — which is why this suite drives the two calls
//! rather than the modules around them.
//!
//! # What the rows span
//!
//! WHICH call is asked (`gethostname`, `getfqdn` with no operand, `getfqdn` of a name, `getfqdn`
//! of the unspecified addresses it reads as the local host), WHETHER the environment states a
//! host name at all, and WHAT it states (an ordinary name, a name padded with the whitespace an
//! environment carries around values, and a name of the shape a container runtime gives a task).
//!
//! Nothing here reads a state struct: the functions are created through `CreateFunction` and the
//! readings come back out of `Invoke`, and the expected names are the ones this suite put in each
//! function's own `Environment` — never a value read out of the answer it checks.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::function_lifecycle::{create_function, json_call, make_activation_due, router_on, zip_file, ROLE};
use crate::invoke_request_id::one_invocation_stream_at_a_time;
use crate::node_invoke_run::package;

/// The variable the runtimes of this emulator state the name of the host a program runs on in,
/// spelled here from its own halves rather than imported, so a wrong name on either side fails
/// this suite. Source: the container runtime's own
/// `crate::state::container_runtime::HOSTNAME_VARIABLE` in the Amazon ECS crate, which is also
/// what the `hostname` utility of a container's shell answers.
fn hostname_variable() -> String {
    format!("{}{}", "HOST", "NAME")
}

/// The name this runtime answers for a run whose environment states none: this process's own
/// loopback host, the only host such a program runs on.
const LOOPBACK_NAME: &str = "localhost";

/// The handler every row runs: it answers what the two calls report, each caught on its own so a
/// call that fails is reported as a failure rather than ending the invocation.
const HANDLER_SOURCE: &str = r#"
import socket


def _asked(call, argument):
    try:
        if argument is None:
            return {"answered": True, "value": call()}
        return {"answered": True, "value": call(argument)}
    except BaseException as failed:
        return {
            "answered": False,
            "error_type": type(failed).__name__,
            "error": str(failed),
        }


def handler(event, context):
    return {
        "gethostname": _asked(socket.gethostname, None),
        "getfqdn_default": _asked(socket.getfqdn, None),
        "getfqdn_named": _asked(socket.getfqdn, event["named"]),
        "getfqdn_unspecified": _asked(socket.getfqdn, event["unspecified"]),
    }
"#;

/// Create one `python3.12` function carrying [`HANDLER_SOURCE`], with `environment` as its own
/// `Environment.Variables`, and bring the activation the clock owes forward so nothing waits.
async fn create_probe(
    router: &smithy_server_runtime::MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    environment: &Value,
) {
    let mut body = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.12",
        "Handler": "lambda_function.handler",
        "Timeout": 600,
        "Code": { "ZipFile": zip_file(&package(&[("lambda_function.py", HANDLER_SOURCE)])) },
    });
    if !environment.is_null() {
        body["Environment"] = environment.clone();
    }
    let created = create_function(router, &body).await;
    assert_eq!(
        created.status,
        201,
        "case {name:?}: CreateFunction must succeed, got {} with {}",
        created.status,
        created.json()
    );
    make_activation_due(engine);
}

/// Invoke `name` and answer what its handler reported.
async fn asked(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
    named: &str,
    unspecified: &str,
) -> Value {
    let answered = json_call(
        router,
        "POST",
        &format!("/2015-03-31/functions/{name}/invocations"),
        &json!({ "named": named, "unspecified": unspecified }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {name:?}: expected HTTP 200 from Invoke, got {} with {}",
        answered.status,
        answered.json()
    );
    assert_eq!(
        answered.header("x-amz-function-error"),
        None,
        "case {name:?}: the handler must run to completion, got {}",
        answered.json()
    );
    answered.json()
}

/// What ONE call reported, asserted to be the name the row expects.
fn assert_named(case: &str, call: &str, expected: &str, reported: &Value) {
    let result = &reported[call];
    assert_eq!(
        result["answered"].as_bool(),
        Some(true),
        "case {case:?}: {call} must answer the host's name rather than failing, got {result}"
    );
    assert_eq!(
        result["value"].as_str(),
        Some(expected),
        "case {case:?}: expected {call} to answer {expected:?}, got {result}"
    );
}

/// One row: the environment the function carries, and the name its host therefore has.
struct Row {
    case: &'static str,
    /// What the function's own `Environment.Variables` states, or `None` for a function that
    /// carries no environment at all.
    stated: Option<&'static str>,
    /// The name both calls must answer for the local host.
    expected: &'static str,
}

/// The table. The rows differ along what the rule generalises over — see the module header.
const ROWS: &[Row] = &[
    Row {
        case: "an ordinary host name",
        stated: Some("worker-7"),
        expected: "worker-7",
    },
    Row {
        case: "the private DNS hostname shape a task's own interface carries",
        stated: Some("ip-10-0-1-4"),
        expected: "ip-10-0-1-4",
    },
    Row {
        case: "a name an environment carries padded with whitespace",
        stated: Some("  padded-host \n"),
        expected: "padded-host",
    },
    Row {
        case: "an environment that states an empty name",
        stated: Some(""),
        expected: LOOPBACK_NAME,
    },
    Row {
        case: "an environment that states no name at all",
        stated: None,
        expected: LOOPBACK_NAME,
    },
];

/// A name neither of this emulator's hosts is called, which `getfqdn` of that name answers as
/// itself: the hosts this runtime names carry no domain to qualify it with.
const OTHER_NAME: &str = "another.host.example";

/// The address families' unspecified addresses, which `getfqdn` reads as the local host (the
/// standard library's own reading of `0.0.0.0` and `::`).
const UNSPECIFIED_ADDRESS: &str = "0.0.0.0";

/// RULE: a program this emulator runs is told the name of the host it is running on — the one the
/// runtime that started it stated in its environment, and this process's own loopback host when
/// it stated none — through both of the calls that read it, and neither of them fails.
#[tokio::test]
async fn a_running_program_reads_the_name_of_the_host_it_runs_on() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let variable = hostname_variable();
    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("host-name-probe-{index}");
        let environment = match row.stated {
            Some(stated) => json!({ "Variables": { &variable: stated } }),
            None => Value::Null,
        };
        create_probe(&router, &engine, &name, &environment).await;
        let reported = asked(&router, &name, OTHER_NAME, UNSPECIFIED_ADDRESS).await;
        assert_named(row.case, "gethostname", row.expected, &reported);
        // "If name is omitted or empty, it is interpreted as the local host" — and the
        // unspecified address is the same host, which is why the standard library reads it so.
        assert_named(row.case, "getfqdn_default", row.expected, &reported);
        assert_named(row.case, "getfqdn_unspecified", row.expected, &reported);
        // A name that is NOT the local host is qualified by whatever domain it already carries:
        // these hosts have none to add, so it is answered as written.
        assert_named(row.case, "getfqdn_named", OTHER_NAME, &reported);
    }
}
