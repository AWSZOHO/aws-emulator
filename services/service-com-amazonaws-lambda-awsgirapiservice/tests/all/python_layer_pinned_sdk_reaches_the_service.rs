// SPDX-License-Identifier: CC0-1.0

//! A `python3.x` function whose LAYER ships its own copy of the AWS SDK, driven end to end over
//! the wire: Lambda, IAM and the token service on ONE engine, `PublishLayerVersion` for the layer
//! that carries the pinned copy, `CreateFunction` for the function that mounts it, the wait for
//! `State` `Active`, and the `Invoke` whose handler calls the token service with that copy.
//!
//! RULE: a module a mount of the function's own files ships under a name the runtime's own
//! library also holds is the module an import resolves — the deployment package at the task root
//! first, then the import directories of the layer root in the order a managed runtime's
//! `sys.path` lists them, then the runtime's own directory — and the copy so resolved is the one
//! that RUNS: a layer that pins its own SDK shadows the bundled one, and the calls that copy makes
//! still reach the service at the SDK's default regional endpoint, answered by that service and
//! signed as the session of the function's execution role. So the whole sequence — publish,
//! create, activate, invoke, answer — completes and returns the service's own answer rather than
//! leaving the caller with a call that never comes back.
//!
//! The rows differ along what the rule generalises over: whether the function ships a copy at all,
//! WHICH mount ships it (a layer's version-independent directory, the site-packages directory of
//! the runtime's own version, the deployment package), how many layers ship one, and which
//! directory of one layer ships it when two do — while every row makes the same call and must be
//! answered by the token service itself.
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

/// Where `CreateFunction` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `PublishLayerVersion` is bound.
const LAYERS_URI: &str = "/2018-10-31/layers";

/// The Region every request below is signed for, and the Region a client built with no endpoint
/// of its own addresses its calls in.
const REGION: &str = "us-east-1";

/// The `Runtime` every function of this suite is configured with.
const RUNTIME: &str = "python3.12";

/// The execution role every function of this suite runs as, held by this account's own IAM so a
/// session of it can be minted for the run.
const ROLE_NAME: &str = "layer-pinned-sdk-exec";

/// The `Timeout` every function carries, in seconds: sized the way the sibling suites that RUN
/// handlers size theirs, to cover this test binary's own scheduling rather than the handler's
/// work.
const FUNCTION_TIMEOUT_SECONDS: i64 = 25;

/// How many times a row re-drives its invocation while the answer reports one of this test
/// binary's own host bounds rather than a run.
const HOST_BOUND_ATTEMPTS: usize = 4;

/// The directory the deployment package is mounted at.
const TASK_ROOT: &str = "/var/task";

/// The directory the function's layers are extracted under.
const LAYER_ROOT: &str = "/opt";

/// The directory the runtime keeps its own modules under, which is where the SDK it bundles is
/// reported from when no mount of the function's files ships a copy.
const RUNTIME_ROOT: &str = "/var/runtime";

/// The version-independent import directory of the layer root.
const LAYER_PYTHON: &str = "python";

/// The site-packages import directory of the layer root for the runtime's OWN version, which is
/// the directory a `pip install -t` of a dependency layer writes into and the one a managed
/// runtime lists FIRST of the two.
fn layer_site_packages() -> String {
    format!("{LAYER_PYTHON}/lib/{RUNTIME}/site-packages")
}

/// The handler every function of this suite runs: it imports the SDK at module scope, builds a
/// token-service client with it, and reports WHICH copy of the SDK it imported, WHERE that client
/// addresses its calls, and what the token service answered.
const HANDLER_SOURCE: &str = r#"
import boto3


def handler(event, context):
    client = boto3.client("sts")
    identity = client.get_caller_identity()
    return {
        "sdk_file": boto3.__file__,
        "sdk_version": boto3.__version__,
        "endpoint": client.meta.endpoint_url,
        "identity": identity["Arn"],
        "account": identity["Account"],
    }
"#;

/// The upper half of a PINNED copy of the SDK, as a caller ships one in a layer or in its own
/// deployment package: the facade a handler calls (`boto3.client`) over the session below, under
/// the version the caller pinned.
///
/// `pub(crate)` so the sibling suite that ships this same copy inside a WHOLE vendored
/// installation ([`crate::python_layer_vendored_distribution`]) drives one copy of it rather
/// than a second.
pub(crate) fn pinned_init(version: &str) -> String {
    format!(
        r#"
"""The SDK's upper half, as a caller ships a pinned copy of it."""

from boto3.session import Session

__version__ = "{version}"

_DEFAULT_SESSION = None


def setup_default_session(**kwargs):
    global _DEFAULT_SESSION
    _DEFAULT_SESSION = Session(**kwargs)


def _get_default_session():
    if _DEFAULT_SESSION is None:
        setup_default_session()
    return _DEFAULT_SESSION


def client(*args, **kwargs):
    return _get_default_session().client(*args, **kwargs)
"#
    )
}

/// That copy's session, which builds its clients through the SDK's own lower half — the half the
/// caller did not pin, and so the runtime's.
pub(crate) const PINNED_SESSION: &str = r#"
"""The session a pinned client is built from, over the lower half the runtime supplies."""

from botocore.session import get_session


class Session:
    def __init__(self, region_name=None, **_ignored):
        self._session = get_session()
        self._region_name = region_name

    def client(self, service_name, region_name=None, **kwargs):
        return self._session.create_client(
            service_name, region_name=region_name or self._region_name, **kwargs
        )
"#;

/// The entries one pinned copy ships, under the mount directory `root` (`""` for a mount's own
/// directory, which is where the deployment package's own modules sit).
pub(crate) fn pinned_entries(root: &str, version: &str) -> Vec<(String, String)> {
    let prefix = if root.is_empty() {
        String::new()
    } else {
        format!("{root}/")
    };
    vec![
        (
            format!("{prefix}boto3/__init__.py"),
            pinned_init(version),
        ),
        (
            format!("{prefix}boto3/session.py"),
            PINNED_SESSION.to_string(),
        ),
    ]
}

/// WHICH mount the copy the handler imported came from, which decides the file it reports.
enum Resolved {
    /// The runtime's own bundled SDK, which serves the name only where no mount of the function's
    /// files ships a module for it.
    Runtime,
    /// One directory of the layer root.
    Layer(String),
    /// The function's own deployment package, which precedes every layer.
    Package,
}

impl Resolved {
    /// The file the handler must report `boto3` was imported from.
    fn file(&self) -> String {
        match self {
            Self::Runtime => format!("{RUNTIME_ROOT}/boto3/__init__.py"),
            Self::Layer(root) => format!("{LAYER_ROOT}/{root}/boto3/__init__.py"),
            Self::Package => format!("{TASK_ROOT}/boto3/__init__.py"),
        }
    }
}

/// One row: the function it creates, which of its mounts ship a pinned copy, and the copy its
/// handler must end up importing.
struct Row {
    case: &'static str,
    /// The function's name, which is also the session name its calls are signed under.
    name: &'static str,
    /// One entry per LAYER the function mounts, in the order it mounts them: the directories of
    /// that layer which ship a copy, each with the version that copy reports.
    layers: Vec<Vec<(String, &'static str)>>,
    /// The version of the copy the function's own deployment package ships, when it ships one.
    package: Option<&'static str>,
    /// The mount the imported copy must come from.
    resolved: Resolved,
    /// The version that copy reports, or `None` where the copy is the runtime's own bundled SDK
    /// — whose version is the runtime's to state, so the row asserts only that it is none of the
    /// versions a caller pinned here.
    version: Option<&'static str>,
}

/// The catalog.
fn rows() -> Vec<Row> {
    let site_packages = layer_site_packages();
    vec![
        Row {
            case: "a function that ships no copy of its own",
            name: "pinned-sdk-none",
            layers: vec![],
            package: None,
            resolved: Resolved::Runtime,
            version: None,
        },
        Row {
            case: "a layer pinning the SDK in the version-independent directory",
            name: "pinned-sdk-layer",
            layers: vec![vec![(LAYER_PYTHON.to_string(), "1.40.0")]],
            package: None,
            resolved: Resolved::Layer(LAYER_PYTHON.to_string()),
            version: Some("1.40.0"),
        },
        Row {
            // One layer shipping a copy in BOTH of the layer root's import directories: the
            // site-packages directory of the runtime's own version is the one listed first, so
            // its copy is the one imported.
            case: "one layer shipping a copy in both import directories of the layer root",
            name: "pinned-sdk-site-packages",
            layers: vec![vec![
                (LAYER_PYTHON.to_string(), "1.39.0"),
                (site_packages.clone(), "1.41.0"),
            ]],
            package: None,
            resolved: Resolved::Layer(site_packages),
            version: Some("1.41.0"),
        },
        Row {
            // Layers are mounted over one another at the same root in the order the function
            // lists them, so the copy of the layer mounted LAST is the one that is there.
            case: "two layers pinning the SDK at the same path",
            name: "pinned-sdk-two-layers",
            layers: vec![
                vec![(LAYER_PYTHON.to_string(), "1.42.0")],
                vec![(LAYER_PYTHON.to_string(), "1.43.0")],
            ],
            package: None,
            resolved: Resolved::Layer(LAYER_PYTHON.to_string()),
            version: Some("1.43.0"),
        },
        Row {
            case: "a deployment package pinning the SDK over a layer that pins one too",
            name: "pinned-sdk-package",
            layers: vec![vec![(LAYER_PYTHON.to_string(), "1.44.0")]],
            package: Some("1.45.0"),
            resolved: Resolved::Package,
            version: Some("1.45.0"),
        },
    ]
}

/// Every version a row pins, which is what the row reading the runtime's OWN bundled SDK asserts
/// its version is none of.
fn pinned_versions(rows: &[Row]) -> Vec<&'static str> {
    rows.iter()
        .flat_map(|row| {
            row.layers
                .iter()
                .flatten()
                .map(|(_root, version)| *version)
                .chain(row.package)
        })
        .collect()
}

/// The base64 an archive holding `entries` travels as, which is what a `ZipFile` member carries.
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
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the published version's ARN, got {}",
                published.text()
            )
        })
        .to_string()
}

/// Publish this row's layers and create its function, running the handler above as `role_arn`.
async fn create_function(router: &MultiServiceRouter, row: &Row, role_arn: &str) {
    let mut layers = Vec::new();
    for (index, directories) in row.layers.iter().enumerate() {
        let entries: Vec<(String, String)> = directories
            .iter()
            .flat_map(|(root, version)| pinned_entries(root, version))
            .collect();
        let name = format!("{}-{index}", row.name);
        layers.push(publish_layer(router, row.case, &name, &entries).await);
    }
    let mut entries = vec![("index.py".to_string(), HANDLER_SOURCE.to_string())];
    if let Some(version) = row.package {
        entries.extend(pinned_entries("", version));
    }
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
    let uri = format!("{FUNCTIONS_URI}/{}/invocations", row.name);
    let event = json!({});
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

/// RULE: the copy of the SDK a mount of the function's files ships is the copy that runs, and the
/// calls it makes reach the service at the SDK's default regional endpoint as the session of the
/// function's execution role.
#[tokio::test]
async fn a_layer_pinning_its_own_sdk_still_reaches_the_service_it_calls() {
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
    let pinned = pinned_versions(&rows);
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
        let Some(payload) = answered(&router, row).await else {
            continue;
        };
        read += 1;
        // WHICH copy ran: the file is the mount's own, and the version is the one that copy
        // states.
        assert_eq!(
            payload["sdk_file"].as_str(),
            Some(row.resolved.file().as_str()),
            "case {:?}: expected the SDK to be imported from {}, got {payload}",
            row.case,
            row.resolved.file()
        );
        match row.version {
            Some(version) => assert_eq!(
                payload["sdk_version"].as_str(),
                Some(version),
                "case {:?}: expected the pinned copy's own version {version:?}, got {payload}",
                row.case
            ),
            None => {
                let reported = payload["sdk_version"].as_str().unwrap_or_default();
                assert!(
                    !reported.is_empty() && !pinned.contains(&reported),
                    "case {:?}: expected the runtime's own bundled version, got {payload}",
                    row.case
                );
            }
        }
        // And that the call that copy made was SERVED: addressed at the service's default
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
