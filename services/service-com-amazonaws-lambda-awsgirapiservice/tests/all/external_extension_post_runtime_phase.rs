// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the POST-RUNTIME phase of an invocation served in an execution
//! environment that runs an EXTERNAL EXTENSION: `PublishLayerVersion` (`POST
//! /2018-10-31/layers/{LayerName}/versions`), `CreateFunction` naming that layer, `Invoke`
//! (`POST /2015-03-31/functions/{FunctionName}/invocations`) and then CloudWatch's
//! `GetMetricStatistics` over one router carrying Lambda and CloudWatch on ONE engine — so the
//! series is asserted where a client reads it.
//!
//! RULE: an external extension of an execution environment is a program the function's layers
//! ship under `extensions/`; the environment STARTS it during its initialization, it registers
//! over the Extensions API and is handed the `INVOKE` event of each invocation that environment
//! serves. An invocation served in an environment running such a registered extension therefore
//! has a POST-RUNTIME phase — the span the environment spends on extension code after the
//! handler returned — published as one `PostRuntimeExtensionsDuration` observation in
//! `Milliseconds` per invocation, and an invocation of a function that runs no such extension
//! has no such phase and no datapoint on that series at all. The series' PRESENCE is the
//! difference between the two.
//!
//! The rows differ along what the rule generalises over: whether the layer ships a program
//! under that directory at all, how many it ships, whether the program is one the execution
//! environment's own shell can perform, whether it REGISTERS before it ends, and whether the
//! function mounts a layer in the first place. Every row's invocation is metered on `Duration`
//! either way, which is what tells "this invocation was metered and has no post-runtime phase"
//! from "nothing was metered at all".

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::invoke_request_id::{is_host_bound, one_invocation_stream_at_a_time};
use crate::node_invoke_run::package;

/// Where `CreateFunction` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `PublishLayerVersion` is bound.
const LAYERS_URI: &str = "/2018-10-31/layers";

/// The Region every call below is made in.
const REGION: &str = "us-east-1";

/// A SigV4 credential scope naming this service's signing name in that Region. Nothing in it is
/// verified: the harness turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/lambda/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The `Runtime` every function of this suite is configured with, and the handler its package
/// exposes.
const RUNTIME: &str = "python3.12";
/// See [`RUNTIME`].
const HANDLER: &str = "index.handler";

/// The `Timeout` every function of this suite carries, in seconds: sized for this test binary's
/// own scheduling rather than for the handler's work, which is immediate.
const FUNCTION_TIMEOUT_SECONDS: i32 = 25;

/// How many times a row re-drives its invocation while the answer reports one of this test
/// binary's own host bounds rather than a run.
const HOST_BOUND_ATTEMPTS: usize = 4;

/// The response header a failed invocation is signalled in.
const FUNCTION_ERROR_HEADER: &str = "x-amz-function-error";

/// The namespace Lambda's own metrics live in (the AWS Lambda metric reference), the two series
/// under test and the unit each carries.
const NAMESPACE: &str = "AWS/Lambda";
/// See [`NAMESPACE`].
const POST_RUNTIME_EXTENSIONS_DURATION: &str = "PostRuntimeExtensionsDuration";
/// See [`NAMESPACE`].
const DURATION: &str = "Duration";
/// See [`NAMESPACE`].
const MILLISECONDS_UNIT: &str = "Milliseconds";
/// The dimension Lambda reports those series per.
const FUNCTION_DIMENSION: &str = "FunctionName";

/// The `Period` every metric query reads at, in seconds: the one-minute granularity Lambda's
/// own series are stored at.
const PERIOD_SECS: i64 = 60;

/// How far either side of now a metric query's window reaches, in seconds.
const WINDOW_SECS: f64 = 600.0;

/// How long a row waits for a datapoint the work it drove owes.
///
/// A ceiling on PATIENCE, never a span anything here counts on: the wait looks again until the
/// datapoint is there or this deadline passes, so a slow or loaded host is waited for and only
/// a datapoint that never arrives fails a row.
const BUDGET: Duration = Duration::from_secs(120);

/// How long between two looks while waiting.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The `State` the service reports a function an invocation can be served in
/// (`smithy_query(query="shape", shape="State")`'s `Active`).
const ACTIVE_STATE: &str = "Active";

/// The handler every function of this suite runs: it answers the event it was given, so what a
/// row reads off the answer is the handler's own run rather than anything about extensions.
const HANDLER_SOURCE: &str = "def handler(event, context):\n    return {\"handled\": True}\n";

/// An external extension as the AWS documentation writes one: it registers under its own file
/// name for both lifecycle events, reads the identifier it was minted out of the header block
/// the client saved, and then takes event after event until the environment shuts down.
const REGISTERING_EXTENSION: &str = r#"#!/bin/sh
OWN_FILENAME="$(basename $0)"
HEADERS="/tmp/headers-${OWN_FILENAME}"
API="http://${AWS_LAMBDA_RUNTIME_API}/2020-01-01/extension"
curl -sS -LD "$HEADERS" -XPOST "${API}/register" \
  -H "Lambda-Extension-Name: ${OWN_FILENAME}" \
  -d '{"events":["INVOKE","SHUTDOWN"]}' > /tmp/registered
EXTENSION_ID=$(grep -i 'Lambda-Extension-Identifier' "$HEADERS" | cut -d: -f2 | tr -d ' ')
while true
do
  EVENT=$(curl -sS -L -XGET "${API}/event/next" -H "Lambda-Extension-Identifier: ${EXTENSION_ID}")
  echo "$EVENT" > "/tmp/event-${OWN_FILENAME}"
  case "$EVENT" in
    *SHUTDOWN*) exit 0 ;;
    *) : ;;
  esac
done
"#;

/// An external extension written for the environment's own INTERPRETER, as the published
/// examples of one are: it registers over the Extensions API with the HTTP client of the
/// standard library, takes event after event, and HOLDS each invocation for a span of its own
/// before taking the next — which is the work a telemetry extension does after the handler has
/// answered.
const PYTHON_EXTENSION: &str = r#"#!/usr/bin/env python3
import json
import os
import sys
import time
import urllib.request

API = "http://" + os.environ["AWS_LAMBDA_RUNTIME_API"] + "/2020-01-01/extension"
HOLD_SECONDS = 0.5


def register():
    body = json.dumps({"events": ["INVOKE", "SHUTDOWN"]}).encode("utf-8")
    asked = urllib.request.Request(API + "/register", data=body, method="POST")
    asked.add_header("Lambda-Extension-Name", os.path.basename(sys.argv[0]))
    asked.add_header("Content-Type", "application/json")
    with urllib.request.urlopen(asked) as answer:
        return answer.headers["Lambda-Extension-Identifier"]


def next_event(identifier):
    asked = urllib.request.Request(API + "/event/next", method="GET")
    asked.add_header("Lambda-Extension-Identifier", identifier)
    with urllib.request.urlopen(asked) as answer:
        return json.loads(answer.read().decode("utf-8"))


identifier = register()
while True:
    event = next_event(identifier)
    if event.get("eventType") == "SHUTDOWN":
        break
    time.sleep(HOLD_SECONDS)
"#;

/// A program under that same directory that ENDS without registering: it is performed, and an
/// extension that never registered is no extension of the environment.
const UNREGISTERING_EXTENSION: &str = "#!/bin/sh\necho 'nothing to register'\n";

/// A program under that directory written for an interpreter this execution environment has
/// none of, which is a program nothing starts.
const FOREIGN_EXTENSION: &str = "#!/usr/bin/ruby\nputs 'an extension of another kind'\n";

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

/// Lambda and CloudWatch on ONE engine, reached the way the production router reaches them: the
/// series Lambda publishes about an invocation is read through the service that holds it.
fn router_on(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            Arc::clone(engine),
        ),
    );
    router
}

/// Dispatch one Lambda request.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &[u8]) -> Answer {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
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

/// One CloudWatch call.
async fn cloudwatch(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("monitoring.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header(
            "x-amz-target",
            format!("GraniteServiceVersion20100801.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/{REGION}/\
                 monitoring/aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Publish one layer version holding `entries`, answering its version ARN.
async fn publish_layer(router: &MultiServiceRouter, name: &str, entries: &[(&str, &str)]) -> String {
    let published = call(
        router,
        "POST",
        &format!("{LAYERS_URI}/{name}/versions"),
        &serde_json::to_vec(&json!({
            "Content": {
                "ZipFile": base64::engine::general_purpose::STANDARD.encode(package(entries)),
            },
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

/// Create one function of this suite, mounting `layers`.
async fn create_function(router: &MultiServiceRouter, name: &str, layers: &[String]) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &serde_json::to_vec(&json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": FUNCTION_TIMEOUT_SECONDS,
            "MemorySize": 256,
            "Layers": layers,
            "Code": { "ZipFile": base64::engine::general_purpose::STANDARD
                .encode(package(&[("index.py", HANDLER_SOURCE)])) },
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
}

/// One `Invoke` request on the function `name` names, re-driven while the answer reports a bound
/// this whole test binary shares rather than a run — `None` when every attempt did.
async fn invoked(router: &MultiServiceRouter, name: &str) -> Option<Answer> {
    let uri = format!("{FUNCTIONS_URI}/{name}/invocations");
    let mut answer = call(router, "POST", &uri, b"{}").await;
    for _ in 1..HOST_BOUND_ATTEMPTS {
        if !is_host_bound(answer.status, &answer.text()) {
            break;
        }
        answer = call(router, "POST", &uri, b"{}").await;
    }
    (!is_host_bound(answer.status, &answer.text())).then_some(answer)
}

/// Wait until the service reports the function `name` ACTIVE, which is the state an invocation
/// is served in — and fail the row when it never is.
///
/// The transition is one the CLOCK owes, so this LOOKS AGAIN until the service reports it rather
/// than waiting a span out: a slow or loaded host is waited for, and only a function that never
/// becomes active fails a row.
async fn awaited_active(router: &MultiServiceRouter, case: &str, name: &str) {
    let deadline = Instant::now() + BUDGET;
    loop {
        let read = call(
            router,
            "GET",
            &format!("{FUNCTIONS_URI}/{name}/configuration"),
            b"",
        )
        .await;
        let state = read.json()["State"].as_str().unwrap_or_default().to_string();
        if state == ACTIVE_STATE {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {name} to be reported {ACTIVE_STATE} within {BUDGET:?}, got \
             {state:?} {}",
            read.text()
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The `Datapoints` `GetMetricStatistics` answers for the series `metric` names on `function`.
async fn datapoints(
    router: &MultiServiceRouter,
    case: &str,
    metric: &str,
    function: &str,
) -> Vec<Value> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs_f64())
        .unwrap_or_default();
    let (status, stats) = cloudwatch(
        router,
        "GetMetricStatistics",
        &json!({
            "Namespace": NAMESPACE,
            "MetricName": metric,
            "Dimensions": [{ "Name": FUNCTION_DIMENSION, "Value": function }],
            "StartTime": now - WINDOW_SECS,
            "EndTime": now + WINDOW_SECS,
            "Period": PERIOD_SECS,
            "Statistics": ["Maximum", "SampleCount"],
            "Unit": MILLISECONDS_UNIT,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetMetricStatistics({metric}, {function}) answered {status} {stats}"
    );
    stats["Datapoints"].as_array().cloned().unwrap_or_default()
}

/// Wait until the series `metric` names on `function` holds a datapoint, answering them — and
/// fail the row when none ever arrives.
async fn awaited_datapoints(
    router: &MultiServiceRouter,
    case: &str,
    metric: &str,
    function: &str,
) -> Vec<Value> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let points = datapoints(router, case, metric, function).await;
        if !points.is_empty() {
            return points;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a {metric} datapoint for {function} within {BUDGET:?}, got \
             none"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// How long the extension written for the environment's own interpreter HOLDS each invocation
/// after it is handed its event, in milliseconds: the span its own program states
/// ([`PYTHON_EXTENSION`]'s `HOLD_SECONDS`), which is what the phase it produces must measure.
const HOLD_MS: f64 = 500.0;

/// One row of the table: what the function's layer ships, and whether its invocations have a
/// post-runtime extensions phase at all.
struct Row {
    case: &'static str,
    /// The entries the row's layer holds, and `None` for a function that mounts no layer.
    layer: Option<&'static [(&'static str, &'static str)]>,
    /// Whether an invocation of it publishes a `PostRuntimeExtensionsDuration` observation.
    publishes: bool,
    /// The span the row's extension HOLDS each invocation for, in milliseconds, which the phase
    /// it produces is at least — and `None` for a row whose extension holds the invocation for
    /// no span of its own.
    holds_ms: Option<f64>,
}

/// The layers the rows below mount, each as the entries its archive holds.
const ONE_EXTENSION: &[(&str, &str)] = &[("extensions/telemetry-agent", REGISTERING_EXTENSION)];
const PYTHON_EXTENSION_LAYER: &[(&str, &str)] =
    &[("extensions/interpreted-agent", PYTHON_EXTENSION)];
const TWO_EXTENSIONS: &[(&str, &str)] = &[
    ("extensions/telemetry-agent", REGISTERING_EXTENSION),
    ("extensions/secrets-agent", REGISTERING_EXTENSION),
];
const NO_EXTENSION: &[(&str, &str)] = &[(
    "python/helpers.py",
    "def helped():\n    return 'from the layer'\n",
)];
const NESTED_PROGRAM: &[(&str, &str)] = &[("extensions/inner/agent", REGISTERING_EXTENSION)];
const UNREGISTERING: &[(&str, &str)] = &[("extensions/quiet-agent", UNREGISTERING_EXTENSION)];
const FOREIGN: &[(&str, &str)] = &[("extensions/foreign-agent", FOREIGN_EXTENSION)];

/// RULE, end to end: an invocation served in an execution environment that RUNS a registered
/// external extension publishes one `PostRuntimeExtensionsDuration` observation in
/// `Milliseconds`, and an invocation of a function that runs none publishes none at all —
/// while every invocation of either is metered on `Duration`.
#[tokio::test]
async fn only_an_environment_running_an_extension_publishes_a_post_runtime_phase() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    let rows: [Row; 7] = [
        Row {
            case: "a layer shipping one extension that registers",
            layer: Some(ONE_EXTENSION),
            publishes: true,
            holds_ms: None,
        },
        Row {
            case: "a layer shipping two of them",
            layer: Some(TWO_EXTENSIONS),
            publishes: true,
            holds_ms: None,
        },
        Row {
            case: "a layer shipping one written for the environment's own interpreter",
            layer: Some(PYTHON_EXTENSION_LAYER),
            publishes: true,
            holds_ms: Some(HOLD_MS),
        },
        Row {
            case: "a layer shipping no program under that directory",
            layer: Some(NO_EXTENSION),
            publishes: false,
            holds_ms: None,
        },
        Row {
            case: "a layer whose program is deeper in that directory",
            layer: Some(NESTED_PROGRAM),
            publishes: false,
            holds_ms: None,
        },
        Row {
            case: "an extension that ends without registering",
            layer: Some(UNREGISTERING),
            publishes: false,
            holds_ms: None,
        },
        Row {
            case: "an extension written for an interpreter this environment has none of",
            layer: Some(FOREIGN),
            publishes: false,
            holds_ms: None,
        },
    ];

    // Every function is created first and each is then waited for until the service reports it
    // ACTIVE, which is the state an invocation is served in ([`awaited_active`]) — never a fixed
    // wait, the transition being one the CLOCK owes.
    let mut functions: Vec<String> = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let name = format!("post-runtime-extensions-{index}");
        let layers = match row.layer {
            Some(entries) => {
                vec![publish_layer(&router, &format!("post-runtime-layer-{index}"), entries).await]
            }
            None => Vec::new(),
        };
        create_function(&router, &name, &layers).await;
        functions.push(name);
    }
    for (row, function) in rows.iter().zip(functions.iter()) {
        awaited_active(&router, row.case, function).await;
    }

    for (row, function) in rows.iter().zip(functions.iter()) {
        let case = row.case;
        let Some(answer) = invoked(&router, function).await else {
            panic!(
                "case {case:?}: every invocation reported a bound this whole test binary shares, \
                 so nothing of the rule was read"
            );
        };
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: expected 200 from Invoke, got {} {}",
            answer.status,
            answer.text()
        );
        let failure = answer.header(FUNCTION_ERROR_HEADER);
        assert_eq!(
            failure, None,
            "case {case:?}: the handler answered, so the invocation carries no function error, \
             got {failure:?} with {}",
            answer.text()
        );
        assert_eq!(
            answer.json(),
            json!({ "handled": true }),
            "case {case:?}: expected the handler's own answer, got {}",
            answer.text()
        );
        // The invocation RAN, so it is metered on the series every invocation that ran carries:
        // once that datapoint is there, this invocation's metering is done and the series under
        // test either carries its own datapoint or has none at all.
        let ran = awaited_datapoints(&router, case, DURATION, function).await;
        let points = if row.publishes {
            awaited_datapoints(&router, case, POST_RUNTIME_EXTENSIONS_DURATION, function).await
        } else {
            datapoints(&router, case, POST_RUNTIME_EXTENSIONS_DURATION, function).await
        };
        if !row.publishes {
            assert!(
                points.is_empty(),
                "case {case:?}: expected no {POST_RUNTIME_EXTENSIONS_DURATION} datapoint for a \
                 function running no extension, got {points:?}"
            );
            continue;
        }
        let observations: f64 = points
            .iter()
            .filter_map(|point| point["SampleCount"].as_f64())
            .sum();
        assert_eq!(
            observations, 1.0,
            "case {case:?}: expected ONE observation of the invocation's post-runtime phase, got \
             {observations} over {points:?}"
        );
        let measured = maximum(&points);
        let unit = points[0]["Unit"].as_str();
        assert_eq!(
            unit,
            Some(MILLISECONDS_UNIT),
            "case {case:?}: expected the span in {MILLISECONDS_UNIT}, got {unit:?}"
        );
        // The phase MEASURES the span the extension holds the invocation for after the handler
        // has answered: an extension that states a span of its own spends it, and the invocation
        // therefore lasted at least that long — the handler's own run and the phase together.
        let duration = maximum(&ran);
        if let Some(holds) = row.holds_ms {
            assert!(
                measured > 0.0,
                "case {case:?}: expected the phase its extension spends holding each invocation \
                 to be measured, got {measured} over {points:?}"
            );
            assert!(
                duration >= holds,
                "case {case:?}: expected the invocation to last at least the {holds} ms its \
                 extension holds it for, got {duration} over {ran:?}"
            );
        }
        // And the invocation lasted that much longer for it: the series every invocation is
        // metered on counts the phase of the environment that served it.
        assert!(
            duration >= measured,
            "case {case:?}: expected the invocation's own {DURATION} to count its {measured} ms \
             post-runtime phase, got {duration} over {ran:?}"
        );
    }
}

/// The largest `Maximum` the datapoints `points` hold, which for a series carrying one
/// observation is that observation's own value.
fn maximum(points: &[Value]) -> f64 {
    points
        .iter()
        .filter_map(|point| point["Maximum"].as_f64())
        .fold(0.0, f64::max)
}
