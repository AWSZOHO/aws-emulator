// SPDX-License-Identifier: CC0-1.0

//! What a codegen job's RUN publishes, end to end over HTTP.
//!
//! The rule under test: when the clock makes a started codegen job's transition due, the
//! job settles to the terminal status its code generation run earned. A run that generated
//! the project ends `succeeded` and reports that outcome — the status document saying what
//! the run did, an `asset` whose `downloadUrl` is an address of THIS emulator that serves
//! the archive the run generated, and the `dependencies` the generated project needs, each
//! at the version the job's render configuration pinned for it where it pinned one. A run
//! the generator reported errors from ends `failed`, reports those errors in the same
//! document, and publishes neither an asset nor a dependency list, because there is no
//! project code to download or to name the packages of.
//!
//! The members are the read-only ones `CodegenJob` declares — `status`, `statusMessage`,
//! `asset` and `dependencies` (`smithy_query(query="shape",
//! shape="CodegenJob,CodegenJobAsset,CodegenDependency")`) — and `CodegenJobStatus` is
//! `["in_progress", "failed", "succeeded"]`.
//!
//! Every case drives the CLOCK rather than waiting for it: the instant the job's transition
//! is owed from is carried into the past in the store, so the next call that reaches the
//! record materialises the transition, and what a case asserts is the outcome rather than
//! how fast the host runs.

use std::collections::BTreeSet;
use std::io::Read as _;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::state::service_state;
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_AMPLIFYUIBUILDER: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/amplifyuibuilder/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The app and backend environment every case addresses. `AppId` is
/// `@length(min: 1, max: 20)` with pattern `^d[a-z0-9]+$`.
const APP_ID: &str = "d1234abcd";
const ENVIRONMENT: &str = "staging";

/// The `CodegenJobStatus` values, spelled out independently of the crate's own constants:
/// `smithy_query(query="shape", shape="CodegenJobStatus")` — `["in_progress", "failed",
/// "succeeded"]`.
const IN_PROGRESS: &str = "in_progress";
const FAILED: &str = "failed";
const SUCCEEDED: &str = "succeeded";

/// The status document a job whose run generated the project reports: the fixed outcome
/// text, and the codegen errors that run produced — none, for a run that generated it.
const FINISHED_JOB_MESSAGE: &str = r#"{"message":"Finished job","codegenErrors":[]}"#;

/// The base this emulator publishes its addresses on while it is not served.
const EMULATOR_BASE: &str = smithy_server_runtime::UNSERVED_URL_BASE;

/// The query fields a SigV4 query-presigned address carries, so a case can tell an address
/// this emulator signed from a bare path.
const PRESIGNING_QUERY_FIELDS: &[&str] = &[
    "X-Amz-Algorithm",
    "X-Amz-Credential",
    "X-Amz-Date",
    "X-Amz-Expires",
    "X-Amz-Signature",
];

/// What the published archive is served as.
const ARCHIVE_MEDIA_TYPE: &str = "application/zip";

/// Where in the project a generated module sits.
const PROJECT_DIRECTORY: &str = "src/ui-components";

/// One emulator, with a handle on the engine the service's store lives in.
struct Probed {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

fn probed_emulator() -> Probed {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    Probed { router, engine }
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The id the answer carries, or the empty string.
    fn id(&self) -> String {
        self.body["id"].as_str().unwrap_or_default().to_string()
    }

    /// The `status` member, or the empty string.
    fn job_status(&self) -> String {
        self.body["status"].as_str().unwrap_or_default().to_string()
    }

    /// One member as the wire carries it; `Value::Null` for a member the answer does not
    /// carry at all.
    fn member(&self, name: &str) -> Value {
        self.body.get(name).cloned().unwrap_or(Value::Null)
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "amplifyuibuilder.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_AMPLIFYUIBUILDER);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// One answer to following an address the emulator published: the status, the media type
/// and the bytes.
struct Followed {
    status: u16,
    media_type: String,
    body: Bytes,
}

/// Follow a published address exactly as a client does: the request carries no credential
/// of its own, because the address carries its own.
async fn follow(router: &MultiServiceRouter, method: &str, url: &str) -> Followed {
    let request = ::http::Request::builder()
        .method(method)
        .uri(url)
        .body(Bytes::new())
        .expect("a published address is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let media_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    Followed {
        status,
        media_type,
        body: response.into_body(),
    }
}

fn jobs_uri() -> String {
    format!("/app/{APP_ID}/environment/{ENVIRONMENT}/codegen-jobs")
}

async fn start(router: &MultiServiceRouter, data: Value) -> Answer {
    call(router, "POST", &jobs_uri(), Some(data)).await
}

async fn get_job(router: &MultiServiceRouter, id: &str) -> Answer {
    call(router, "GET", &format!("{}/{id}", jobs_uri()), None).await
}

async fn create_component(router: &MultiServiceRouter, data: Value) -> Answer {
    let uri = format!("/app/{APP_ID}/environment/{ENVIRONMENT}/components");
    call(router, "POST", &uri, Some(data)).await
}

async fn create_form(router: &MultiServiceRouter, data: Value) -> Answer {
    let uri = format!("/app/{APP_ID}/environment/{ENVIRONMENT}/forms");
    call(router, "POST", &uri, Some(data)).await
}

async fn create_theme(router: &MultiServiceRouter, data: Value) -> Answer {
    let uri = format!("/app/{APP_ID}/environment/{ENVIRONMENT}/themes");
    call(router, "POST", &uri, Some(data)).await
}

/// The six members `CreateComponentData` requires.
fn component(name: &str, component_type: &str) -> Value {
    json!({
        "name": name,
        "componentType": component_type,
        "properties": {},
        "variants": [],
        "overrides": {},
        "bindingProperties": {},
    })
}

/// The seven members `CreateFormData` requires.
fn form(name: &str) -> Value {
    json!({
        "name": name,
        "formActionType": "create",
        "dataType": {"dataSourceType": "DataStore", "dataTypeName": "Post"},
        "fields": {},
        "style": {},
        "sectionalElements": {},
        "schemaVersion": "1.0",
    })
}

/// Carry the instant the clock owes a job its terminal status from into the past, in the
/// store, so the next call that reaches the record materialises the transition. The clock
/// is DRIVEN rather than waited for, which keeps a case about the outcome of the run and
/// not about how fast the host runs.
fn make_the_transition_due(probed: &Probed, case: &str, id: &str) {
    let state =
        service_state(&*probed.engine).expect("the in-memory engine carries this service's store");
    let mut store = state.lock();
    let job = store
        .codegen_job_mut(APP_ID, ENVIRONMENT, id)
        .unwrap_or_else(|| panic!("case {case:?}: the store holds codegen job {id}"));
    assert!(
        job.next_status_due.is_some(),
        "case {case:?}: a started job owes a transition, got {:?}",
        job.status
    );
    job.next_status_due = Some(SystemTime::now() - Duration::from_secs(1));
}

/// Start a job, make its transition due and read it back: the settled job, as its own
/// reader reports it.
async fn settled_job(probed: &Probed, case: &str, data: Value) -> Answer {
    let started = start(&probed.router, data).await;
    assert_eq!(
        started.status, 200,
        "case {case:?}: StartCodegenJob must answer 200, got {} with {:?}",
        started.status, started.body
    );
    assert_eq!(
        started.job_status(),
        IN_PROGRESS,
        "case {case:?}: a started job is still running, so it must report {IN_PROGRESS:?}, \
         got {:?}",
        started.body["status"]
    );
    let id = started.id();
    make_the_transition_due(probed, case, &id);
    let settled = get_job(&probed.router, &id).await;
    assert_eq!(
        settled.status, 200,
        "case {case:?}: GetCodegenJob must answer 200, got {} with {:?}",
        settled.status, settled.body
    );
    settled
}

/// The entry names one published archive holds.
fn archive_entries(case: &str, archive: &Bytes) -> BTreeSet<String> {
    let mut read = ::zip::ZipArchive::new(::std::io::Cursor::new(archive.to_vec()))
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the published artifact must be a zip archive: {error}")
        });
    (0..read.len())
        .map(|index| {
            let entry = read.by_index(index).unwrap_or_else(|error| {
                panic!("case {case:?}: entry {index} of the archive must be readable: {error}")
            });
            let name = entry.name().unwrap_or_else(|error| {
                panic!("case {case:?}: entry {index} of the archive must carry a name: {error}")
            });
            name.to_string()
        })
        .collect()
}

/// The source of one entry of a published archive.
fn archive_entry_source(case: &str, archive: &Bytes, path: &str) -> String {
    let mut read = ::zip::ZipArchive::new(::std::io::Cursor::new(archive.to_vec()))
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the published artifact must be a zip archive: {error}")
        });
    let mut entry = read
        .by_name(path)
        .unwrap_or_else(|error| panic!("case {case:?}: the archive must hold {path}: {error}"));
    let mut source = String::new();
    entry
        .read_to_string(&mut source)
        .unwrap_or_else(|error| panic!("case {case:?}: {path} must be text: {error}"));
    source
}

/// Follow the address a settled job published and answer the archive it leads to, after the
/// two properties every such address has: it is an address of THIS emulator, presigned so
/// it can be followed with no `Authorization` header of its own.
async fn published_archive(probed: &Probed, case: &str, settled: &Answer) -> Bytes {
    let url = settled.body["asset"]["downloadUrl"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: a {SUCCEEDED:?} job publishes the address its artifact is \
                 downloaded from, got {:?}",
                settled.member("asset")
            )
        })
        .to_string();
    assert!(
        url.starts_with(EMULATOR_BASE),
        "case {case:?}: the asset must be published on the base this emulator publishes \
         ({EMULATOR_BASE}), got {url:?}"
    );
    for field in PRESIGNING_QUERY_FIELDS {
        assert!(
            url.contains(field),
            "case {case:?}: the asset address must be presigned, and carries no {field}: \
             got {url:?}"
        );
    }
    let followed = follow(&probed.router, "GET", &url).await;
    assert_eq!(
        followed.status, 200,
        "case {case:?}: a GET of the published asset ({url:?}) must be answered by this \
         emulator, got HTTP {} with {:?}",
        followed.status,
        String::from_utf8_lossy(&followed.body)
    );
    assert_eq!(
        followed.media_type, ARCHIVE_MEDIA_TYPE,
        "case {case:?}: the published artifact is read as {ARCHIVE_MEDIA_TYPE}, got {:?}",
        followed.media_type
    );
    assert!(
        !followed.body.is_empty(),
        "case {case:?}: the published address must lead to the archive the run generated, \
         got an empty body"
    );
    followed.body
}

/// What one case fills the app environment with, what it starts, and which modules the run
/// must then have generated.
struct Case {
    what: &'static str,
    /// The components created before the job is started.
    components: Vec<(&'static str, &'static str)>,
    /// The forms created before the job is started.
    forms: Vec<&'static str>,
    /// The themes created before the job is started.
    themes: Vec<&'static str>,
    /// The `StartCodegenJobData` the job is started with.
    data: Value,
    /// The entries the published archive must hold.
    entries: Vec<String>,
}

/// One module path inside the project.
fn module(name: &str, extension: &str) -> String {
    format!("{PROJECT_DIRECTORY}/{name}.{extension}")
}

/// The cases the rule is asserted over. The rows differ along what the rule generalises
/// over: how much the app environment holds and of which kinds, which script the render
/// configuration names, whether it asks for type declarations, and whether it pins
/// dependency versions.
fn cases() -> Vec<Case> {
    vec![
        Case {
            what: "an empty app environment, and the smallest configuration the model admits",
            components: Vec::new(),
            forms: Vec::new(),
            themes: Vec::new(),
            data: json!({"renderConfig": {"react": {}}}),
            entries: vec![module("index", "jsx")],
        },
        Case {
            what: "one component",
            components: vec![("Hero", "View")],
            forms: Vec::new(),
            themes: Vec::new(),
            data: json!({"renderConfig": {"react": {}}}),
            entries: vec![module("Hero", "jsx"), module("index", "jsx")],
        },
        Case {
            what: "two components, a form and a theme, rendered as TypeScript with \
                   declarations",
            components: vec![("Hero", "Flex"), ("Badge", "Badge")],
            forms: vec!["PostCreateForm"],
            themes: vec!["MyTheme"],
            data: json!({
                "renderConfig": {"react": {"script": "tsx", "renderTypeDeclarations": true}}
            }),
            entries: vec![
                module("Hero", "tsx"),
                module("Hero", "d.ts"),
                module("Badge", "tsx"),
                module("Badge", "d.ts"),
                module("PostCreateForm", "tsx"),
                module("PostCreateForm", "d.ts"),
                module("studioTheme", "tsx"),
                module("index", "tsx"),
            ],
        },
        Case {
            what: "a component, rendered as plain JavaScript",
            components: vec![("Hero", "View")],
            forms: Vec::new(),
            themes: Vec::new(),
            data: json!({"renderConfig": {"react": {"script": "js", "module": "esnext"}}}),
            entries: vec![module("Hero", "js"), module("index", "js")],
        },
        Case {
            what: "a configuration pinning dependency versions",
            components: Vec::new(),
            forms: Vec::new(),
            themes: Vec::new(),
            data: json!({
                "renderConfig": {"react": {"dependencies": {
                    "aws-amplify": "^5.3.0",
                    "@aws-amplify/ui-react-storage": "nightly",
                }}}
            }),
            entries: vec![module("index", "jsx")],
        },
    ]
}

/// A settled codegen job reports the outcome of its run: the success its generated project
/// earned, the document saying what the run did, the address the archive that run produced
/// is downloaded from, and the packages the generated project needs.
#[tokio::test]
async fn a_settled_codegen_job_publishes_the_project_its_run_generated() {
    for case in cases() {
        let Case {
            what,
            components,
            forms,
            themes,
            data,
            entries,
        } = case;
        let probed = probed_emulator();
        for (name, component_type) in &components {
            let created = create_component(&probed.router, component(name, component_type)).await;
            assert_eq!(
                created.status, 200,
                "case {what:?}: CreateComponent must answer 200, got {} with {:?}",
                created.status, created.body
            );
        }
        for name in &forms {
            let created = create_form(&probed.router, form(name)).await;
            assert_eq!(
                created.status, 200,
                "case {what:?}: CreateForm must answer 200, got {} with {:?}",
                created.status, created.body
            );
        }
        for name in &themes {
            let created =
                create_theme(&probed.router, json!({"name": name, "values": []})).await;
            assert_eq!(
                created.status, 200,
                "case {what:?}: CreateTheme must answer 200, got {} with {:?}",
                created.status, created.body
            );
        }

        let settled = settled_job(&probed, what, data).await;
        assert_eq!(
            settled.job_status(),
            SUCCEEDED,
            "case {what:?}: a run that generated the project must settle the job to \
             {SUCCEEDED:?}, got {:?} with {:?}",
            settled.body["status"],
            settled.member("statusMessage")
        );
        assert_eq!(
            settled.member("statusMessage"),
            json!(FINISHED_JOB_MESSAGE),
            "case {what:?}: a finished run reports {FINISHED_JOB_MESSAGE}, got {:?}",
            settled.member("statusMessage")
        );

        let archive = published_archive(&probed, what, &settled).await;
        let held = archive_entries(what, &archive);
        let expected: BTreeSet<String> = entries.iter().cloned().collect();
        assert_eq!(
            held, expected,
            "case {what:?}: the published archive must hold the modules the run generated, \
             expected {expected:?}, got {held:?}"
        );

        // The project is generated OUT OF the records this environment holds, so each
        // component's module renders that component's own element type and name.
        for (name, component_type) in &components {
            let extension = module_extension(&held, name);
            let source = archive_entry_source(what, &archive, &module(name, &extension));
            for expected in [
                format!("<{component_type}"),
                format!("export default function {name}"),
                format!("getOverrideProps(overrides, \"{name}\")"),
            ] {
                assert!(
                    source.contains(&expected),
                    "case {what:?}: the module generated for {name} must render {expected:?}, \
                     got {source:?}"
                );
            }
        }
    }
}

/// Which extension the module of `name` was written at, out of the entries the archive
/// holds.
fn module_extension(held: &BTreeSet<String>, name: &str) -> String {
    let prefix = format!("{PROJECT_DIRECTORY}/{name}.");
    held.iter()
        .filter_map(|entry| entry.strip_prefix(&prefix))
        .find(|extension| *extension != "d.ts")
        .unwrap_or_else(|| panic!("the archive holds a module for {name}, got {held:?}"))
        .to_string()
}

/// One dependency as a case expects it reported: the package, the version the project is
/// built against, and whether that version is a semantic-versioning requirement.
type ExpectedDependency = (&'static str, &'static str, bool);

/// One row of the dependency cases: what it is about, the data the job is started with,
/// and the entries it must report.
type DependencyCase = (&'static str, Value, Vec<ExpectedDependency>);

/// The dependency packages a settled job reports: every package of the service's catalog,
/// at the version the project is built against — the one the render configuration pinned
/// where it pinned one — with whether that version is a semantic-versioning requirement
/// read off the version itself.
#[tokio::test]
async fn a_settled_codegen_job_reports_the_packages_its_project_needs() {
    // Spelled out independently of the crate's own catalog: the packages AmplifyUIBuilder
    // reports for a React codegen job, with the versions the generated code is written
    // against and the reason each is needed.
    let catalog: &[(&str, &str, &str)] = &[
        (
            "@aws-amplify/ui-react",
            "^6.0.0",
            "Required to leverage Amplify UI primitives, and Amplify Studio component \
             helper functions.",
        ),
        ("aws-amplify", "^6.0.0", "Required to leverage DataStore."),
        (
            "@aws-amplify/ui-react-storage",
            "^3.0.0",
            "Required to leverage StorageManager.",
        ),
    ];

    // Rows differ in what the render configuration pins: nothing, one package at another
    // semantic version, and one package at a version that is not one at all.
    let cases: Vec<DependencyCase> = vec![
        (
            "no pinned versions",
            json!({"renderConfig": {"react": {}}}),
            catalog
                .iter()
                .map(|(name, version, _)| (*name, *version, true))
                .collect(),
        ),
        (
            "one package pinned to another semantic version",
            json!({"renderConfig": {"react": {"dependencies": {"aws-amplify": "^5.3.0"}}}}),
            vec![
                ("@aws-amplify/ui-react", "^6.0.0", true),
                ("aws-amplify", "^5.3.0", true),
                ("@aws-amplify/ui-react-storage", "^3.0.0", true),
            ],
        ),
        (
            "one package pinned to a version that is not semantic",
            json!({
                "renderConfig": {"react": {"dependencies": {
                    "@aws-amplify/ui-react-storage": "nightly",
                }}}
            }),
            vec![
                ("@aws-amplify/ui-react", "^6.0.0", true),
                ("aws-amplify", "^6.0.0", true),
                ("@aws-amplify/ui-react-storage", "nightly", false),
            ],
        ),
    ];

    for (case, data, expected) in cases {
        let probed = probed_emulator();
        let settled = settled_job(&probed, case, data).await;
        let reported = settled.member("dependencies");
        let expected: Value = expected
            .iter()
            .map(|(name, version, is_sem_ver)| {
                let reason = catalog
                    .iter()
                    .find(|(catalogued, _, _)| catalogued == name)
                    .map(|(_, _, reason)| *reason)
                    .unwrap_or_default();
                json!({
                    "name": name,
                    "supportedVersion": version,
                    "isSemVer": is_sem_ver,
                    "reason": reason,
                })
            })
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: the settled job must report the packages its project needs, \
             expected {expected:?}, got {reported:?}"
        );
    }
}

/// A run the generator could not generate the project from settles the job to the modelled
/// failure, reports the errors it produced in the same document, and publishes neither an
/// asset nor a dependency list.
///
/// Two records of one app environment that render to the same module cannot both be
/// written, so a component and a form of the same name is a project the generator reports
/// an error for — a component name identifies a component and a form name a form, so one
/// environment can hold both.
#[tokio::test]
async fn a_run_that_generated_no_project_fails_with_the_errors_it_produced() {
    let case = "a component and a form that render to one module";
    let probed = probed_emulator();
    let created = create_component(&probed.router, component("Hero", "View")).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateComponent must answer 200, got {} with {:?}",
        created.status, created.body
    );
    let created = create_form(&probed.router, form("Hero")).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateForm must answer 200, got {} with {:?}",
        created.status, created.body
    );

    let settled = settled_job(&probed, case, json!({"renderConfig": {"react": {}}})).await;
    assert_eq!(
        settled.job_status(),
        FAILED,
        "case {case:?}: a run the generator reported errors from must settle the job to \
         {FAILED:?}, got {:?} with {:?}",
        settled.body["status"],
        settled.member("statusMessage")
    );
    let reported: Value = settled
        .member("statusMessage")
        .as_str()
        .map(|message| {
            serde_json::from_str(message).unwrap_or_else(|error| {
                panic!("case {case:?}: the status message must be a document: {error}")
            })
        })
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: a settled job says what its run did, got {:?}",
                settled.member("statusMessage")
            )
        });
    let errors = reported["codegenErrors"].as_array().unwrap_or_else(|| {
        panic!("case {case:?}: the status message lists the run's codegen errors, got {reported:?}")
    });
    assert!(
        !errors.is_empty(),
        "case {case:?}: a failed run reports the errors it produced, got {reported:?}"
    );
    for member in ["asset", "dependencies"] {
        assert_eq!(
            settled.member(member),
            Value::Null,
            "case {case:?}: a run that generated no project publishes no {member}, got {:?}",
            settled.member(member)
        );
    }
}

/// The published address serves the archive and takes nothing: a `HEAD` answers the same
/// length with no body, and any method other than the read of a document is refused.
#[tokio::test]
async fn the_published_address_serves_the_archive_and_takes_no_writes() {
    let case = "the address a settled job published";
    let probed = probed_emulator();
    let settled = settled_job(&probed, case, json!({"renderConfig": {"react": {}}})).await;
    let archive = published_archive(&probed, case, &settled).await;
    let url = settled.body["asset"]["downloadUrl"]
        .as_str()
        .expect("the settled job published an address")
        .to_string();

    let head = follow(&probed.router, "HEAD", &url).await;
    assert_eq!(
        head.status, 200,
        "case {case:?}: a HEAD of the published address must answer 200, got {}",
        head.status
    );
    assert!(
        head.body.is_empty(),
        "case {case:?}: a HEAD answers no body, got {} bytes",
        head.body.len()
    );

    for method in ["PUT", "POST", "DELETE"] {
        let refused = follow(&probed.router, method, &url).await;
        assert_eq!(
            refused.status, 405,
            "case {case:?}: a {method} of the published address must be refused with 405, \
             got {} with {:?}",
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );
    }

    // And the archive is still the one the run generated: nothing the plane answered
    // changed it.
    let again = published_archive(&probed, case, &settled).await;
    assert_eq!(
        again, archive,
        "case {case:?}: the published address must keep leading to the same archive"
    );

    // An address of the same shape that names a job this emulator published nothing for
    // leads to nothing: the plane serves what the store holds, not whatever the path spells.
    let unpublished = url.replace(
        &settled.id(),
        "00000000-0000-4000-8000-000000000000",
    );
    let missed = follow(&probed.router, "GET", &unpublished).await;
    assert_eq!(
        missed.status, 404,
        "case {case:?}: an address naming a job that published no artifact must answer 404, \
         got {} with {:?}",
        missed.status,
        String::from_utf8_lossy(&missed.body)
    );
}

/// Every job the clock has made due reaches its own published outcome, however many are due
/// at once: a call materialises a bounded number of runs, so what a caller drives with one
/// request is bounded, and the jobs left are still owed their transition and settle on the
/// calls that follow.
#[tokio::test]
async fn every_due_job_settles_across_the_calls_that_follow() {
    let case = "more jobs due at once than one call materialises";
    let probed = probed_emulator();

    // Every job is started before any is due, which is what a caller can do inside one
    // transition delay, so they all fall due together.
    let mut ids: Vec<String> = Vec::new();
    for _ in 0..9 {
        let started = start(&probed.router, json!({"renderConfig": {"react": {}}})).await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: StartCodegenJob must answer 200, got {} with {:?}",
            started.status, started.body
        );
        ids.push(started.id());
    }
    for id in &ids {
        make_the_transition_due(&probed, case, id);
    }

    // Read until every one of them reports a terminal status. Each read materialises a
    // bounded number of the runs still owed, so the walk converges rather than driving all
    // of them from one call.
    let give_up_after = ids.len() * 4;
    let mut settled: Vec<String> = Vec::new();
    for _ in 0..give_up_after {
        settled.clear();
        for id in &ids {
            let read = get_job(&probed.router, id).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: GetCodegenJob must answer 200, got {} with {:?}",
                read.status, read.body
            );
            if read.job_status() == SUCCEEDED {
                settled.push(id.clone());
                assert_eq!(
                    read.member("statusMessage"),
                    json!(FINISHED_JOB_MESSAGE),
                    "case {case:?}: job {id} must report {FINISHED_JOB_MESSAGE}, got {:?}",
                    read.member("statusMessage")
                );
                assert!(
                    read.body["asset"]["downloadUrl"]
                        .as_str()
                        .is_some_and(|url| !url.is_empty()),
                    "case {case:?}: job {id} must publish the asset its run produced, got {:?}",
                    read.member("asset")
                );
                continue;
            }
            assert_eq!(
                read.job_status(),
                IN_PROGRESS,
                "case {case:?}: job {id} is either still running or settled by its run, \
                 got {:?} with {:?}",
                read.body["status"],
                read.member("statusMessage")
            );
        }
        if settled.len() == ids.len() {
            return;
        }
    }
    panic!(
        "case {case:?}: every due job must settle across the calls that follow, and {} of \
         {} did within {give_up_after} rounds",
        settled.len(),
        ids.len()
    );
}
