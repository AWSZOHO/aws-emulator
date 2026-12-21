// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the MOUNTS of a `python3.x` execution environment whose layer ships a
//! VENDORED package tree: `PublishLayerVersion` (`POST
//! /2018-10-31/layers/{LayerName}/versions`) then `CreateFunction` with that layer and `Invoke`
//! (`POST /2015-03-31/functions/{FunctionName}/invocations`) over the router.
//!
//! The rule under test: an execution environment's filesystem and import path hold exactly the
//! entries the function's mounts carry, and the archives behind them are read ONCE — so what a
//! handler resolves, reads and lists is the same whether its layer ships one entry or the
//! thousands a vendored SDK is made of, and a layer's own copy of a package the runtime bundles
//! is the copy that is imported.
//!
//! Every row drives real HTTP requests through the router, and the rows differ along what the
//! rule generalises over: how many entries the layer's archive holds (one package, a few dozen
//! entries, and the thousands of a vendored SDK tree), with the same probe surface in each — a
//! package and the data file it ships, a module nested several directories deep, a namespace
//! package nobody shipped an `__init__.py` for, a directory listing, a name no mount holds at
//! all, and a copy of the SDK the runtime itself bundles.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::ACTIVATION_DELAY;
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::invoke_request_id::{is_host_bound, one_invocation_stream_at_a_time};
use crate::node_invoke_run::package;

/// Where `CreateFunction` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `PublishLayerVersion` is bound.
const LAYERS_URI: &str = "/2018-10-31/layers";

/// A SigV4 credential scope naming this service's signing name (`lambda`) in `us-east-1`.
/// Nothing in it is verified: the harness turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/lambda/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The `Runtime` every function of this suite is configured with.
const RUNTIME: &str = "python3.12";

/// How long past a due instant this suite waits before calling. The transition is owed by the
/// CLOCK, so nothing here sleeps on the emulator's behalf.
const SLACK: Duration = Duration::from_millis(150);

/// The `Timeout` every function this suite creates carries, in seconds. Sized the way the
/// sibling suites that RUN handlers size theirs: it has to cover this test binary's own
/// scheduling, not the handler's work.
const FUNCTION_TIMEOUT_SECONDS: i32 = 25;

/// How many times a row re-drives its invocation while the answer reports one of this test
/// binary's own host bounds rather than a run.
const HOST_BOUND_ATTEMPTS: usize = 4;

/// The text of the data file the layer's own package ships beside its module.
const TABLE: &str = "id,total\n1,42\n";

/// The version the layer's own copy of the SDK reports, which is the copy a handler importing
/// it has to be given.
const VENDORED_VERSION: &str = "1.40.0";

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
}

/// One service mounted on its own engine, reached the way the production router reaches it.
fn router_on(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router
}

/// Dispatch one request.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &[u8]) -> Answer {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.us-east-1.amazonaws.com{uri}"))
        .header("host", "lambda.us-east-1.amazonaws.com")
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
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

/// The entries one row's layer ships: the probe surface every row shares, and `filler` entries
/// beside it — the modules and the data files of a vendored tree, which is what makes one
/// archive hold the thousands of entries a whole SDK is made of.
fn layer_entries(filler: usize) -> Vec<(String, String)> {
    let mut entries: Vec<(String, String)> = vec![
        (
            "python/vendored/__init__.py".to_string(),
            format!("__version__ = '{VENDORED_VERSION}'\nNAME = 'vendored'\n"),
        ),
        (
            "python/vendored/data/table.csv".to_string(),
            TABLE.to_string(),
        ),
        (
            "python/vendored/deep/__init__.py".to_string(),
            String::from("WHERE = 'deep'\n"),
        ),
        ("python/vendored/deep/a/__init__.py".to_string(), String::new()),
        (
            "python/vendored/deep/a/b/__init__.py".to_string(),
            String::new(),
        ),
        (
            "python/vendored/deep/a/b/mod.py".to_string(),
            String::from("WHERE = 'the nested module'\n"),
        ),
        // A package nobody shipped an `__init__.py` for, at any level: the import system makes
        // one out of the directories the mount holds under that name.
        (
            "python/namespaced/pkg/mod.py".to_string(),
            String::from("WHERE = 'the namespace package'\n"),
        ),
        // The layer's own copy of the SDK the runtime bundles.
        (
            "python/boto3/__init__.py".to_string(),
            format!("__version__ = '{VENDORED_VERSION}'\n"),
        ),
    ];
    for index in 0..filler {
        entries.push((
            format!("python/filler/mod{index}.py"),
            format!("VALUE = {index}\n"),
        ));
        entries.push((
            format!("python/filler/data/entry{index}.json"),
            format!("{{\"value\": {index}}}\n"),
        ));
    }
    entries
}

/// The base64 an archive holding `entries` travels as, which is what a `ZipFile` member
/// carries.
fn zip_file(entries: &[(&str, &str)]) -> String {
    base64::engine::general_purpose::STANDARD.encode(package(entries))
}

/// Publish one layer version holding `entries`, answering its version ARN.
async fn publish_layer(
    router: &MultiServiceRouter,
    name: &str,
    entries: &[(&str, &str)],
) -> String {
    let published = call(
        router,
        "POST",
        &format!("{LAYERS_URI}/{name}/versions"),
        &serde_json::to_vec(&json!({
            "Content": { "ZipFile": zip_file(entries) },
            "CompatibleRuntimes": [RUNTIME],
        }))
        .expect("the publish body serializes"),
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

/// Create a `python3.12` function with the layer `layer` names, and wait out the provisioning
/// window the create documents.
async fn create_function(router: &MultiServiceRouter, name: &str, layer: &str) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &serde_json::to_vec(&json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": "index.handler",
            "Timeout": FUNCTION_TIMEOUT_SECONDS,
            "MemorySize": 512,
            "Layers": [layer],
            "Code": { "ZipFile": zip_file(&[("index.py", PROBE_SOURCE)]) },
        }))
        .expect("the create body serializes"),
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

/// One `Invoke` request on the function `name` names.
async fn invoke_once(router: &MultiServiceRouter, name: &str) -> Answer {
    call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/invocations"),
        b"{}",
    )
    .await
}

/// What one case answered, or `None` when the run was ended by a bound this whole test binary
/// shares rather than by anything the case asked for.
async fn answered(router: &MultiServiceRouter, name: &str, case: &str) -> Option<Value> {
    let mut answer = invoke_once(router, name).await;
    for _ in 1..HOST_BOUND_ATTEMPTS {
        if !is_host_bound(answer.status, &answer.text()) {
            break;
        }
        answer = invoke_once(router, name).await;
    }
    if is_host_bound(answer.status, &answer.text()) {
        return None;
    }
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: expected 200, got {} {}",
        answer.status,
        answer.text()
    );
    let failure = answer.header("x-amz-function-error");
    assert_eq!(
        failure, None,
        "case {case:?}: the handler catches each failed import itself, so the invocation \
         carries no function error, got {failure:?} with {}",
        answer.text()
    );
    Some(answer.json())
}

/// RULE: what the mounts of an execution environment hold — the modules its import path
/// resolves, the files its filesystem serves and the names a directory of it lists — is the
/// same whatever NUMBER of entries the function's layers ship, so a layer that vendors a whole
/// package tree is served exactly as a layer of one file is.
///
/// The rows differ along that number alone, and every one of them drives a real publish, create
/// and invoke.
#[tokio::test]
async fn a_python_run_reads_its_mounts_however_many_entries_they_hold() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    // (the case, how many filler module/data pairs the layer ships beside the probe surface)
    let rows: &[(&str, usize)] = &[
        ("a layer of one package", 0),
        ("a layer of a few dozen entries", 24),
        ("a layer that vendors a whole package tree", 1_000),
    ];
    let mut read = 0usize;
    for (case, filler) in rows {
        let owned = layer_entries(*filler);
        let entries: Vec<(&str, &str)> = owned
            .iter()
            .map(|(path, source)| (path.as_str(), source.as_str()))
            .collect();
        let name = format!("vendored-{filler}");
        let layer = publish_layer(&router, &name, &entries).await;
        create_function(&router, &name, &layer).await;
        let Some(document) = answered(&router, &name, case).await else {
            continue;
        };
        read += 1;
        let expected = json!({
            // The layer's own package, at its own path under the layer root, with what that
            // package defines.
            "vendored": "vendored",
            "vendored_file": "/opt/python/vendored/__init__.py",
            "vendored_version": VENDORED_VERSION,
            // A module several directories deep inside it, and the file the package ships
            // beside its modules.
            "nested": "the nested module",
            "nested_file": "/opt/python/vendored/deep/a/b/mod.py",
            "table": TABLE,
            // A package nobody shipped an `__init__.py` for is a package all the same.
            "namespaced": "the namespace package",
            "namespaced_file": "/opt/python/namespaced/pkg/mod.py",
            // The FILESYSTEM of the environment over those same entries: the directories the
            // mount holds, the file in one of them, and what a listing of a directory names.
            "is_directory": true,
            "is_file": true,
            "listed": ["__init__.py", "data", "deep"],
            // A name no mount holds at all is importable from nowhere.
            "absent": "ModuleNotFoundError",
            // The layer's own copy of a package the runtime bundles is the copy that is
            // imported: `boto3` resolves to the layer's own file and reports the version that
            // copy defines, and what the runtime's own copy carries is not merged into it.
            "sdk_file": "/opt/python/boto3/__init__.py",
            "sdk_version": VENDORED_VERSION,
            "sdk_has_client": false,
        });
        assert_eq!(
            document, expected,
            "case {case:?}: expected the same mounts whatever the layer's entry count, got \
             {document}"
        );
    }
    assert!(
        read > 0,
        "expected at least one row to be answered by a run, got {read}: every invocation \
         reported a bound this whole test binary shares, so nothing of the rule was read"
    );
}

/// The probe every row drives: its handler imports each name the rule is about and reads each
/// path of the mount, so a failed import is a value of the answer rather than a failed
/// invocation.
const PROBE_SOURCE: &str = r#"
import importlib
import os


def _refused(call):
    """What `call` answered, or the NAME of the error it raised."""
    try:
        return call()
    except BaseException as error:
        return type(error).__name__


def _attribute(name, attribute):
    """The attribute `attribute` of the module `name`, importing it first."""
    return getattr(importlib.import_module(name), attribute)


def handler(event, context):
    import boto3

    return {
        "vendored": _refused(lambda: _attribute("vendored", "NAME")),
        "vendored_file": _refused(lambda: _attribute("vendored", "__file__")),
        "vendored_version": _refused(lambda: _attribute("vendored", "__version__")),
        "nested": _refused(lambda: _attribute("vendored.deep.a.b.mod", "WHERE")),
        "nested_file": _refused(lambda: _attribute("vendored.deep.a.b.mod", "__file__")),
        "table": _refused(lambda: open("/opt/python/vendored/data/table.csv").read()),
        "namespaced": _refused(lambda: _attribute("namespaced.pkg.mod", "WHERE")),
        "namespaced_file": _refused(lambda: _attribute("namespaced.pkg.mod", "__file__")),
        "is_directory": os.path.isdir("/opt/python/vendored/data"),
        "is_file": os.path.isfile("/opt/python/vendored/data/table.csv"),
        "listed": sorted(os.listdir("/opt/python/vendored")),
        "absent": _refused(lambda: _attribute("nothing_ships_this", "WHERE")),
        "sdk_file": boto3.__file__,
        "sdk_version": getattr(boto3, "__version__", None),
        "sdk_has_client": hasattr(boto3, "client"),
    }
"#;
