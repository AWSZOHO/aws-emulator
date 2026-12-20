// SPDX-License-Identifier: CC0-1.0

//! A `python3.x` function whose LAYER carries a WHOLE vendored SDK installation — hundreds of
//! modules across several distributions, the way a `pip install -t python/` of the SDK writes one
//! — driven end to end over the wire: Lambda, IAM and the token service on ONE engine,
//! `PublishLayerVersion` for that installation, `CreateFunction` for the function that mounts it,
//! the wait for `State` `Active`, and the `Invoke` whose handler imports from the layer and calls
//! the token service.
//!
//! RULE: the import directories of the layer root are mounted ahead of the runtime's own library
//! however many entries the layer holds, and each step of the sequence a function with such a
//! layer is built by — publish, create, activate, invoke — ANSWERS: so the copy of a package the
//! vendored installation ships is the module that is imported and run, reported at its own path
//! under the layer root, and the call that copy makes is answered by the service itself, signed
//! as the session of the function's execution role. A layer is not slow enough, or large enough,
//! to leave the caller with a call that never comes back.
//!
//! The rows differ along what the rule generalises over: HOW MANY entries the published layer
//! holds — one small pinned copy, an installation of a few dozen modules, and one of several
//! hundred across nested subpackages — while every row imports from the same depths of the tree
//! and makes the same call.
//!
//! The sibling suite [`crate::python_layer_pinned_sdk_reaches_the_service`] spans the other
//! dimension of the same rule — WHICH mount of the function's files ships the copy — and this one
//! ships its pinned copy with that suite's own entries rather than a second copy of them.
//!
//! The suite RUNS handlers, so it takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{await_function_active, call, router_on};
use crate::handler_bedrock_agent_sdk::{allow, execution_role};
use crate::handler_s3_object_access::session_arn;
use crate::invoke_request_id::{is_host_bound, one_invocation_stream_at_a_time};
use crate::node_invoke_run::package;
use crate::python_layer_pinned_sdk_reaches_the_service::pinned_entries;

/// Where `CreateFunction` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `PublishLayerVersion` is bound.
const LAYERS_URI: &str = "/2018-10-31/layers";

/// The Region every request below is signed for, and the Region a client built with no endpoint
/// of its own addresses its calls in.
const REGION: &str = "us-east-1";

/// The `Runtime` every function of this suite is configured with: the current `python3.x`
/// release, which is the runtime a caller that vendors its own SDK installation ships against
/// and a different one from the sibling suite's, so the two together read the rule on both.
const RUNTIME: &str = "python3.13";

/// The execution role every function of this suite runs as, held by this account's own IAM so a
/// session of it can be minted for the run.
const ROLE_NAME: &str = "layer-vendored-distribution-exec";

/// The `Timeout` every function carries, in seconds: sized the way the sibling suites that RUN
/// handlers size theirs, to cover this test binary's own scheduling rather than the handler's
/// work.
const FUNCTION_TIMEOUT_SECONDS: i64 = 25;

/// How many times a row re-drives its invocation while the answer reports one of this test
/// binary's own host bounds rather than a run.
const HOST_BOUND_ATTEMPTS: usize = 4;

/// The directory the function's layers are extracted under.
const LAYER_ROOT: &str = "/opt";

/// The version-independent import directory of the layer root, which is the directory a vendored
/// installation under `python/` lands in.
const LAYER_PYTHON: &str = "python";

/// The version the pinned copy of the SDK in every row reports, which is a caller's to choose and
/// is none of the runtime's own.
const PINNED_VERSION: &str = "1.40.0";

/// The DISTRIBUTIONS a vendored installation of the SDK holds beside the SDK's own two packages,
/// each a package with modules of its own.
///
/// Source: the distributions the SDK's installation requires, named in the module documentation
/// of `state::execution::aws_sdk_guest` — the managed transfer library the SDK's own Amazon S3
/// customizations import, the query language its data-driven interfaces are written over, and the
/// HTTP client it is built on.
const DISTRIBUTIONS: &[&str] = &["s3transfer", "jmespath", "urllib3"];

/// The nested subpackage each of those distributions ships, so a row's tree is more than one
/// directory deep.
const SUBPACKAGE: &str = "internal";

/// The single-module distribution such an installation also holds: one module file rather than a
/// package directory, which is how that distribution is installed.
const SINGLE_MODULE: &str = "six";

/// One module of the vendored tree: it reports its own dotted name, so the handler can tell WHICH
/// copy of it ran.
fn module_source(name: &str) -> String {
    format!("NAME = \"{name}\"\n")
}

/// The installation metadata a `pip install -t` writes beside a distribution's package: content of
/// the layer that is no module of it, carried so a row's archive holds what a real installation's
/// does.
fn dist_info(distribution: &str) -> String {
    format!("Metadata-Version: 2.1\nName: {distribution}\nVersion: {PINNED_VERSION}\n")
}

/// The entries one row's layer carries: the pinned copy of the SDK, then `modules` modules in each
/// package of each vendored distribution, their nested subpackages, the single-module
/// distribution, and each distribution's installation metadata.
fn vendored_entries(modules: usize) -> Vec<(String, String)> {
    let prefix = format!("{LAYER_PYTHON}/");
    let mut entries = pinned_entries(LAYER_PYTHON, PINNED_VERSION);
    for distribution in DISTRIBUTIONS {
        for directory in [String::new(), format!("/{SUBPACKAGE}")] {
            let package_path = format!("{distribution}{directory}");
            let dotted = package_path.replace('/', ".");
            entries.push((
                format!("{prefix}{package_path}/__init__.py"),
                module_source(&dotted),
            ));
            for index in 0..modules {
                entries.push((
                    format!("{prefix}{package_path}/module{index}.py"),
                    module_source(&format!("{dotted}.module{index}")),
                ));
            }
        }
        entries.push((
            format!("{prefix}{distribution}-{PINNED_VERSION}.dist-info/METADATA"),
            dist_info(distribution),
        ));
    }
    entries.push((
        format!("{prefix}{SINGLE_MODULE}.py"),
        module_source(SINGLE_MODULE),
    ));
    entries
}

/// One module the handler imports out of the tree, and whether it is a package (whose file is its
/// `__init__.py`) or a single module file.
struct Sample {
    dotted: String,
    is_package: bool,
}

impl Sample {
    /// The file the handler must report that module was imported from: its own path under the
    /// layer root's version-independent import directory.
    fn file(&self) -> String {
        let path = self.dotted.replace('.', "/");
        let tail = if self.is_package {
            "/__init__.py"
        } else {
            ".py"
        };
        format!("{LAYER_ROOT}/{LAYER_PYTHON}/{path}{tail}")
    }
}

/// The modules a row imports out of its own tree: every distribution's package and its nested
/// subpackage, the FIRST and the LAST module of each of those directories, and the
/// single-module distribution — so a row reads the shallowest and the deepest entry of the tree
/// it published and the entries at both ends of each directory.
fn samples(modules: usize) -> Vec<Sample> {
    let mut sampled = Vec::new();
    for distribution in DISTRIBUTIONS {
        for directory in [String::new(), format!(".{SUBPACKAGE}")] {
            let dotted = format!("{distribution}{directory}");
            sampled.push(Sample {
                dotted: dotted.clone(),
                is_package: true,
            });
            for index in [0, modules.saturating_sub(1)] {
                if modules == 0 {
                    break;
                }
                sampled.push(Sample {
                    dotted: format!("{dotted}.module{index}"),
                    is_package: false,
                });
            }
        }
    }
    sampled.push(Sample {
        dotted: SINGLE_MODULE.to_string(),
        is_package: false,
    });
    sampled
}

/// One row: how many modules each directory of its vendored tree holds, and the names it is
/// created under.
struct Row {
    case: &'static str,
    /// The function's name, which is also the session name its calls are signed under, and the
    /// stem of its layer's name.
    name: &'static str,
    /// How many modules each package directory of the vendored tree holds.
    modules: usize,
}

/// The catalog: the same installation at three sizes, from a pinned copy alone to one of several
/// hundred entries.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a layer holding the pinned copy alone",
            name: "vendored-distribution-small",
            modules: 0,
        },
        Row {
            case: "a layer holding an installation of a few dozen modules",
            name: "vendored-distribution-medium",
            modules: 8,
        },
        Row {
            case: "a layer holding an installation of several hundred modules",
            name: "vendored-distribution-whole",
            modules: 100,
        },
    ]
}

/// The handler every function of this suite runs: it imports the pinned SDK at module scope,
/// imports each module the event names out of the layer, builds a token-service client with the
/// pinned copy and reports what every one of them resolved to.
const HANDLER_SOURCE: &str = r#"
import importlib

import boto3


def _imported(name):
    """What the module `name` resolved to, or the NAME of the error importing it raised."""
    try:
        module = importlib.import_module(name)
    except BaseException as error:
        return {"error": type(error).__name__}
    return {
        "file": getattr(module, "__file__", None),
        "name": getattr(module, "NAME", None),
    }


def handler(event, context):
    client = boto3.client("sts")
    identity = client.get_caller_identity()
    return {
        "sdk_file": boto3.__file__,
        "sdk_version": boto3.__version__,
        "endpoint": client.meta.endpoint_url,
        "identity": identity["Arn"],
        "account": identity["Account"],
        "modules": {name: _imported(name) for name in event["modules"]},
    }
"#;

/// The base64 an archive holding `entries` travels as, which is what a `ZipFile` member carries.
fn zip_file(entries: &[(String, String)]) -> String {
    let borrowed: Vec<(&str, &str)> = entries
        .iter()
        .map(|(path, source)| (path.as_str(), source.as_str()))
        .collect();
    base64::engine::general_purpose::STANDARD.encode(package(&borrowed))
}

/// Publish this row's layer, answering its version ARN.
async fn publish_layer(router: &MultiServiceRouter, row: &Row) -> String {
    let entries = vendored_entries(row.modules);
    let published = call(
        router,
        "POST",
        &format!("{LAYERS_URI}/{}/versions", row.name),
        &json!({
            "Content": { "ZipFile": zip_file(&entries) },
            "CompatibleRuntimes": [RUNTIME],
        }),
    )
    .await;
    assert_eq!(
        published.status,
        201,
        "case {:?}: expected PublishLayerVersion to answer 201 for a layer of {} entries, got {} {}",
        row.case,
        entries.len(),
        published.status,
        published.text()
    );
    published.json()["LayerVersionArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: expected the published version's ARN, got {}",
                row.case,
                published.text()
            )
        })
        .to_string()
}

/// Publish this row's layer and create its function, running the handler above as `role_arn`.
async fn create_function(router: &MultiServiceRouter, row: &Row, role_arn: &str) {
    let layer = publish_layer(router, row).await;
    let entries = vec![("index.py".to_string(), HANDLER_SOURCE.to_string())];
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": row.name,
            "Role": role_arn,
            "Runtime": RUNTIME,
            "Handler": "index.handler",
            "Timeout": FUNCTION_TIMEOUT_SECONDS,
            "MemorySize": 512,
            "Layers": [layer],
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
async fn answered(router: &MultiServiceRouter, row: &Row, sampled: &[Sample]) -> Option<Value> {
    let uri = format!("{FUNCTIONS_URI}/{}/invocations", row.name);
    let event = json!({
        "modules": sampled
            .iter()
            .map(|sample| sample.dotted.clone())
            .collect::<Vec<_>>(),
    });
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
    let payload = answer.json();
    assert_eq!(
        answer.header("x-amz-function-error"),
        None,
        "case {:?}: expected the handler's own result, got a function error with {payload}",
        row.case
    );
    Some(payload)
}

/// RULE: a layer carrying a whole vendored installation publishes, mounts and answers — its copies
/// win over the runtime's own library at every depth of the tree, and the call the pinned SDK makes
/// is answered by the service as the session of the function's execution role.
#[tokio::test]
async fn a_layer_carrying_a_whole_vendored_installation_publishes_mounts_and_answers() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = router_on(&engine);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );

    // The role every function runs as, written with IAM's own operations so the session a run's
    // calls are signed as is minted of the record IAM holds.
    let role = execution_role(
        &router,
        ROLE_NAME,
        &allow(&["logs:CreateLogStream", "logs:PutLogEvents"]),
    )
    .await;

    let rows = rows();
    // Every function is created first, so the provisioning spans the clock owes run down together
    // rather than one after another.
    for row in &rows {
        create_function(&router, row, &role).await;
    }

    let account = engine::emulator_account_id();
    // The endpoint the SDK addresses a client built with none of its own at: the called service's
    // own regional endpoint.
    let default_endpoint = format!("https://sts.{REGION}.amazonaws.com");
    let mut read = 0_usize;
    for row in &rows {
        await_function_active(&router, row.case, row.name).await;
        let sampled = samples(row.modules);
        let Some(payload) = answered(&router, row, &sampled).await else {
            continue;
        };
        read += 1;
        // The pinned copy of the SDK is the one that ran: its own file under the layer root, and
        // the version the caller pinned rather than the runtime's.
        let sdk_file = format!("{LAYER_ROOT}/{LAYER_PYTHON}/boto3/__init__.py");
        assert_eq!(
            payload["sdk_file"].as_str(),
            Some(sdk_file.as_str()),
            "case {:?}: expected the SDK to be imported from {sdk_file}, got {payload}",
            row.case
        );
        assert_eq!(
            payload["sdk_version"].as_str(),
            Some(PINNED_VERSION),
            "case {:?}: expected the pinned copy's own version {PINNED_VERSION:?}, got {payload}",
            row.case
        );
        // Every module sampled out of the vendored tree imported, from the layer's own path, and
        // is the copy the layer shipped.
        for sample in &sampled {
            let imported = &payload["modules"][&sample.dotted];
            assert_eq!(
                imported["file"].as_str(),
                Some(sample.file().as_str()),
                "case {:?}: expected {:?} to be imported from {}, got {imported}",
                row.case,
                sample.dotted,
                sample.file()
            );
            assert_eq!(
                imported["name"].as_str(),
                Some(sample.dotted.as_str()),
                "case {:?}: expected the layer's own copy of {:?} to have run, got {imported}",
                row.case,
                sample.dotted
            );
        }
        // And that the call the pinned copy made was SERVED: addressed at the service's default
        // regional endpoint, answered by the token service, and signed as the session of the
        // function's execution role.
        assert_eq!(
            payload["endpoint"].as_str(),
            Some(default_endpoint.as_str()),
            "case {:?}: expected the call to be addressed at {default_endpoint}, got {payload}",
            row.case
        );
        assert_eq!(
            payload["identity"].as_str(),
            Some(session_arn(ROLE_NAME, row.name).as_str()),
            "case {:?}: expected the token service to report the session named for the function, \
             got {payload}",
            row.case
        );
        assert_eq!(
            payload["account"].as_str(),
            Some(account),
            "case {:?}: expected the account the token service serves, got {payload}",
            row.case
        );
    }
    assert!(
        read > 0,
        "expected at least one row to be answered by a run, got {read}: every invocation \
         reported a bound this whole test binary shares, so nothing of the rule was read"
    );
}
