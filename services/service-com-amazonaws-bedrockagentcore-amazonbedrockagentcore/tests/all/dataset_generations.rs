// SPDX-License-Identifier: CC0-1.0

//! The DATASET GENERATION plane: what `StartDatasetGeneration` accepts, how it settles the
//! window the generation reads sessions from, and what `GetDatasetGeneration` reports back.
//!
//! THE RULES under test:
//!
//! 1. THE WINDOW. Both trace sources that state a window leave each side optional, and the
//!    service fills an absent side in before it judges the pair — the end with the instant the
//!    generation starts, the start with 7 days before that end
//!    (`smithy_query(query="doc", shape="CloudWatchLogsSourceConfig", member="startTime")` and
//!    `member="endTime"`). A start EARLIER than the end is accepted; a defaulted window whose
//!    start is not earlier than its end is refused with the rule it broke, whichever side the
//!    request spelled. The rows span what that generalises over: which side the request states,
//!    which of the two sources carries it, how wide the window is (down to one second), and the
//!    boundary itself (the two instants equal).
//!
//! 2. THE ACCEPTED GENERATION. A start answers 202 with the dataset and the name the request
//!    carried, a `generationId` the service minted inside `DatasetGenerationId`'s pattern, the
//!    status a generation that is running reports, and the instant it started — and every one
//!    of those is what a later read of the generation reports, including the scenario type the
//!    service filled in for a request that named none.
//!
//! 3. THE IDENTIFIER. A `datasetId` outside what its shape admits is refused in this surface's
//!    own sentence, which names what to specify; a well-formed one naming no dataset of the
//!    account is the modelled 404.
//!
//! A dataset belongs to the AgentCore CONTROL plane, so that plane is mounted beside this one:
//! a generation can only be started for a dataset that exists and is ready, and the suite
//! creates one through that plane's own API rather than writing its state.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for.
const REGION: &str = "us-west-2";

/// How long the setup waits for a created dataset to report the status a generation needs, and
/// for a started generation to report the status the clock owes it, with how long it waits
/// between two looks. Generous: each wait is for the CONDITION, so it ends as soon as the
/// transition the clock owes is due.
const SETTLED_DEADLINE: Duration = Duration::from_secs(60);
/// See [`SETTLED_DEADLINE`].
const SETTLED_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The status a dataset reports once it can take generated examples.
const DATASET_ACTIVE: &str = "ACTIVE";

/// The two `DatasetGenerationStatus` values a generation of this emulator reports (source:
/// `smithy_query(query="shape", shape="DatasetGenerationStatus")`).
const IN_PROGRESS: &str = "IN_PROGRESS";
/// See [`IN_PROGRESS`].
const COMPLETED: &str = "COMPLETED";

/// The `ScenarioType` a request that names none produces: "If you don't specify a value, the
/// generation produces `DYNAMIC` scenarios".
const DYNAMIC: &str = "DYNAMIC";

/// The sentence a window that does not run forwards is refused with.
const WINDOW_ORDER_MESSAGE: &str = "startTime must be earlier than endTime after window defaulting";

type Control =
    service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService<
        engine::InMemoryEngine,
    >;
type Data = service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore::EmulatedService<
    engine::InMemoryEngine,
>;

/// The two AgentCore planes over ONE shared engine, as the router mounts them.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the services, not SigV4: each call carries a credential scope so the
    // router can name the service, without a computed signature.
    router.set_request_authentication(false);
    router.register_service(Control::new(Arc::clone(&engine)));
    router.register_service(Data::new(engine));
    router
}

/// One call to the AgentCore endpoint. Both planes share a signing name and are told apart by
/// the route each model binds.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://bedrock-agentcore.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("bedrock-agentcore.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=abc"
            ),
        )
        .body(payload)
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The `restJson1` error code (`__type`) of an answer, or the empty string.
fn error_code(body: &Value) -> &str {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
}

/// The `message` of an answer, or the empty string.
fn message(body: &Value) -> &str {
    body.get("message").and_then(Value::as_str).unwrap_or_default()
}

/// One member of an answer as text, or the empty string.
fn text<'a>(body: &'a Value, member: &str) -> &'a str {
    body.get(member).and_then(Value::as_str).unwrap_or_default()
}

/// Create a dataset through the CONTROL plane and answer its `datasetId`, once it reports the
/// status a generation needs. Waits for that CONDITION rather than for a span of time.
async fn active_dataset(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = call(
        router,
        "POST",
        "/datasets",
        Some(json!({"datasetName": name, "schemaType": "AGENTCORE_EVALUATION_PREDEFINED_V1"})),
    )
    .await;
    assert!(
        (200..300).contains(&status),
        "setup: CreateDataset({name:?}) must be accepted, got {status} with {created}"
    );
    let dataset_id = text(&created, "datasetId").to_string();
    assert!(
        !dataset_id.is_empty(),
        "setup: the create must mint a datasetId, got {created}"
    );
    let deadline = Instant::now() + SETTLED_DEADLINE;
    loop {
        let (status, read) = call(router, "GET", &format!("/datasets/{dataset_id}"), None).await;
        if status == 200 && text(&read, "status") == DATASET_ACTIVE {
            return dataset_id;
        }
        assert!(
            Instant::now() < deadline,
            "setup {name:?}: the dataset must report {DATASET_ACTIVE}, last read {status} {read}"
        );
        tokio::time::sleep(SETTLED_POLL_INTERVAL).await;
    }
}

/// A `cloudWatchLogs` trace source stating the window `start`/`end` (each an RFC 3339 instant,
/// or absent).
fn cloud_watch_source(start: Option<&str>, end: Option<&str>) -> Value {
    let mut config = json!({"serviceNames": ["checkout-agent"], "logGroupNames": ["/aws/bedrock-agentcore/checkout"]});
    if let Some(start) = start {
        config["startTime"] = json!(start);
    }
    if let Some(end) = end {
        config["endTime"] = json!(end);
    }
    json!({"traceGeneration": {"sourceConfig": {"cloudWatchLogs": config}}})
}

/// An `onlineEvaluation` trace source stating the same window, so a row can be read as "the
/// window rule" rather than as one source's behaviour.
fn online_evaluation_source(start: Option<&str>, end: Option<&str>) -> Value {
    let mut config = json!({
        "onlineEvaluationConfigArn":
            "arn:aws:bedrock-agentcore:us-west-2:000000000000:online-evaluation-config/nightly-1a2b3c4d5e",
    });
    if let Some(start) = start {
        config["startTime"] = json!(start);
    }
    if let Some(end) = end {
        config["endTime"] = json!(end);
    }
    json!({"traceGeneration": {"sourceConfig": {"onlineEvaluation": config}}})
}

/// Start a generation of `dataset_id` from `source` under `name`.
async fn start_generation(
    router: &MultiServiceRouter,
    dataset_id: &str,
    name: &str,
    source: Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/datasets/{dataset_id}/generations"),
        Some(json!({"name": name, "source": source})),
    )
    .await
}

/// RULE 1: the window is DEFAULTED and then judged, and a window that does not run forwards is
/// refused with the rule it broke rather than served.
#[tokio::test]
async fn a_source_window_is_defaulted_and_then_has_to_run_forwards() {
    let router = router();
    let dataset_id = active_dataset(&router, "window_rule").await;

    // (case, the source the request carried, whether it is accepted)
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "a window a week wide",
            cloud_watch_source(Some("2026-01-01T00:00:00Z"), Some("2026-01-08T00:00:00Z")),
            true,
        ),
        (
            "a window one second wide, the narrowest that runs forwards",
            cloud_watch_source(Some("2026-01-01T00:00:00Z"), Some("2026-01-01T00:00:01Z")),
            true,
        ),
        (
            "the two instants equal, which is the boundary the rule excludes",
            cloud_watch_source(Some("2026-01-01T00:00:00Z"), Some("2026-01-01T00:00:00Z")),
            false,
        ),
        (
            "a window stated backwards",
            cloud_watch_source(Some("2026-01-08T00:00:00Z"), Some("2026-01-01T00:00:00Z")),
            false,
        ),
        (
            "neither side stated, so both are defaulted",
            cloud_watch_source(None, None),
            true,
        ),
        (
            "only the end stated, with the start defaulted before it",
            cloud_watch_source(None, Some("2026-01-08T00:00:00Z")),
            true,
        ),
        (
            "only a past start stated, with the end defaulted to the generation's start",
            cloud_watch_source(Some("2020-01-01T00:00:00Z"), None),
            true,
        ),
        (
            // The end defaults to the instant the generation starts, so a start AFTER that
            // instant cannot be earlier than it.
            "only a start in the far future stated",
            cloud_watch_source(Some("2099-01-01T00:00:00Z"), None),
            false,
        ),
        (
            "the same rule on the other source that states a window",
            online_evaluation_source(Some("2026-01-01T00:00:00Z"), Some("2026-01-08T00:00:00Z")),
            true,
        ),
        (
            "the other source, stated backwards",
            online_evaluation_source(Some("2026-01-08T00:00:00Z"), Some("2026-01-01T00:00:00Z")),
            false,
        ),
    ];

    for (index, (case, source, accepted)) in rows.into_iter().enumerate() {
        // One generation runs at a time per dataset, so each row starts on a dataset of its own
        // — what the row is about is the window, not the dataset.
        let dataset = match accepted {
            true => active_dataset(&router, &format!("window_rule_{index}")).await,
            false => dataset_id.clone(),
        };
        let (status, answered) = start_generation(&router, &dataset, "nightly_run", source).await;
        if accepted {
            assert_eq!(
                status, 202,
                "case {case:?}: expected the generation accepted with HTTP 202, got {status} \
                 with {answered}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&answered), message(&answered)),
            (400, "ValidationException", WINDOW_ORDER_MESSAGE),
            "case {case:?}: expected the window rule stated as a 400, got {status} with \
             {answered}"
        );
    }
}

/// RULE 2: an accepted generation is the record every later read of it reports.
#[tokio::test]
async fn an_accepted_generation_is_reported_back_by_a_read() {
    let router = router();
    let dataset_id = active_dataset(&router, "round_trip").await;

    let (status, started) = call(
        &router,
        "POST",
        &format!("/datasets/{dataset_id}/generations"),
        Some(json!({
            "name": "nightly_run",
            "description": "the nightly scenarios",
            "source": {"traceGeneration": {
                "sourceConfig": {"cloudWatchLogs": {
                    "serviceNames": ["checkout-agent"],
                    "logGroupNames": ["/aws/bedrock-agentcore/checkout"],
                    "startTime": "2026-01-01T00:00:00Z",
                    "endTime": "2026-01-08T00:00:00Z",
                }},
                "selection": {"identifiers": {"sessionIds": ["session-01", "session-02"]}},
                "sampling": {"maxScenarios": 25},
            }},
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "expected the generation accepted with HTTP 202, got {status} with {started}"
    );
    let generation_id = text(&started, "generationId").to_string();
    // `DatasetGenerationId` is `^[a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10}$`, and the model
    // documents that "the generation ID starts with this name".
    assert!(
        generation_id.starts_with("nightly_run-")
            && generation_id.len() == "nightly_run-".len() + 10
            && generation_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
        "expected a minted generationId inside its modelled pattern, got {generation_id:?}"
    );
    assert_eq!(
        (
            text(&started, "datasetId"),
            text(&started, "name"),
            text(&started, "status"),
        ),
        (dataset_id.as_str(), "nightly_run", IN_PROGRESS),
        "expected the request's dataset and name echoed beside the running status, got {started}"
    );
    let created_at = text(&started, "createdAt").to_string();
    assert!(
        created_at.contains('T'),
        "expected createdAt as the modelled date-time string, got {started}"
    );

    // The READ reports the same generation, plus what the start settled: the scenario type the
    // service filled in, the description the request carried and the source it asked for.
    let (status, read) = call(
        &router,
        "GET",
        &format!("/datasets/{dataset_id}/generations/{generation_id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the generation to read back with HTTP 200, got {status} with {read}"
    );
    assert_eq!(
        (
            text(&read, "generationId"),
            text(&read, "datasetId"),
            text(&read, "name"),
            text(&read, "description"),
            text(&read, "scenarioType"),
            text(&read, "createdAt"),
        ),
        (
            generation_id.as_str(),
            dataset_id.as_str(),
            "nightly_run",
            "the nightly scenarios",
            DYNAMIC,
            created_at.as_str(),
        ),
        "expected the read to report the generation the start stored, got {read}"
    );
    // An identifier selection is reported as how MANY identifiers of each kind it named.
    assert_eq!(
        read.pointer("/source/traceGeneration/selection/identifiers/sessionIdCount"),
        Some(&json!(2)),
        "expected the read to report the selection as the counts the record keeps, got {read}"
    );
    assert_eq!(
        read.pointer("/source/traceGeneration/sourceConfig/cloudWatchLogs/startTime"),
        Some(&json!("2026-01-01T00:00:00Z")),
        "expected the window to read back as the modelled date-time string, got {read}"
    );

    // The status the CLOCK owes it comes due with no call to make it so: the read reports it as
    // soon as it is due, and the completion instant with it.
    let deadline = Instant::now() + SETTLED_DEADLINE;
    loop {
        let (status, read) = call(
            &router,
            "GET",
            &format!("/datasets/{dataset_id}/generations/{generation_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "expected the generation to keep reading back, got {status} with {read}"
        );
        if text(&read, "status") == COMPLETED {
            assert!(
                !text(&read, "completedAt").is_empty(),
                "expected a finished generation to report when it finished, got {read}"
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "expected the generation to reach {COMPLETED}, last read {read}"
        );
        tokio::time::sleep(SETTLED_POLL_INTERVAL).await;
    }

    // A generation of ANOTHER dataset is not this dataset's resource.
    let other = active_dataset(&router, "round_trip_other").await;
    let (status, missing) = call(
        &router,
        "GET",
        &format!("/datasets/{other}/generations/{generation_id}"),
        None,
    )
    .await;
    assert_eq!(
        (status, error_code(&missing)),
        (404, "ResourceNotFoundException"),
        "expected a generation of another dataset to resolve nothing, got {status} with {missing}"
    );
}

/// RULE 3: the `datasetId` a generation call is addressed to — refused in this surface's own
/// sentence when it is outside its shape, and the modelled 404 when it names no dataset.
#[tokio::test]
async fn the_addressed_dataset_decides_the_refusal() {
    let router = router();

    // (case, the datasetId the path carried, the status and message it earns). `DatasetId` is
    // `^[a-zA-Z0-9_-]{1,110}$`, so the two length rows are built rather than written out.
    let rows: [(&str, String, u16, &str); 4] = [
        (
            "an identifier carrying a character the shape does not admit",
            "demo.dataset".to_string(),
            400,
            "Specify a datasetId containing 1 to 110 letters, numbers, underscores, or hyphens",
        ),
        (
            "an identifier one character past the maximum",
            "d".repeat(111),
            400,
            "Specify a datasetId containing 1 to 110 letters, numbers, underscores, or hyphens",
        ),
        (
            "a well-formed identifier naming no dataset of the account",
            "no_such_dataset".to_string(),
            404,
            "Dataset not found",
        ),
        (
            // The longest identifier the shape admits, so the refusal is about the dataset and
            // not about the identifier.
            "the longest identifier the shape admits, naming no dataset",
            "d".repeat(110),
            404,
            "Dataset not found",
        ),
    ];

    for (case, dataset_id, expected_status, expected_message) in rows {
        let (status, answered) = start_generation(
            &router,
            &dataset_id,
            "nightly_run",
            cloud_watch_source(Some("2026-01-01T00:00:00Z"), Some("2026-01-08T00:00:00Z")),
        )
        .await;
        assert_eq!(
            (status, message(&answered)),
            (expected_status, expected_message),
            "case {case:?}: expected HTTP {expected_status} stating {expected_message:?}, got \
             {status} with {answered}"
        );
    }
}

/// A `clientToken` identifies ONE request: the same token beside the same payload replays the
/// generation it started, and beside any other payload it is a second request this plane
/// cannot answer with that generation.
#[tokio::test]
async fn a_replayed_client_token_answers_with_the_generation_it_started() {
    let router = router();
    let dataset_id = active_dataset(&router, "idempotency").await;
    let token = "dataset-generation-token-0123456789-abcdefghij";
    let source = cloud_watch_source(Some("2026-01-01T00:00:00Z"), Some("2026-01-08T00:00:00Z"));
    let body = json!({"name": "nightly_run", "source": source, "clientToken": token});

    let (status, started) = call(
        &router,
        "POST",
        &format!("/datasets/{dataset_id}/generations"),
        Some(body.clone()),
    )
    .await;
    assert_eq!(
        status, 202,
        "expected the first start accepted, got {status} with {started}"
    );

    let (status, replayed) = call(
        &router,
        "POST",
        &format!("/datasets/{dataset_id}/generations"),
        Some(body),
    )
    .await;
    assert_eq!(
        (status, text(&replayed, "generationId")),
        (202, text(&started, "generationId")),
        "expected the replay to answer with the generation the token already started, got \
         {status} with {replayed}"
    );

    let mut different = json!({
        "name": "another_run",
        "source": cloud_watch_source(Some("2026-01-01T00:00:00Z"), Some("2026-01-08T00:00:00Z")),
        "clientToken": token,
    });
    different["description"] = json!("a different payload under the same token");
    let (status, refused) = call(
        &router,
        "POST",
        &format!("/datasets/{dataset_id}/generations"),
        Some(different),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused)),
        (409, "ConflictException"),
        "expected the same token beside another payload to conflict, got {status} with {refused}"
    );

    // And a start with no token at all conflicts with the generation already running on that
    // dataset: "a dataset can have only one generation in progress at a time".
    let (status, second) = start_generation(
        &router,
        &dataset_id,
        "second_run",
        cloud_watch_source(Some("2026-01-01T00:00:00Z"), Some("2026-01-08T00:00:00Z")),
    )
    .await;
    assert_eq!(
        (status, error_code(&second)),
        (409, "ConflictException"),
        "expected a second generation of one dataset to conflict, got {status} with {second}"
    );
}
