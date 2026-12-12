// SPDX-License-Identifier: CC0-1.0

//! End-to-end behaviour of the INGESTION an S3-sourced data-integration flow is triggered
//! by, driven over the real wire path: a restJson1 request through the router into the
//! mounted service, with the emulator's own Amazon S3 mounted beside it on the same engine,
//! so every object a case stages is an object a client staged and every run it asserts is one
//! a client reads.
//!
//! RULE under test: a flow a caller writes runs when the data at one of its sources changes,
//! and for an S3 source the change is an OBJECT appearing under
//! `s3://<bucketName>/<prefix>/` — the trigger that source's own `prefix` member documents
//! ("To trigger data ingestion, S3 files need to be put under
//! `s3://<i>bucketName</i>/<i>prefix</i>/`"). So one run begins per object that comes to sit
//! under the prefix the flow reads, reporting that object as its source and as the location
//! its `arguments` carries; an object outside the prefix begins none; an object already read
//! begins no second run; and a flow pointed at another prefix is followed at the source it
//! now reads.
//!
//! Nothing here seeds the run store: every run a case asserts was begun by the service
//! itself, from an object Amazon S3 holds.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_supplychain_galaxypublicapigateway::state::service_state;
use service_com_amazonaws_supplychain_galaxypublicapigateway::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these cases sign for, and the one the object store is addressed at.
const REGION: &str = "us-east-1";

/// The bucket the cases stage their objects in.
const BUCKET: &str = "supply-landing";

/// How long a case waits for the ingestion to have caught up with the objects it staged
/// before it gives up.
///
/// Generous: the case looks again until the runs it expects are there, so this bounds only
/// how long a BROKEN emulator is waited for, and nothing here is asserted about how fast the
/// host got there.
const CONVERGE_WITHIN: Duration = Duration::from_secs(60);

/// How long one look waits before the next, so a case that is waiting is not spinning.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(50);

/// The emulator under test: one engine, this service and the object store mounted on it the
/// way the assembled router mounts every service.
struct Emulator {
    router: MultiServiceRouter,
    /// The SAME engine the service was built from, so a case can read the store the handlers
    /// answer from.
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Pinned off, so the suite is independent of the process-wide switch.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router, engine }
    }

    /// Send one request to this service and return its HTTP status and JSON body.
    async fn send(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let body_bytes = match &body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serialize request body")),
            None => Bytes::new(),
        };
        let credential = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/scn/aws4_request, \
             SignedHeaders=host, Signature=00"
        );
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://scn.{REGION}.amazonaws.com{path}"))
            .header("host", format!("scn.{REGION}.amazonaws.com"))
            .header("authorization", credential)
            .header("content-type", "application/json")
            .body(body_bytes)
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                panic!(
                    "{method} {path}: body is not JSON ({error}): {}",
                    String::from_utf8_lossy(&bytes)
                )
            })
        };
        (status, parsed)
    }

    /// An Amazon S3 client over this emulator's own in-process callback — the seam the
    /// ingestion lists its source through, so an object staged with this client is the object
    /// the ingestion comes to read.
    fn s3(&self) -> aws_sdk_s3::Client {
        let callback = smithy_server_runtime::EmbeddedEmulator::from_router(self.router.clone());
        let config = aws_sdk_s3::Config::builder()
            .behavior_version(aws_sdk_s3::config::BehaviorVersion::latest())
            .region(aws_sdk_s3::config::Region::new(REGION))
            .endpoint_url(format!("https://s3.{REGION}.amazonaws.com"))
            .force_path_style(true)
            .credentials_provider(callback.aws_credentials_provider())
            .http_client(callback.http_client())
            .retry_config(aws_sdk_s3::config::retry::RetryConfig::disabled())
            .timeout_config(aws_sdk_s3::config::timeout::TimeoutConfig::disabled())
            .identity_cache(aws_sdk_s3::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                aws_sdk_s3::config::StalledStreamProtectionConfig::disabled(),
            )
            .build();
        aws_sdk_s3::Client::from_conf(config)
    }

    /// A live instance of this account, returning its `instanceId`.
    async fn given_instance(&self) -> String {
        let (status, body) = self.send("POST", "/api/instance", Some(json!({}))).await;
        assert_eq!(
            status, 200,
            "setup: CreateInstance expected 200, got {status} with {body}"
        );
        body["instance"]["instanceId"]
            .as_str()
            .unwrap_or_else(|| panic!("setup: CreateInstance carried no instanceId: {body}"))
            .to_string()
    }

    /// The staging bucket, through Amazon S3's own `CreateBucket`.
    async fn given_bucket(&self) {
        let created = self.s3().create_bucket().bucket(BUCKET).send().await;
        assert!(
            created.is_ok(),
            "setup: Amazon S3 must create the staging bucket, got {created:?}"
        );
    }

    /// One object at `key`, through Amazon S3's own `PutObject` — the put the model names as
    /// the trigger for ingestion.
    async fn given_object(&self, key: &str) {
        let put = self
            .s3()
            .put_object()
            .bucket(BUCKET)
            .key(key)
            .body(aws_sdk_s3::primitives::ByteStream::from_static(
                b"id\n1\n",
            ))
            .send()
            .await;
        assert!(
            put.is_ok(),
            "setup: Amazon S3 must hold the object {key}, got {put:?}"
        );
    }

    /// A flow of `instance_id` reading the S3 source `prefix` of the staging bucket and
    /// writing to another prefix of it, created through `CreateDataIntegrationFlow`.
    async fn given_s3_sourced_flow(&self, instance_id: &str, name: &str, prefix: &str) {
        let (status, body) = self
            .send(
                "PUT",
                &flow_path(instance_id, name),
                Some(flow_request(prefix)),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup: CreateDataIntegrationFlow expected 200, got {status} with {body}"
        );
    }

    /// `UpdateDataIntegrationFlow` pointing the flow at the S3 source `prefix` instead.
    async fn point_flow_at(&self, instance_id: &str, name: &str, prefix: &str) {
        let (status, body) = self
            .send(
                "PATCH",
                &flow_path(instance_id, name),
                Some(json!({ "sources": [s3_source(prefix)] })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup: UpdateDataIntegrationFlow expected 200, got {status} with {body}"
        );
    }

    /// `DeleteDataIntegrationFlow`.
    async fn delete_flow(&self, instance_id: &str, name: &str) {
        let (status, body) = self
            .send("DELETE", &flow_path(instance_id, name), None)
            .await;
        assert_eq!(
            status, 200,
            "setup: DeleteDataIntegrationFlow expected 200, got {status} with {body}"
        );
    }

    /// The runs `ListDataIntegrationFlowExecutions` reports for one flow.
    async fn listed_runs(&self, instance_id: &str, flow: &str) -> Vec<Value> {
        let (status, body) = self
            .send(
                "GET",
                &format!(
                    "/api-data/data-integration/instance/{instance_id}/data-integration-flows/\
                     {flow}/executions"
                ),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "ListDataIntegrationFlowExecutions expected 200, got {status} with {body}"
        );
        body["flowExecutions"]
            .as_array()
            .unwrap_or_else(|| panic!("the listing carried no flowExecutions array: {body}"))
            .clone()
    }

    /// How many flows this store is still FOLLOWING the S3 sources of — read through the same
    /// accessor the handlers reach the store through, because a following that outlived its
    /// flow is work nothing observes from the outside.
    fn followed_flows(&self) -> usize {
        let state = service_state(&*self.engine).expect("the supplychain store");
        let store = state.lock();
        store.flow_watchers.len()
    }
}

/// The path both flow writes and the flow read address one flow at.
fn flow_path(instance_id: &str, name: &str) -> String {
    format!("/api/data-integration/instance/{instance_id}/data-integration-flows/{name}")
}

/// One S3 source configuration reading `prefix` of the staging bucket.
fn s3_source(prefix: &str) -> Value {
    json!({
        "sourceType": "S3",
        "sourceName": "landing",
        "s3Source": { "bucketName": BUCKET, "prefix": prefix },
    })
}

/// A create request for a flow reading `prefix` and writing to the exports prefix.
fn flow_request(prefix: &str) -> Value {
    json!({
        "sources": [s3_source(prefix)],
        "transformation": { "transformationType": "NONE" },
        "target": {
            "targetType": "S3",
            "s3Target": { "bucketName": BUCKET, "prefix": "exports" },
        },
    })
}

/// The `s3://<bucket>/<key>` URI one run over `key` reports.
fn location_of(key: &str) -> String {
    format!("s3://{BUCKET}/{key}")
}

/// Every member of one run that reports an S3 object, asserted: it names the object it read,
/// reports that object as the location its arguments carry, and is either still running or
/// has succeeded without a failure message.
fn assert_run_over_an_object(case: &str, run: &Value) -> String {
    let source = &run["sourceInfo"];
    assert_eq!(
        source["sourceType"].as_str(),
        Some("S3"),
        "case {case:?}: a run over an object reports the S3 source type, got {run}"
    );
    assert_eq!(
        source["s3Source"]["bucketName"].as_str(),
        Some(BUCKET),
        "case {case:?}: a run over an object names the bucket it read, got {run}"
    );
    assert!(
        source.get("datasetSource").is_none(),
        "case {case:?}: a run over an object names no dataset, got {run}"
    );
    let key = source["s3Source"]["key"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a run over an object names its key: {run}"))
        .to_string();
    let locations: Vec<String> = run["arguments"]["s3SourceLocations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a run carries its arguments: {run}"))
        .iter()
        .map(|value| value.as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        locations,
        vec![location_of(&key)],
        "case {case:?}: a run reports the object it read as its source location, got {run}"
    );
    assert!(
        run["startTime"].is_number(),
        "case {case:?}: a run carries the instant it began, got {run}"
    );
    match run["status"].as_str() {
        Some("IN_PROGRESS") => assert!(
            run.get("endTime").is_none() && run.get("message").is_none(),
            "case {case:?}: a run still in progress has not ended and has not failed, got {run}"
        ),
        Some("SUCCEEDED") => assert!(
            run["endTime"].is_number() && run.get("message").is_none(),
            "case {case:?}: a run that succeeded ended and carries no failure message, got {run}"
        ),
        other => panic!(
            "case {case:?}: an ingestion run is in progress or has succeeded, got {other:?} in \
             {run}"
        ),
    }
    key
}

/// The objects the runs of one flow report, as a set — so a case asserts WHICH objects were
/// ingested without depending on the order the ids happen to sort in.
async fn ingested_keys(emulator: &Emulator, case: &str, instance_id: &str, flow: &str) -> BTreeSet<String> {
    emulator
        .listed_runs(instance_id, flow)
        .await
        .iter()
        .map(|run| assert_run_over_an_object(case, run))
        .collect()
}

/// Look again until the runs of `flow` report exactly `expected`, or [`CONVERGE_WITHIN`]
/// passes — the condition is waited for, never a fixed time.
async fn await_ingested(
    emulator: &Emulator,
    case: &str,
    instance_id: &str,
    flow: &str,
    expected: &BTreeSet<String>,
) {
    let deadline = Instant::now() + CONVERGE_WITHIN;
    let mut seen = BTreeSet::new();
    while Instant::now() < deadline {
        seen = ingested_keys(emulator, case, instance_id, flow).await;
        if &seen == expected {
            return;
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
    panic!("case {case:?}: expected the flow to have ingested {expected:?}, got {seen:?}");
}

/// The keys `keys` as the set a case expects.
fn expected_set(keys: &[&str]) -> BTreeSet<String> {
    keys.iter().map(|key| (*key).to_string()).collect()
}

/// RULE: the objects that trigger a flow's ingestion are the ones under
/// `s3://<bucketName>/<prefix>/`, each beginning one run that reports that object — and an
/// object that is not under that folder triggers nothing.
#[tokio::test]
async fn an_object_put_under_a_flow_source_prefix_begins_one_run_over_that_object() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;
    emulator.given_bucket().await;

    // Rows differ along the shape of the source and of what is staged under it: how the
    // prefix spells the folder, how many objects sit under it, how deep they sit, and which
    // staged objects sit outside it. Every row's objects stay in the bucket, so each later
    // flow is also surrounded by objects it must not read.
    let rows: &[(&str, &str, &[&str], &[&str])] = &[
        (
            "one object under a plain prefix",
            "orders",
            &["orders/2026-01-01.csv"],
            &["orders/2026-01-01.csv"],
        ),
        (
            "the prefix spelled with its delimiter",
            "inbound/",
            &["inbound/first.csv"],
            &["inbound/first.csv"],
        ),
        (
            "two objects under one prefix",
            "pairs",
            &["pairs/a.csv", "pairs/b.csv"],
            &["pairs/a.csv", "pairs/b.csv"],
        ),
        (
            "an object nested deeper under the prefix",
            "deep",
            &["deep/2026/01/01.json"],
            &["deep/2026/01/01.json"],
        ),
        (
            "a key that only starts with the prefix",
            "edge",
            &["edge/under.csv", "edgecase.csv"],
            &["edge/under.csv"],
        ),
        (
            "an object under another prefix of the same bucket",
            "scoped",
            &["scoped/mine.csv", "elsewhere/theirs.csv"],
            &["scoped/mine.csv"],
        ),
        (
            "a nested prefix path",
            "raw/orders",
            &["raw/orders/one.csv", "raw/other/two.csv"],
            &["raw/orders/one.csv"],
        ),
    ];

    for (index, (case, prefix, staged, expected)) in rows.iter().enumerate() {
        for key in *staged {
            emulator.given_object(key).await;
        }
        let flow = format!("s3-sourced-{index}");
        emulator
            .given_s3_sourced_flow(&instance_id, &flow, prefix)
            .await;
        await_ingested(
            &emulator,
            case,
            &instance_id,
            &flow,
            &expected_set(expected),
        )
        .await;
    }
}

/// RULE: the trigger keeps holding for the life of the flow — an object put AFTER the flow
/// was written begins its own run, and an object the flow has already read begins no second
/// one, however long the flow goes on being followed.
#[tokio::test]
async fn an_object_put_after_the_write_begins_its_own_run_and_is_read_once() {
    let case = "objects arriving one after another";
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;
    emulator.given_bucket().await;
    emulator
        .given_s3_sourced_flow(&instance_id, "streaming", "stream")
        .await;

    // Nothing is under the prefix yet, so the flow has no run to report: the trigger is the
    // PUT, not the write.
    let begun = ingested_keys(&emulator, case, &instance_id, "streaming").await;
    assert!(
        begun.is_empty(),
        "case {case:?}: a flow whose source holds no object yet has no run, got {begun:?}"
    );

    // The first object arrives: one run, over that object.
    emulator.given_object("stream/first.csv").await;
    await_ingested(
        &emulator,
        case,
        &instance_id,
        "streaming",
        &expected_set(&["stream/first.csv"]),
    )
    .await;
    let first_run = emulator.listed_runs(&instance_id, "streaming").await;
    let first_id = first_run[0]["executionId"].as_str().unwrap_or_default().to_string();

    // ... and the second: its own run, beside the first, which is not begun again however
    // many rounds the following makes.
    emulator.given_object("stream/second.csv").await;
    await_ingested(
        &emulator,
        case,
        &instance_id,
        "streaming",
        &expected_set(&["stream/first.csv", "stream/second.csv"]),
    )
    .await;

    // The run of the first object is the very run that began then, and it SETTLES on its own
    // — the clock owes it its terminal status — which is what a client polling for the
    // ingestion to finish converges on.
    let deadline = Instant::now() + CONVERGE_WITHIN;
    let mut settled = Value::Null;
    while Instant::now() < deadline {
        let runs = emulator.listed_runs(&instance_id, "streaming").await;
        assert_eq!(
            runs.len(),
            2,
            "case {case:?}: each object is read once, so two objects are two runs, got {runs:?}"
        );
        settled = runs
            .iter()
            .find(|run| run["executionId"].as_str() == Some(first_id.as_str()))
            .unwrap_or_else(|| {
                panic!("case {case:?}: the run of the first object keeps its id: {runs:?}")
            })
            .clone();
        if settled["status"].as_str() == Some("SUCCEEDED") {
            break;
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
    assert_eq!(
        settled["status"].as_str(),
        Some("SUCCEEDED"),
        "case {case:?}: an ingestion run settles on its terminal status, got {settled}"
    );
    assert!(
        settled["endTime"].is_number(),
        "case {case:?}: a settled run carries the instant it ended, got {settled}"
    );
}

/// RULE: a flow is followed at the source it reads NOW, so an update that points it at
/// another prefix brings the objects THERE in — and a delete ends the following, since a flow
/// that is gone reads nothing.
#[tokio::test]
async fn a_flow_is_followed_at_the_source_its_definition_now_names() {
    let case = "a flow pointed at another prefix";
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;
    emulator.given_bucket().await;
    emulator.given_object("left/one.csv").await;
    emulator.given_object("right/two.csv").await;

    emulator
        .given_s3_sourced_flow(&instance_id, "repointed", "left")
        .await;
    await_ingested(
        &emulator,
        case,
        &instance_id,
        "repointed",
        &expected_set(&["left/one.csv"]),
    )
    .await;

    // Pointed at the other prefix: the object there is a source change this flow had not
    // seen, so it gets its own run, and the run of the object the flow read before stays
    // exactly as it was.
    emulator
        .point_flow_at(&instance_id, "repointed", "right")
        .await;
    await_ingested(
        &emulator,
        case,
        &instance_id,
        "repointed",
        &expected_set(&["left/one.csv", "right/two.csv"]),
    )
    .await;

    // And the delete takes the flow's runs with it and leaves nothing following its source.
    emulator.delete_flow(&instance_id, "repointed").await;
    let deadline = Instant::now() + CONVERGE_WITHIN;
    while Instant::now() < deadline && emulator.followed_flows() > 0 {
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
    assert_eq!(
        emulator.followed_flows(),
        0,
        "case {case:?}: a flow that is gone is followed no longer"
    );
}
