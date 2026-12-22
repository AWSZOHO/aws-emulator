// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SANDBOX a managed runtime's handler runs in: `CreateFunction`,
//! `PublishLayerVersion` and `Invoke` over the router.
//!
//! Four rules, each driven over a table of inputs:
//!
//! * a CHILD PROCESS of the sandbox is a process of the same execution environment, so it
//!   reports the machine that environment is on — the instruction set the function's
//!   `Architectures` names — and it inherits the PROCESS environment, which `os.putenv` writes
//!   and `os.environ` does not hold;
//! * every file a LAYER carries is extracted under the layer root whatever its bytes are, so a
//!   handler reads a packed asset its layer ships exactly as it reads a module;
//! * an INIT phase that FAILED reports itself in the function's log, with the status and the
//!   class of the failure, so a client reading the log can tell why the environment never
//!   initialized;
//! * a WAIT the handler asks for is the handler's own time and is charged to the function's
//!   `Timeout` in full, so what the handler is told it has left falls by the whole span it
//!   asked for and the run's report states that span as its duration.
//!
//! Every row drives real HTTP requests through the router.

use std::io::Write as _;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::ACTIVATION_DELAY;
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::invoke_request_id::{is_host_bound, one_invocation_stream_at_a_time};

/// Where `CreateFunction` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `PublishLayerVersion` is bound.
const LAYERS_URI: &str = "/2018-10-31/layers";

/// A SigV4 credential scope naming this service's signing name. Nothing in it is verified: the
/// harness turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/lambda/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// How long past a due instant this suite waits before calling. The transition is owed by the
/// CLOCK, so nothing here sleeps on the emulator's behalf.
const SLACK: Duration = Duration::from_millis(150);

/// How many times a row re-drives its invocation while the answer reports one of this test
/// binary's own host bounds rather than a run.
const HOST_BOUND_ATTEMPTS: usize = 4;

/// What a dispatched request answered.
struct Answer {
    status: u16,
    headers: http::HeaderMap,
    body: bytes::Bytes,
}

impl Answer {
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    fn header(&self, name: &str) -> Option<String> {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    }

    /// The log tail the answer carries, as the text it decodes to.
    fn tail(&self) -> String {
        self.header("x-amz-log-result")
            .and_then(|encoded| {
                base64::engine::general_purpose::STANDARD
                    .decode(encoded)
                    .ok()
            })
            .map(|bytes| String::from_utf8_lossy(&bytes).to_string())
            .unwrap_or_default()
    }
}

/// One service mounted on its own engine, reached the way the production router reaches it.
fn router_on(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router
}

/// Dispatch one request, with the extra headers `headers` on it.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: &[u8],
    headers: &[(&str, &str)],
) -> Answer {
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.us-east-1.amazonaws.com{uri}"))
        .header("host", "lambda.us-east-1.amazonaws.com")
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request
        .body(bytes::Bytes::from(body.to_vec()))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// A .zip archive holding `entries`, each as the BYTES it carries, written in memory the way a
/// caller uploads one.
fn package(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        for (name, bytes) in entries {
            writer.start_file(*name, options).expect("the entry starts");
            writer.write_all(bytes).expect("the entry's bytes");
        }
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// The base64 of such an archive, as a `ZipFile` member carries it.
fn zip_file(entries: &[(&str, Vec<u8>)]) -> String {
    base64::engine::general_purpose::STANDARD.encode(package(entries))
}

/// Create a function and wait out the provisioning window the create documents.
async fn create_function(
    router: &MultiServiceRouter,
    name: &str,
    runtime: &str,
    entries: &[(&str, Vec<u8>)],
    extra: Value,
) {
    let mut body = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": runtime,
        "Handler": "index.handler",
        "Timeout": 60,
        "MemorySize": 256,
        "Code": { "ZipFile": zip_file(entries) },
    });
    let object = body.as_object_mut().expect("the create body is an object");
    for (member, value) in extra.as_object().expect("the extra members are an object") {
        object.insert(member.clone(), value.clone());
    }
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &serde_json::to_vec(&body).expect("the create body serializes"),
        &[],
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} must succeed, got {} {}",
        created.status,
        created.text()
    );
    tokio::time::sleep(ACTIVATION_DELAY + SLACK).await;
}

/// Publish a layer version holding `entries` and answer with its ARN.
async fn publish_layer(
    router: &MultiServiceRouter,
    name: &str,
    runtime: &str,
    entries: &[(&str, Vec<u8>)],
) -> String {
    let published = call(
        router,
        "POST",
        &format!("{LAYERS_URI}/{name}/versions"),
        &serde_json::to_vec(&json!({
            "Content": { "ZipFile": zip_file(entries) },
            "CompatibleRuntimes": [runtime],
        }))
        .expect("the publish body serializes"),
        &[],
    )
    .await;
    assert_eq!(
        published.status,
        201,
        "PublishLayerVersion {name:?} must succeed, got {} {}",
        published.status,
        published.text()
    );
    published.json()["LayerVersionArn"]
        .as_str()
        .expect("the published version's ARN")
        .to_string()
}

/// `Invoke` the function `name`, asking for the log tail, re-driven while the answer reports a
/// bound this whole test binary shares rather than a run.
async fn invoke(router: &MultiServiceRouter, name: &str) -> Answer {
    let mut answered = invoke_once(router, name).await;
    for _ in 1..HOST_BOUND_ATTEMPTS {
        if !is_host_bound(answered.status, &answered.text()) {
            break;
        }
        answered = invoke_once(router, name).await;
    }
    answered
}

/// One `Invoke` request on the function `name` names.
async fn invoke_once(router: &MultiServiceRouter, name: &str) -> Answer {
    call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/invocations"),
        b"{}",
        &[("x-amz-log-type", "Tail")],
    )
    .await
}

/// What one row's handler answered, or `None` when the run was ended by a bound this whole test
/// binary shares rather than by anything the row asked for.
async fn answered(router: &MultiServiceRouter, name: &str, case: &str) -> Option<Value> {
    let answer = invoke(router, name).await;
    if is_host_bound(answer.status, &answer.text()) {
        return None;
    }
    assert_eq!(
        answer.status,
        200,
        "case {case}: expected 200, got {} {}",
        answer.status,
        answer.text()
    );
    let failure = answer.header("x-amz-function-error");
    assert_eq!(
        failure, None,
        "case {case}: the handler runs to its end, so the invocation carries no function \
         error, got {failure:?} with {}",
        answer.text()
    );
    Some(answer.json())
}

/// The probe that starts CHILD PROCESSES: it asks the environment's own utilities which machine
/// it is on, in every form a handler starts one, and reports what each of them wrote.
const MACHINE_PROBE: &str = r#"
import subprocess


def _written(*program, **keywords):
    done = subprocess.run(program, capture_output=True, text=True, **keywords)
    return {"status": done.returncode, "out": done.stdout.strip()}


def handler(event, context):
    return {
        # The program and its operands, as a handler that shells out writes them.
        "machine": _written("uname", "-m"),
        # The utility that writes that one field alone.
        "architecture": _written("arch"),
        # Another field of the same utility, which says the invocation is read and not guessed.
        "kernel": _written("uname", "-s"),
        # The same command written as a line for the environment's own shell.
        "through_the_shell": _written("uname -m", shell=True),
        # And a utility of the sandbox the command search finds nothing for.
        "absent": subprocess.run(
            ["definitely-not-a-program"], capture_output=True
        ).returncode
        if False
        else _absent(),
    }


def _absent():
    try:
        subprocess.run(["definitely-not-a-program-of-this-sandbox"], capture_output=True)
    except FileNotFoundError as error:
        return {"errno": error.errno}
    return {"errno": None}
"#;

/// RULE: a child process of a managed runtime's sandbox is a process of the same execution
/// environment, so the utilities that report the machine report the instruction set the
/// FUNCTION is configured for — under the name the Linux kernel gives it — whichever form the
/// handler started the child in; a name the environment has no program for is still the command
/// search ending with nothing.
///
/// The rows differ along the `Architectures` entry the function carries, which is what the rule
/// generalises over: both values of the model's enum (`smithy_query(query="shape",
/// shape="Architecture")`), and a function that names none.
#[tokio::test]
async fn a_child_of_the_sandbox_reads_the_machine_the_function_is_configured_for() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    // (case, the `Architectures` entry the create carries, the machine a POSIX `uname` gives it)
    let rows: &[(&str, Option<&str>, &str)] = &[
        ("a function that names no architecture at all", None, "x86_64"),
        ("a function configured for x86_64", Some("x86_64"), "x86_64"),
        ("a function configured for arm64", Some("arm64"), "aarch64"),
    ];
    let mut read = 0_usize;
    for (index, (case, architecture, machine)) in rows.iter().enumerate() {
        let name = format!("sandbox-machine-probe-{index}");
        let extra = match architecture {
            Some(entry) => json!({ "Architectures": [entry] }),
            None => json!({}),
        };
        create_function(
            &router,
            &name,
            "python3.12",
            &[("index.py", MACHINE_PROBE.as_bytes().to_vec())],
            extra,
        )
        .await;
        let Some(document) = answered(&router, &name, case).await else {
            continue;
        };
        read += 1;
        assert_eq!(
            document,
            json!({
                "machine": { "status": 0, "out": machine },
                "architecture": { "status": 0, "out": machine },
                "kernel": { "status": 0, "out": "Linux" },
                "through_the_shell": { "status": 0, "out": machine },
                // 2 is `ENOENT`, which is what the command search ending with nothing raises.
                "absent": { "errno": 2 },
            }),
            "case {case}: expected the children to report the machine the function is \
             configured for, got {document}"
        );
    }
    assert!(
        read > 0,
        "expected at least one row to be answered by a run, got {read}: every invocation \
         reported a bound this whole test binary shares, so nothing of the rule was read"
    );
}

/// The probe that writes an environment variable the way `os.putenv` writes one, and reports
/// what the handler and a CHILD of it each read back for it.
const PUTENV_PROBE: &str = r#"
import os
import subprocess
import sys


def handler(event, context):
    os.putenv("PROBE_PUT_ONLY", "written-by-putenv")
    os.environ["PROBE_MAPPED"] = "written-through-the-mapping"
    child = subprocess.run(
        [
            sys.executable,
            "-c",
            "import json, os; print(json.dumps({"
            "'put': os.environ.get('PROBE_PUT_ONLY'),"
            "'mapped': os.environ.get('PROBE_MAPPED'),"
            "'configured': os.environ.get('PROBE_CONFIGURED')}))",
        ],
        capture_output=True,
        text=True,
    )
    return {
        # What the handler itself reads back off the mapping.
        "handler_put": os.environ.get("PROBE_PUT_ONLY"),
        "handler_mapped": os.environ.get("PROBE_MAPPED"),
        "handler_configured": os.environ.get("PROBE_CONFIGURED"),
        # Building the child's environment out of the mapping raises nothing.
        "environment_size": len(dict(os.environ)) > 0,
        "child_status": child.returncode,
        "child": child.stdout.strip(),
        "child_errors": child.stderr.strip(),
    }
"#;

/// RULE: `os.putenv` writes the PROCESS environment and does not update `os.environ`, so the
/// handler reads nothing back for such a variable off the mapping — while a CHILD of the run
/// inherits the process environment and therefore does read it. A write made THROUGH the mapping
/// reaches both, and the variables the function was configured with reach both as well.
#[tokio::test]
async fn putenv_writes_the_process_environment_and_not_the_mapping() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "sandbox-putenv-probe";
    create_function(
        &router,
        name,
        "python3.12",
        &[("index.py", PUTENV_PROBE.as_bytes().to_vec())],
        json!({ "Environment": { "Variables": { "PROBE_CONFIGURED": "from-the-configuration" } } }),
    )
    .await;
    let Some(document) = answered(&router, name, "a handler that writes both ways").await else {
        return;
    };
    let child: Value = serde_json::from_str(
        document["child"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .trim_start_matches('\u{feff}'),
    )
    .unwrap_or_else(|error| {
        panic!("expected the child to write one document, got {document} ({error})")
    });
    assert_eq!(
        json!({
            "handler_put": document["handler_put"].clone(),
            "handler_mapped": document["handler_mapped"].clone(),
            "handler_configured": document["handler_configured"].clone(),
            "environment_size": document["environment_size"].clone(),
            "child_status": document["child_status"].clone(),
        }),
        json!({
            // `os.putenv` "doesn't update os.environ", so the mapping holds nothing for it.
            "handler_put": Value::Null,
            "handler_mapped": "written-through-the-mapping",
            "handler_configured": "from-the-configuration",
            "environment_size": true,
            "child_status": 0,
        }),
        "expected the mapping to hold everything but the variable `putenv` wrote, got \
         {document}"
    );
    assert_eq!(
        child,
        json!({
            // A child inherits the PROCESS environment, which is where that variable went.
            "put": "written-by-putenv",
            "mapped": "written-through-the-mapping",
            "configured": "from-the-configuration",
        }),
        "expected the child to inherit the process environment, got {child} (errors \
         {})",
        document["child_errors"]
    );
}

/// RULE: every file a LAYER carries is extracted under the layer root whatever its bytes are, so
/// a handler reads an entry its layer ships — a module, a text file, a packed asset that is no
/// text at all — at its own path under that root, and a `stat` of one reports the size it really
/// has.
///
/// The rows differ along what the entry IS, which is what the rule generalises over: text an
/// engine can load, text it cannot, bytes that decode to no text at all, and a path nested
/// below the root — and the layer carries far more entries than the handful it is read for,
/// because a dependency layer is thousands of files and every one of them is extracted.
#[tokio::test]
async fn a_layers_content_is_served_under_the_layer_root_whatever_its_bytes_are() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    // Bytes that decode to no text at all, which is what a packed asset is made of.
    let packed: Vec<u8> = (0..=255u8).cycle().take(4096).collect();
    let mut entries: Vec<(String, Vec<u8>)> = vec![
        (
            "nodejs/node_modules/held/index.js".to_string(),
            b"module.exports = 7;\n".to_vec(),
        ),
        ("nodejs/held.json".to_string(), br#"{"held":true}"#.to_vec()),
        (
            "nodejs/notes.txt".to_string(),
            b"a file the engine cannot load\n".to_vec(),
        ),
        ("nodejs/blob.bin".to_string(), packed.clone()),
        ("share/nested/deep/blob.bin".to_string(), packed.clone()),
    ];
    // ... and the rest of a dependency layer beside them, which is what makes the entries above
    // ones the environment has to find among many rather than its whole content.
    for index in 0..BESIDE_THEM {
        entries.push((
            format!("nodejs/node_modules/beside/part-{index}.json"),
            format!(r#"{{"part":{index}}}"#).into_bytes(),
        ));
    }
    let held: Vec<(&str, Vec<u8>)> = entries
        .iter()
        .map(|(path, bytes)| (path.as_str(), bytes.clone()))
        .collect();
    let layer = publish_layer(&router, "sandbox-layer-content", "nodejs22.x", &held).await;
    let name = "sandbox-layer-probe";
    create_function(
        &router,
        name,
        "nodejs22.x",
        &[("index.js", LAYER_PROBE.as_bytes().to_vec())],
        json!({ "Layers": [layer] }),
    )
    .await;
    let Some(document) = answered(&router, name, "a layer of mixed entries").await else {
        return;
    };
    let packed_size = packed.len();
    assert_eq!(
        document,
        json!({
            "module": 7,
            "json": true,
            "text": "a file the engine cannot load",
            "blob_size": packed_size,
            "blob_first": 0,
            "blob_last": 255,
            "nested_size": packed_size,
            "listing": ["blob.bin", "held.json", "node_modules", "notes.txt"],
        }),
        "expected every entry of the layer to be a file under the layer root, got {document}"
    );
}

/// How many further entries the layer of the row above carries beside the handful it is read
/// for: a dependency layer is a tree of many small files, and "Lambda extracts the layer
/// contents into the `/opt` directory" — all of it — so the entries the handler names are ones
/// the environment finds among many.
const BESIDE_THEM: usize = 2_000;

/// The probe that reads the layer's content back: a module it loads, a text file it reads and
/// the packed asset beside them.
const LAYER_PROBE: &str = r#"
'use strict';
const fs = require('fs');

exports.handler = async () => {
    const blob = fs.readFileSync('/opt/nodejs/blob.bin');
    const nested = fs.statSync('/opt/share/nested/deep/blob.bin');
    const listing = fs.readdirSync('/opt/nodejs');
    listing.sort();
    return {
        module: require('/opt/nodejs/node_modules/held/index.js'),
        json: JSON.parse(fs.readFileSync('/opt/nodejs/held.json', 'utf8')).held,
        text: fs.readFileSync('/opt/nodejs/notes.txt', 'utf8').trim(),
        blob_size: blob.length,
        blob_first: blob[0],
        blob_last: blob[blob.length - 1],
        nested_size: nested.size,
        listing: listing,
    };
};
"#;

/// RULE: an INIT phase that FAILED reports itself in the function's log — the record that states
/// what the phase spent, that it ended in error and the class the platform reports the failure
/// under — whichever way the initialization failed, and the invocation is answered the error
/// document of that failure.
///
/// The rows differ along HOW the phase failed, which is what the rule generalises over: a module
/// whose own body raises (the package's own exception class), a module the runtime cannot import
/// at all, and a module that does not define the configured entry point.
#[tokio::test]
async fn a_failed_initialization_reports_itself_in_the_functions_log() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    // (case, the module the package ships, the class the error document names)
    let rows: &[(&str, &str, &str)] = &[
        (
            "a module whose own body raises",
            "raise RuntimeError('the package refused to initialise')\n\n\ndef handler(e, c):\n    return {}\n",
            "RuntimeError",
        ),
        (
            "a module that cannot be imported at all",
            "import a_module_this_package_does_not_ship\n\n\ndef handler(e, c):\n    return {}\n",
            "Runtime.ImportModuleError",
        ),
        (
            "a module with no entry point of that name",
            "def another_name(event, context):\n    return {}\n",
            "Runtime.HandlerNotFound",
        ),
    ];
    for (index, (case, source, class)) in rows.iter().enumerate() {
        let name = format!("sandbox-init-failure-{index}");
        create_function(
            &router,
            &name,
            "python3.12",
            &[("index.py", source.as_bytes().to_vec())],
            json!({}),
        )
        .await;
        let answer = invoke(&router, &name).await;
        if is_host_bound(answer.status, &answer.text()) {
            continue;
        }
        assert_eq!(
            answer.header("x-amz-function-error").as_deref(),
            Some("Unhandled"),
            "case {case}: an initialization that failed answers the error document of that \
             failure, got {}",
            answer.text()
        );
        assert_eq!(
            answer.json()["errorType"],
            json!(class),
            "case {case}: expected the error document to name {class}, got {}",
            answer.text()
        );
        let tail = answer.tail();
        let reported: Vec<&str> = tail
            .lines()
            .filter(|line| line.starts_with("INIT_REPORT"))
            .collect();
        assert_eq!(
            reported.len(),
            1,
            "case {case}: expected exactly one record of the init phase in the log, got \
             {reported:?} in:\n{tail}"
        );
        let record = reported[0];
        assert!(
            record.contains("\tStatus: error"),
            "case {case}: expected the record of the phase to state it ended in error, got \
             {record:?}"
        );
        assert!(
            record.contains("\tError Type: "),
            "case {case}: expected the record of the phase to name the class of the failure, \
             got {record:?}"
        );
        assert!(
            record.contains("\tPhase: init"),
            "case {case}: expected the record to name the phase it is of, got {record:?}"
        );
    }
}

/// The probe that WAITS: it reports what it was told it had left before and after a wait of the
/// span the event names.
const WAIT_PROBE: &str = r#"
import time


def handler(event, context):
    before = context.get_remaining_time_in_millis()
    time.sleep(event["seconds"])
    after = context.get_remaining_time_in_millis()
    return {"before": before, "after": after, "fell": before - after}
"#;

/// RULE: a WAIT the handler asks for is the handler's own time and is charged to the span its
/// function's `Timeout` allows it IN FULL, so what the handler is told it has left falls by the
/// whole span it asked for and the record that closes the run states that span as the duration
/// the run took.
///
/// The rows differ along the span asked for, which is what the rule generalises over: a wait
/// well inside what this host waits out, and one past it — the case where the span the run is
/// charged and the span this host really spent are different numbers.
#[tokio::test]
async fn a_wait_the_handler_asks_for_is_charged_to_its_timeout_in_full() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "sandbox-wait-probe";
    create_function(
        &router,
        name,
        "python3.12",
        &[("index.py", WAIT_PROBE.as_bytes().to_vec())],
        json!({}),
    )
    .await;
    // (case, the seconds the handler waits for)
    let rows: &[(&str, u64)] = &[
        ("a wait this host waits out in full", 2),
        ("a wait longer than this host waits out", 25),
    ];
    for (case, seconds) in rows {
        let asked_ms = seconds * 1_000;
        let answer = call(
            &router,
            "POST",
            &format!("{FUNCTIONS_URI}/{name}/invocations"),
            format!(r#"{{"seconds":{seconds}}}"#).as_bytes(),
            &[("x-amz-log-type", "Tail")],
        )
        .await;
        if is_host_bound(answer.status, &answer.text()) {
            continue;
        }
        assert_eq!(
            answer.header("x-amz-function-error"),
            None,
            "case {case}: a handler that waits inside its `Timeout` runs to its end, got {}",
            answer.text()
        );
        let document = answer.json();
        let fell = document["fell"].as_i64().unwrap_or_default();
        assert!(
            fell >= i64::try_from(asked_ms).unwrap_or(i64::MAX) - 1,
            "case {case}: expected what the handler is told it has left to fall by the whole \
             {asked_ms} ms it waited for, got {fell} in {document}"
        );
        let tail = answer.tail();
        let duration_ms = report_duration_ms(&tail);
        assert!(
            duration_ms >= asked_ms as f64,
            "case {case}: expected the run's report to state a duration of at least the \
             {asked_ms} ms the handler waited for, got {duration_ms} in:\n{tail}"
        );
    }
}

/// The milliseconds the `REPORT` record of `tail` states the run took.
fn report_duration_ms(tail: &str) -> f64 {
    for line in tail.lines() {
        if !line.starts_with("REPORT") {
            continue;
        }
        for field in line.split('\t') {
            if let Some(stated) = field.trim().strip_prefix("Duration: ") {
                return stated
                    .trim_end_matches(" ms")
                    .trim()
                    .parse::<f64>()
                    .unwrap_or_default();
            }
        }
    }
    0.0
}
