// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHOSE the INIT phase of an execution environment is, as the log of an
//! invocation served in that environment reports it: `CreateFunction`, `PublishVersion`,
//! `CreateAlias`, `PutProvisionedConcurrencyConfig`, `GetProvisionedConcurrencyConfig` and
//! `Invoke` with `LogType=Tail`, over one router.
//!
//! The RULE asserted over the table below: provisioned concurrency "initializes a requested
//! number of execution environments so that they are prepared to respond immediately to your
//! function's invocations" (`PutProvisionedConcurrencyConfig`), so the INIT phase of an
//! environment a READY allocation keeps initialised belongs to that ALLOCATION and to no
//! invocation — it is reported as a record of its own (`INIT_REPORT`, carrying the span the
//! phase spent), and the `REPORT` line of the invocation served in that environment states no
//! initialization span at all. Every other environment is built on the path of the invocation
//! that found none standing: that invocation waited for the phase, so its own `REPORT` line is
//! where the span is stated and no record of the phase is written beside it. An invocation an
//! already-initialised environment serves pays no phase and reports neither.
//!
//! The rows differ along what the rule generalises over: which kind of environment serves the
//! invocation (one an allocation keeps initialised, one built on the invocation's own path, one
//! already standing), which qualifier the allocation was added to and the invocation addressed
//! (a published version, an alias, the unpublished version that holds no allocation at all),
//! and the format the function's log is rendered in (the plain-text frames and the structured
//! records, which state the same two facts under their own member names).
//!
//! The fields the phase's own record carries are the ones the structured record of it carries
//! (`phase`, `status` and `metrics.durationMs`, which `crate::invocation_log_record_format`
//! pins), rendered as the fields of a line the way the `REPORT` line renders what a run spent.
//!
//! Nothing here waits on the clock: a function's activation and an allocation's warm-up are
//! both owed by it, so this suite moves each due instant into the past exactly as
//! `function_lifecycle.rs` moves the activation — the same thing waiting would do, without
//! waiting.
//!
//! The suite RUNS handlers, so it takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::ComAmazonawsLambdaAwsgirapiserviceState;
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::make_activation_due;
use crate::invoke_request_id::one_invocation_stream_at_a_time;
use crate::synchronous_invoke_run::package;

/// Where `CreateFunction`, `PublishVersion`, `CreateAlias` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where the provisioned-concurrency operations are bound
/// (`PUT|GET /2019-09-30/functions/{FunctionName}/provisioned-concurrency?Qualifier=`).
const PROVISIONED_CONCURRENCY_URI: &str = "/2019-09-30/functions";

/// A SigV4 credential scope naming this service's signing name (`lambda`) in `us-east-1`.
/// Nothing in it is verified: the harness turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/lambda/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The module every package below holds the handler in.
const HANDLER: &str = "lambda_function.lambda_handler";

/// The `ProvisionedConcurrencyStatusEnum` value a completed allocation carries
/// (`smithy_query(query="shape", shape="ProvisionedConcurrencyStatusEnum")`).
const READY: &str = "READY";

/// The field a `REPORT` line states the span of an initialization THE INVOCATION PAID in.
const INIT_DURATION_FIELD: &str = "Init Duration:";

/// The frame that reports an INIT phase of its own, and the field it states that span in.
const INIT_REPORT_PREFIX: &str = "INIT_REPORT Init Duration: ";

/// The frame that states what one invocation spent.
const REPORT_PREFIX: &str = "REPORT RequestId: ";

/// The structured records the same two facts are read off under the JSON log format.
const PLATFORM_REPORT: &str = "platform.report";
/// See [`PLATFORM_REPORT`].
const PLATFORM_INIT_REPORT: &str = "platform.initReport";

/// A handler whose module scope does work of its own before the handler is reachable, so the
/// phase that imports it has a span of its own to report.
const WORKS_AT_IMPORT: &str = "import json\n\
     SQUARES = [n * n for n in range(2000)]\n\
     TOTAL = sum(SQUARES)\n\
     def lambda_handler(event, context):\n\
     \x20   return {'total': TOTAL, 'event': json.dumps(event)}\n";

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

    /// The log tail this invocation was answered with ("the last 4 KB of the execution log"),
    /// decoded, as the records it holds.
    fn log_records(&self) -> Vec<String> {
        self.headers
            .get("x-amz-log-result")
            .and_then(|value| value.to_str().ok())
            .and_then(|tail| base64::engine::general_purpose::STANDARD.decode(tail).ok())
            .map(|bytes| String::from_utf8_lossy(&bytes).to_string())
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }
}

/// One service mounted on its own engine, reached the way the production router reaches it.
fn router_on(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router
}

/// Dispatch one request, with the headers `headers` names.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: &[u8],
    headers: &[(&str, &str)],
) -> Answer {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.us-east-1.amazonaws.com{uri}"))
        .header("host", "lambda.us-east-1.amazonaws.com")
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json");
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder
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

/// `CreateFunction` for a `python3.12` function whose handler runs, waited out.
async fn create_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    name: &str,
    logging: Value,
) {
    let mut body = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.12",
        "Handler": HANDLER,
        "MemorySize": 512,
        "Timeout": 60,
        "Code": {
            "ZipFile": base64::engine::general_purpose::STANDARD.encode(package(WORKS_AT_IMPORT)),
        },
    });
    if let (Some(members), Value::Object(_)) = (body.as_object_mut(), &logging) {
        members.insert("LoggingConfig".to_string(), logging);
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
        "case {case:?}: CreateFunction must succeed, got {} {}",
        created.status,
        created.text()
    );
    make_activation_due(engine);
}

/// `PublishVersion`, answering the version it minted.
async fn publish_version(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    name: &str,
) -> String {
    let published = call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/versions"),
        b"{}",
        &[],
    )
    .await;
    assert_eq!(
        published.status,
        201,
        "case {case:?}: PublishVersion must succeed, got {} {}",
        published.status,
        published.text()
    );
    make_activation_due(engine);
    published
        .json()
        .get("Version")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// `CreateAlias` pointing `alias` at `version`.
async fn create_alias(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    alias: &str,
    version: &str,
) {
    let created = call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/aliases"),
        &serde_json::to_vec(&json!({ "Name": alias, "FunctionVersion": version }))
            .expect("the alias body serializes"),
        &[],
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: CreateAlias must succeed, got {} {}",
        created.status,
        created.text()
    );
}

/// Add a provisioned concurrency configuration to `qualifier` and read it back READY with its
/// capacity available — the state every provisioned row's invocation is admitted against.
///
/// The warm-up is owed by the CLOCK, so its due instant is moved into the past rather than
/// waited out.
async fn allocate(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    name: &str,
    qualifier: &str,
    requested: i64,
) {
    let allocated = call(
        router,
        "PUT",
        &format!(
            "{PROVISIONED_CONCURRENCY_URI}/{name}/provisioned-concurrency?Qualifier={qualifier}"
        ),
        &serde_json::to_vec(&json!({ "ProvisionedConcurrentExecutions": requested }))
            .expect("the allocation body serializes"),
        &[],
    )
    .await;
    assert_eq!(
        allocated.status,
        202,
        "case {case:?}: PutProvisionedConcurrencyConfig must be accepted, got {} {}",
        allocated.status,
        allocated.text()
    );
    {
        let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
        let mut store = state.lock();
        let past = SystemTime::now() - Duration::from_secs(1);
        for function in store.functions.values_mut() {
            for config in function.provisioned_concurrency_configs.values_mut() {
                config.ready_due = Some(past);
            }
        }
    }
    let read = call(
        router,
        "GET",
        &format!(
            "{PROVISIONED_CONCURRENCY_URI}/{name}/provisioned-concurrency?Qualifier={qualifier}"
        ),
        b"",
        &[],
    )
    .await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: GetProvisionedConcurrencyConfig must succeed, got {} {}",
        read.status,
        read.text()
    );
    let document = read.json();
    assert_eq!(
        document["Status"].as_str(),
        Some(READY),
        "case {case:?}: expected the allocation to settle {READY}, got {document}"
    );
    assert_eq!(
        document["AvailableProvisionedConcurrentExecutions"].as_i64(),
        Some(requested),
        "case {case:?}: expected {requested} available, got {document}"
    );
    assert_eq!(
        document["AllocatedProvisionedConcurrentExecutions"].as_i64(),
        Some(requested),
        "case {case:?}: expected {requested} allocated, got {document}"
    );
}

/// `Invoke` the resource `reference` names, asking for the log tail the way a client does.
async fn invoke(router: &MultiServiceRouter, case: &str, reference: &str) -> Answer {
    let answered = call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{reference}/invocations"),
        b"{}",
        &[("x-amz-log-type", "Tail")],
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: Invoke {reference:?} must answer 200, got {} {}",
        answered.status,
        answered.text()
    );
    assert!(
        answered.headers.get("x-amz-function-error").is_none(),
        "case {case:?}: Invoke {reference:?} must carry no FunctionError, got {}",
        answered.text()
    );
    answered
}

/// Which environment one row's invocation is served in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Environment {
    /// One a READY provisioned-concurrency allocation of the addressed qualifier keeps
    /// initialised.
    Provisioned,
    /// One built on the path of this very invocation, because none was standing for it.
    OnDemand,
    /// One that was already standing when the invocation arrived.
    Standing,
}

/// One row: the environment the invocation is served in, and the resource it is reached
/// through.
#[derive(Debug)]
struct Case {
    /// What the row is about.
    case: &'static str,
    /// The environment serving the invocation under test.
    environment: Environment,
    /// The alias the allocation is added to and the invocation addresses, for a row reached
    /// through one; `None` for a row reached through the published version itself.
    alias: Option<&'static str>,
    /// Whether the invocation under test addresses a published qualifier at all: the
    /// unpublished version holds no allocation, which is how an on-demand environment is
    /// reached.
    qualified: bool,
}

/// The INIT phase of an environment a READY allocation keeps initialised is reported as its
/// own record and is no part of what the invocation served in it spent; the phase of an
/// environment built on an invocation's own path is reported on that invocation's `REPORT`
/// line and nowhere else; and an invocation an already-standing environment serves reports
/// neither.
#[tokio::test]
async fn an_initialization_is_reported_where_the_phase_belongs() {
    let _stream = one_invocation_stream_at_a_time().await;
    let cases = [
        Case {
            case: "a version whose allocation keeps an environment initialised",
            environment: Environment::Provisioned,
            alias: None,
            qualified: true,
        },
        Case {
            case: "an alias whose allocation keeps an environment initialised",
            environment: Environment::Provisioned,
            alias: Some("live"),
            qualified: true,
        },
        Case {
            case: "the unpublished version, which no allocation keeps initialised",
            environment: Environment::OnDemand,
            alias: None,
            qualified: false,
        },
        Case {
            case: "a second invocation of a provisioned qualifier",
            environment: Environment::Standing,
            alias: None,
            qualified: true,
        },
        Case {
            case: "a second invocation of the unpublished version",
            environment: Environment::Standing,
            alias: None,
            qualified: false,
        },
    ];
    for (row, expected) in cases.iter().enumerate() {
        let Case {
            case,
            environment,
            alias,
            qualified,
        } = expected;
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let name = format!("init-report-{row}");
        create_function(&router, &engine, case, &name, Value::Null).await;
        let mut reference = name.clone();
        if *qualified {
            let version = publish_version(&router, &engine, case, &name).await;
            let qualifier = match alias {
                Some(alias) => {
                    create_alias(&router, case, &name, alias, &version).await;
                    (*alias).to_string()
                }
                None => version,
            };
            allocate(&router, &engine, case, &name, &qualifier, 1).await;
            reference = format!("{name}:{qualifier}");
        }
        // A row about an environment that was ALREADY STANDING invokes once to build it, and
        // reads the invocation after that one.
        if *environment == Environment::Standing {
            let _built = invoke(&router, case, &reference).await;
        }
        let answered = invoke(&router, case, &reference).await;
        let records = answered.log_records();
        let reports: Vec<&String> = records
            .iter()
            .filter(|record| record.starts_with(REPORT_PREFIX))
            .collect();
        assert_eq!(
            reports.len(),
            1,
            "case {case:?}: expected exactly one {REPORT_PREFIX:?} record, got {records:?}"
        );
        let report = reports[0];
        let initializations: Vec<&String> = records
            .iter()
            .filter(|record| record.starts_with("INIT_REPORT"))
            .collect();
        // What the row expects: the phase reports itself only where it was the ALLOCATION's,
        // and the invocation's own report states a span only where that invocation paid one.
        let own_record = *environment == Environment::Provisioned;
        let on_the_report_line = *environment == Environment::OnDemand;
        assert_eq!(
            initializations.len(),
            usize::from(own_record),
            "case {case:?}: expected {} INIT_REPORT record(s), got {records:?}",
            usize::from(own_record)
        );
        if let Some(initialization) = initializations.first() {
            assert!(
                initialization.starts_with(INIT_REPORT_PREFIX),
                "case {case:?}: expected the phase's record to state its span under \
                 {INIT_REPORT_PREFIX:?}, got {initialization:?}"
            );
            // The span is a MEASURED figure, so what is asserted is that one was stated at all
            // — in the milliseconds every span of a report is rendered in.
            let stated = initialization
                .strip_prefix(INIT_REPORT_PREFIX)
                .and_then(|rest| rest.split_once(" ms\t"))
                .map(|(spent, _)| spent.to_string())
                .unwrap_or_default();
            assert!(
                stated.parse::<f64>().is_ok_and(|spent| spent > 0.0),
                "case {case:?}: expected the phase's record to state the milliseconds it \
                 spent, got {initialization:?}"
            );
            for field in ["\tPhase: init", "\tStatus: success"] {
                assert!(
                    initialization.contains(field),
                    "case {case:?}: expected the phase's record to carry {field:?}, got \
                     {initialization:?}"
                );
            }
        }
        assert_eq!(
            report.contains(INIT_DURATION_FIELD),
            on_the_report_line,
            "case {case:?}: expected the invocation's report to state \
             {INIT_DURATION_FIELD:?}: {on_the_report_line}, got {report:?}"
        );
    }
}

/// The same rule under the STRUCTURED log format: the phase's own record carries the span it
/// spent, and the invocation's report carries one only where that invocation paid the phase.
#[tokio::test]
async fn a_structured_initialization_record_carries_the_span_the_report_leaves_out() {
    let _stream = one_invocation_stream_at_a_time().await;
    // (case, whether an allocation keeps the addressed qualifier's environment initialised)
    let cases: &[(&str, bool)] = &[
        (
            "a version whose allocation keeps an environment initialised",
            true,
        ),
        (
            "the unpublished version, which no allocation keeps initialised",
            false,
        ),
    ];
    for (row, (case, provisioned)) in cases.iter().enumerate() {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let name = format!("init-record-{row}");
        create_function(&router, &engine, case, &name, json!({ "LogFormat": "JSON" })).await;
        let mut reference = name.clone();
        if *provisioned {
            let version = publish_version(&router, &engine, case, &name).await;
            allocate(&router, &engine, case, &name, &version, 1).await;
            reference = format!("{name}:{version}");
        }
        let answered = invoke(&router, case, &reference).await;
        let records: Vec<Value> = answered
            .log_records()
            .iter()
            .filter_map(|record| serde_json::from_str::<Value>(record).ok())
            .collect();
        let phase = records
            .iter()
            .find(|record| record["type"].as_str() == Some(PLATFORM_INIT_REPORT))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a {PLATFORM_INIT_REPORT} record, got {records:?}")
            });
        assert!(
            phase["record"]["metrics"]["durationMs"]
                .as_f64()
                .is_some_and(|spent| spent > 0.0),
            "case {case:?}: expected the phase's record to state what it spent, got {phase}"
        );
        let report = records
            .iter()
            .find(|record| record["type"].as_str() == Some(PLATFORM_REPORT))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a {PLATFORM_REPORT} record, got {records:?}")
            });
        let stated = report["record"]["metrics"]["initDurationMs"].as_f64();
        assert_eq!(
            stated.is_some(),
            !*provisioned,
            "case {case:?}: expected the invocation's report to state an initialization span: \
             {}, got {report}",
            !*provisioned
        );
    }
}
