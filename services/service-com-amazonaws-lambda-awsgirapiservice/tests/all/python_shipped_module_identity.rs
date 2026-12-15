// SPDX-License-Identifier: CC0-1.0

//! The IDENTITY between the copy of a module a function SHIPS and the module that runs, end to
//! end over the wire: `PublishLayerVersion`, `CreateFunction` with a deployment package that
//! vendors a library of its own, and `Invoke`.
//!
//! RULE: a module a mount of the function's own files ships — the deployment package at the task
//! root, a layer's content under the layer root — is the module the runtime IMPORTS AND RUNS
//! under that name, including under a name the runtime's own library also holds. So everything
//! the handler reads off it is what THAT copy's own source produced when it ran: the file it was
//! resolved from, the version it states for itself, and any other name its module-level code
//! defines. The runtime's own library serves a name only where no mount ships a module for it.
//!
//! Each shipped copy COMPUTES what it reports, from parts its own source holds, so a row whose
//! value came back could only have come back from that copy's own code having run — a module
//! announced at the shipped copy's path while another module's body ran reports the other
//! body's values and fails here.
//!
//! The rows differ along what the rule generalises over: WHICH mount ships the copy (the
//! deployment package, a layer under the layer root's own import directory), WHICH module it is
//! (the two halves of the AWS SDK, the HTTP client and the query language the same installation
//! carries, a module the runtime supplies nothing under), WHICH version the copy states for
//! itself, and HOW MUCH WORK the copy's own import is — a copy whose import reaches hundreds of
//! modules and megabytes of source is driven to completion rather than abandoned part-way for
//! another copy.
//!
//! The suite RUNS handlers, so it takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{await_function_active, call, router_on};
use crate::invoke_request_id::{is_host_bound, one_invocation_stream_at_a_time};
use crate::node_invoke_run::package;

/// Where `CreateFunction` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `PublishLayerVersion` is bound.
const LAYERS_URI: &str = "/2018-10-31/layers";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The `Runtime` every function of this suite is configured with.
const RUNTIME: &str = "python3.13";

/// The directory the deployment package is mounted at.
const TASK_ROOT: &str = "/var/task";

/// The directory a layer's content is extracted under.
const LAYER_ROOT: &str = "/opt";

/// The directory of the layer root a `python3.x` runtime puts on its import path, which is
/// where a layer ships a package for it.
const LAYER_IMPORT_DIRECTORY: &str = "python";

/// How many times a row re-drives its invocation while the answer reports one of this test
/// binary's own host bounds rather than a run.
const HOST_BOUND_ATTEMPTS: usize = 4;

/// How many modules the shipped copy of the row that carries them imports before it reports
/// itself, and how large each of them is.
///
/// Far more source than a fraction of the initialization's span buys on any host: the import is
/// driven to completion, so the row's answer says the whole of it ran and the shipped copy
/// reported itself afterwards.
const CHAIN_MODULES: usize = 120;

/// See [`CHAIN_MODULES`].
const CHAIN_MODULE_BYTES: usize = 8 * 1024;

/// The handler every function of this suite runs: it imports each module the row names and
/// reports what that module says about itself.
const HANDLER_SOURCE: &str = r#"
import importlib


def handler(event, context):
    report = {}
    for name in event["report"]:
        module = importlib.import_module(name)
        report[name] = {
            "file": getattr(module, "__file__", None),
            "version": getattr(module, "__version__", None),
            "identity": getattr(module, "IDENTITY", None),
        }
    return report
"#;

/// The source of one module a function ships: it COMPUTES the version it states from the parts
/// its own source holds, and names itself with it, so the two values the handler reads back are
/// values only this body can produce.
fn shipped_source(version: &str) -> String {
    let parts: Vec<String> = version
        .split('.')
        .map(|part| format!("\"{part}\""))
        .collect();
    format!(
        "\"\"\"A copy of this library the function itself ships.\"\"\"\n\
         \n\
         _PARTS = ({},)\n\
         __version__ = \".\".join(_PARTS)\n\
         IDENTITY = \"shipped \" + __version__ + \" as \" + __name__\n",
        parts.join(", ")
    )
}

/// What the handler must read back off a module shipped at `file` with `version`.
fn shipped_report(file: &str, name: &str, version: &str) -> Value {
    json!({
        "file": file,
        "version": version,
        "identity": format!("shipped {version} as {name}"),
    })
}

/// The modules one shipped copy imports before it reports itself: a package whose own body
/// imports every module of it, each carrying enough source that the whole of it is a
/// substantial import rather than a token one — the breadth a published library's own import
/// has.
fn chain_modules() -> Vec<(String, String)> {
    let mut package = String::new();
    let mut entries = Vec::new();
    for index in 0..CHAIN_MODULES {
        package.push_str(&format!("import deep.part{index}\n"));
        let mut source = String::new();
        while source.len() < CHAIN_MODULE_BYTES {
            source.push_str(&format!(
                "def step_{}_{index}(value):\n    return value + {index}\n",
                source.len()
            ));
        }
        entries.push((format!("deep/part{index}.py"), source));
    }
    entries.insert(0, ("deep/__init__.py".to_string(), package));
    entries
}

/// One row: the function it creates, what its package and its layer ship, and what each module
/// the handler reports must say about itself.
struct Row {
    case: &'static str,
    /// The function's name.
    name: &'static str,
    /// The entries of its deployment package, beside the handler's own module.
    package: Vec<(String, String)>,
    /// The entries of a layer the function carries, when the row ships one there.
    layer: Vec<(String, String)>,
    /// What the handler reports, and what each of those modules must say about itself.
    reported: Map<String, Value>,
}

/// One row of a function that VENDORS its copies in the deployment package: each `(module,
/// version)` is shipped at the package's own root, which is the task root in the environment.
fn vendored(case: &'static str, name: &'static str, shipped: &[(&str, &str)]) -> Row {
    let mut package = Vec::new();
    let mut reported = Map::new();
    for (module, version) in shipped {
        package.push((
            format!("{module}/__init__.py"),
            shipped_source(version),
        ));
        reported.insert(
            (*module).to_string(),
            shipped_report(
                &format!("{TASK_ROOT}/{module}/__init__.py"),
                module,
                version,
            ),
        );
    }
    Row {
        case,
        name,
        package,
        layer: Vec::new(),
        reported,
    }
}

/// The catalog.
fn rows() -> Vec<Row> {
    let mut rows = vec![
        // The two halves of the AWS SDK, vendored beside the handler: the documented way a
        // function pins the SDK version it runs with.
        vendored(
            "the SDK vendored at the root of the deployment package",
            "shipped-identity-vendored",
            &[("boto3", "2.41.9"), ("botocore", "2.41.8")],
        ),
        // Other names of the same installation the runtime also supplies, with versions of
        // their own.
        vendored(
            "the HTTP client and the query language of the same installation, vendored",
            "shipped-identity-installation",
            &[("urllib3", "3.7.0"), ("jmespath", "1.11.2")],
        ),
        // A module the runtime supplies nothing under, which the rule leaves alone: it is the
        // package's own module and it reports the package's own values.
        vendored(
            "a module of the package's own, which the runtime supplies nothing under",
            "shipped-identity-own",
            &[("helpers", "0.4.1")],
        ),
    ];

    // The same SDK delivered in a LAYER instead, under the layer root's import directory.
    let layer_version = "4.2.3";
    let mut layer_reported = Map::new();
    layer_reported.insert(
        "boto3".to_string(),
        shipped_report(
            &format!("{LAYER_ROOT}/{LAYER_IMPORT_DIRECTORY}/boto3/__init__.py"),
            "boto3",
            layer_version,
        ),
    );
    rows.push(Row {
        case: "the SDK delivered in a layer, under the layer root's import directory",
        name: "shipped-identity-layer",
        package: Vec::new(),
        layer: vec![(
            format!("{LAYER_IMPORT_DIRECTORY}/boto3/__init__.py"),
            shipped_source(layer_version),
        )],
        reported: layer_reported,
    });

    // A vendored copy whose own import reaches hundreds of modules before it reports itself:
    // the import is driven to completion, so what the handler reads is still the shipped copy's
    // own.
    let chained_version = "5.0.12";
    let mut chained = vec![(
        "boto3/__init__.py".to_string(),
        format!("import deep\n\n{}", shipped_source(chained_version)),
    )];
    chained.extend(chain_modules());
    let mut chained_reported = Map::new();
    chained_reported.insert(
        "boto3".to_string(),
        shipped_report(
            &format!("{TASK_ROOT}/boto3/__init__.py"),
            "boto3",
            chained_version,
        ),
    );
    rows.push(Row {
        case: "a vendored copy whose own import reaches hundreds of modules",
        name: "shipped-identity-chained",
        package: chained,
        layer: Vec::new(),
        reported: chained_reported,
    });
    rows
}

/// The base64 an archive holding `entries` travels as, which is what a `ZipFile` member
/// carries.
fn zip_file(entries: &[(String, String)]) -> String {
    let borrowed: Vec<(&str, &str)> = entries
        .iter()
        .map(|(path, source)| (path.as_str(), source.as_str()))
        .collect();
    base64::engine::general_purpose::STANDARD.encode(package(&borrowed))
}

/// Publish one layer version holding `entries`, answering its version ARN.
async fn publish_layer(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    entries: &[(String, String)],
) -> String {
    let published = call(
        router,
        "POST",
        &format!("{LAYERS_URI}/{name}/versions"),
        &json!({
            "Content": { "ZipFile": zip_file(entries) },
            "CompatibleRuntimes": [RUNTIME],
        }),
    )
    .await;
    assert_eq!(
        published.status,
        201,
        "case {case:?}: expected PublishLayerVersion to answer 201, got {} {}",
        published.status,
        published.text()
    );
    published.json()["LayerVersionArn"]
        .as_str()
        .expect("the published version's ARN")
        .to_string()
}

/// Create the function one row describes, with the handler's own module beside whatever the row
/// ships.
async fn create_function(router: &MultiServiceRouter, row: &Row) {
    let mut entries = vec![("index.py".to_string(), HANDLER_SOURCE.to_string())];
    entries.extend(row.package.iter().cloned());
    let layers: Vec<String> = if row.layer.is_empty() {
        vec![]
    } else {
        vec![publish_layer(router, row.case, row.name, &row.layer).await]
    };
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": row.name,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": "index.handler",
            "Timeout": 30,
            "MemorySize": 2048,
            "Layers": layers,
            "Code": { "ZipFile": zip_file(&entries) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {:?}: expected CreateFunction to answer 201, got {} {}",
        row.case,
        created.status,
        created.text()
    );
}

/// What one row's invocation answered, or `None` when the run was ended by a bound this whole
/// test binary shares rather than by anything the row asked for.
async fn answered(router: &MultiServiceRouter, row: &Row) -> Option<Value> {
    let event = json!({ "report": row.reported.keys().collect::<Vec<_>>() });
    let uri = format!("{FUNCTIONS_URI}/{}/invocations", row.name);
    let mut answer = call(router, "POST", &uri, &event).await;
    for _ in 1..HOST_BOUND_ATTEMPTS {
        if !is_host_bound(answer.status, &answer.text()) {
            break;
        }
        answer = call(router, "POST", &uri, &event).await;
    }
    if is_host_bound(answer.status, &answer.text()) {
        return None;
    }
    assert_eq!(
        answer.status,
        200,
        "case {:?}: expected HTTP 200 from Invoke, got {} {}",
        row.case,
        answer.status,
        answer.text()
    );
    let failed = answer.header("x-amz-function-error");
    assert_eq!(
        failed, None,
        "case {:?}: expected the handler to run to completion, got {failed:?} with {}",
        row.case,
        answer.text()
    );
    Some(answer.json())
}

/// Every row, driven end to end: each function's handler imports what its row ships and reports
/// what the module it got says about itself.
#[tokio::test]
async fn a_module_a_function_ships_is_the_module_that_runs() {
    let _stream = one_invocation_stream_at_a_time().await;
    let case = "a function shipping a copy of a library of its own";
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    let rows = rows();
    // Every function is created first, so the provisioning spans of all of them run together
    // rather than one after another.
    for row in &rows {
        create_function(&router, row).await;
    }
    let mut read = 0_usize;
    for row in &rows {
        await_function_active(&router, row.case, row.name).await;
        let Some(payload) = answered(&router, row).await else {
            continue;
        };
        read += 1;
        for (module, expected) in &row.reported {
            assert_eq!(
                payload[module], *expected,
                "case {:?}: expected {module} to report {expected}, got {payload}",
                row.case
            );
        }
    }
    assert_eq!(
        read,
        rows.len(),
        "case {case:?}: expected every row to be answered by a run, got {read} of {}",
        rows.len()
    );
}
