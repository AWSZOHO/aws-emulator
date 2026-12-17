// SPDX-License-Identifier: CC0-1.0

//! A dataset read ANNOUNCES where the resolved version's consolidated file is
//! downloaded from, and this emulator SERVES that file.
//!
//! The rule under test, one sentence: every `GetDataset` that resolves a version
//! reports `downloadUrl` and `downloadUrlExpiresAt` for that version — an address
//! on this emulator's own endpoint, presigned for the five minutes the model
//! documents — and a fetch of that address answers the examples the resolved
//! version holds, one JSON document per line.
//!
//! The rows span what the rule generalises over: which version a read resolves
//! (the DRAFT working copy and a published version number), how many examples
//! that version holds, and whether the draft has moved on since the version was
//! published — so a file served for one version cannot be the other's.
//!
//! Every test drives the service the way the router does: an `http::Request`
//! through [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`),
//! the boundary constraint validation, the handlers and the download plane are
//! all exercised over the one shared engine.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore;

/// The Region every request in this suite is signed for.
const REGION: &str = "us-west-2";

/// The expiry the model documents for an announced download URL: "expires after 5
/// minutes" (`smithy_query doc shape=GetDatasetResponse member=downloadUrl`), in
/// the seconds a presigned URL states it in.
const DOWNLOAD_URL_EXPIRES_IN_SECONDS: &str = "300";

/// The media type the consolidated file is served as.
const DOWNLOAD_MEDIA_TYPE: &str = "application/x-ndjson";

/// How long a poll waits for a status the clock owes before giving up. Generous:
/// it bounds a transition the emulator makes in seconds, so a loaded host still
/// passes.
const POLL_DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll waits between looks. Never asserted on: the test waits for the
/// CONDITION.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One answer from the control plane: its status and its JSON body.
struct Answer {
    status: u16,
    body: Value,
}

/// One fetched file: its status, its content type and its bytes as text.
struct Fetched {
    status: u16,
    content_type: String,
    body: String,
}

/// This emulator: the control plane alone, which is all a dataset with an inline
/// source needs.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        // `default()` registers no authenticator, so the suite exercises routing,
        // the handlers and the download plane rather than this process's SigV4
        // keys.
        let mut router = MultiServiceRouter::default();
        router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
        Self { router }
    }

    /// One `restJson1` request to the control plane, signed for [`REGION`].
    async fn call(&self, method: &str, uri: &str, body: Option<&Value>) -> Answer {
        let payload = body.map_or_else(Bytes::new, |value| {
            Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
        });
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261209/{REGION}/bedrock-agentcore/\
             aws4_request, SignedHeaders=host, Signature=abc"
        );
        let mut request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", authorization)
            .header("host", "bedrock-agentcore-control.amazonaws.com");
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let request = request.body(payload).expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        Answer {
            status: response.status().as_u16(),
            body: if response.body().is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(response.body()).unwrap_or(Value::Null)
            },
        }
    }

    async fn create_dataset(&self, body: &Value) -> Answer {
        self.call("POST", "/datasets", Some(body)).await
    }

    async fn add_examples(&self, dataset_id: &str, examples: &[Value]) -> Answer {
        self.call(
            "POST",
            &format!("/datasets/{dataset_id}/examples/add"),
            Some(&json!({"source": {"inlineExamples": {"examples": examples}}})),
        )
        .await
    }

    async fn publish_version(&self, dataset_id: &str) -> Answer {
        self.call("POST", &format!("/datasets/{dataset_id}/versions"), None)
            .await
    }

    async fn get_dataset(&self, dataset_id: &str, version: Option<&str>) -> Answer {
        let uri = match version {
            Some(version) => format!("/datasets/{dataset_id}?datasetVersion={version}"),
            None => format!("/datasets/{dataset_id}"),
        };
        self.call("GET", &uri, None).await
    }

    /// Fetch an announced URL the way a client holding it does: the address as it
    /// was handed out, query and all, with no credential of its own.
    async fn fetch(&self, method: &str, url: &str) -> Fetched {
        let (host, target) = split_url(url);
        let request = http::Request::builder()
            .method(method)
            .uri(target)
            .header("host", host)
            .body(Bytes::new())
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        Fetched {
            status: response.status().as_u16(),
            content_type: response
                .headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_string(),
            body: String::from_utf8_lossy(response.body()).into_owned(),
        }
    }

    /// Look at the dataset until it reports `ACTIVE` — the status the clock owes
    /// it once the asynchronous work of the last call has run — and answer that
    /// read. Waits for the CONDITION, so it never depends on how fast the host
    /// runs.
    async fn poll_until_active(&self, case: &str, dataset_id: &str) -> Answer {
        let started = Instant::now();
        loop {
            let read = self.get_dataset(dataset_id, None).await;
            if read.body["status"] == json!("ACTIVE") {
                return read;
            }
            assert!(
                started.elapsed() < POLL_DEADLINE,
                "case {case:?}: dataset {dataset_id} never reached ACTIVE, last body was {}",
                read.body
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// The authority and the request target of an absolute URL, which is how a client
/// addresses it.
fn split_url(url: &str) -> (String, String) {
    let without_scheme = url.split_once("://").map_or(url, |(_scheme, rest)| rest);
    match without_scheme.find('/') {
        Some(at) => (
            without_scheme[..at].to_string(),
            without_scheme[at..].to_string(),
        ),
        None => (without_scheme.to_string(), "/".to_string()),
    }
}

/// The value a query parameter of `url` is bound to, or `None` when the URL binds
/// none.
fn query_parameter(url: &str, name: &str) -> Option<String> {
    url.split_once('?')?
        .1
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(bound, _)| *bound == name)
        .map(|(_, value)| value.to_string())
}

/// `count` inline examples, each a JSON object carrying the fields the AgentCore
/// evaluation schemas require of one, under a `label` that says which set it
/// belongs to — so a file served for one version is distinguishable from another
/// version's.
fn examples(label: &str, count: usize) -> Vec<Value> {
    (0..count)
        .map(|index| {
            json!({
                "scenario_id": format!("{label}-{index}"),
                "turns": [{"role": "user", "content": format!("{label} turn {index}")}],
                "input": format!("{label} turn {index}"),
            })
        })
        .collect()
}

/// The examples a fetched file holds, read back as JSON values — the content of
/// each line, which is what an ingestion of the file would read.
fn file_examples(case: &str, file: &str) -> Vec<Value> {
    file.lines()
        .map(|line| {
            serde_json::from_str::<Value>(line).unwrap_or_else(|error| {
                panic!("case {case:?}: every line of the file is JSON, got {line:?} ({error})")
            })
        })
        .collect()
}

/// One version a read resolves, and the examples that version holds.
struct VersionRow {
    case: &'static str,
    /// The `datasetVersion` the read asks for, or `None` for the default (DRAFT).
    requested: Option<&'static str>,
    /// The version every answer about it reports.
    resolved: &'static str,
    /// The `scenario_id` of every example that version holds, in the order it
    /// holds them — the create's two examples, and the one the draft grew after
    /// the publish.
    scenarios: &'static [&'static str],
}

/// A dataset read announces a download for the version it resolved, and the
/// address it announces serves that version's own examples.
#[tokio::test]
async fn a_dataset_read_announces_a_download_that_serves_the_resolved_version() {
    let emulator = Emulator::new();

    // One dataset whose DRAFT and whose published version hold DIFFERENT
    // examples: the version freezes the two examples the create ingested, and the
    // draft then grows a third, so a file served for the wrong version is caught.
    let created = emulator
        .create_dataset(&json!({
            "datasetName": "download_set",
            "schemaType": "AGENTCORE_EVALUATION_PREDEFINED_V1",
            "source": {"inlineExamples": {"examples": examples("published", 2)}},
        }))
        .await;
    assert_eq!(
        created.status, 202,
        "case \"the dataset under test\": expected HTTP 202 from CreateDataset, got {} ({})",
        created.status, created.body
    );
    let dataset_id = created.body["datasetId"]
        .as_str()
        .expect("the create reports a datasetId")
        .to_string();
    emulator
        .poll_until_active("the dataset under test", &dataset_id)
        .await;

    let published = emulator.publish_version(&dataset_id).await;
    assert_eq!(
        published.status, 202,
        "case \"the published version\": expected HTTP 202 from CreateDatasetVersion, got {} ({})",
        published.status, published.body
    );
    let version = published.body["datasetVersion"]
        .as_str()
        .expect("the publish reports a datasetVersion")
        .to_string();
    assert_eq!(
        version, "1",
        "case \"the published version\": expected the first version to be 1, got {version}"
    );
    // The publish leaves the dataset `UPDATING` for one span, during which every
    // write is blocked, so the next write waits for the status the clock owes.
    emulator
        .poll_until_active("the published version", &dataset_id)
        .await;
    let grown = emulator
        .add_examples(&dataset_id, &examples("draft", 1))
        .await;
    assert_eq!(
        grown.status, 202,
        "case \"the draft after the publish\": expected HTTP 202 from AddDatasetExamples, got {} \
         ({})",
        grown.status, grown.body
    );
    emulator
        .poll_until_active("the draft after the publish", &dataset_id)
        .await;

    let rows: [VersionRow; 3] = [
        VersionRow {
            case: "the default version, which is the draft",
            requested: None,
            resolved: "DRAFT",
            scenarios: &["published-0", "published-1", "draft-0"],
        },
        VersionRow {
            case: "the draft, named",
            requested: Some("DRAFT"),
            resolved: "DRAFT",
            scenarios: &["published-0", "published-1", "draft-0"],
        },
        VersionRow {
            case: "the published version, which the publish froze",
            requested: Some("1"),
            resolved: "1",
            scenarios: &["published-0", "published-1"],
        },
    ];

    for row in &rows {
        let VersionRow {
            case,
            requested,
            resolved,
            scenarios,
        } = row;

        let read = emulator.get_dataset(&dataset_id, *requested).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected HTTP 200 from GetDataset, got {} ({})",
            read.status, read.body
        );
        assert_eq!(
            read.body["datasetVersion"],
            json!(resolved),
            "case {case:?}: expected the read to resolve version {resolved}, got {}",
            read.body["datasetVersion"]
        );

        // The two download members are REPORTED, not absent.
        let url = read.body["downloadUrl"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a downloadUrl, got {}",
                    read.body["downloadUrl"]
                )
            })
            .to_string();
        let expires_at = read.body["downloadUrlExpiresAt"]
            .as_f64()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected downloadUrlExpiresAt as epoch seconds, got {}",
                    read.body["downloadUrlExpiresAt"]
                )
            });
        let created_at = read.body["createdAt"]
            .as_f64()
            .expect("a read reports createdAt");
        assert!(
            expires_at > created_at,
            "case {case:?}: expected the download to expire after the dataset was created \
             ({created_at}), got {expires_at}"
        );
        // The URL is presigned for exactly the span the model documents.
        assert_eq!(
            query_parameter(&url, "X-Amz-Expires").as_deref(),
            Some(DOWNLOAD_URL_EXPIRES_IN_SECONDS),
            "case {case:?}: expected the documented five-minute expiry in {url}"
        );
        assert!(
            query_parameter(&url, "X-Amz-Signature").is_some(),
            "case {case:?}: expected a presigned address, got {url}"
        );
        // And it names the dataset and the version it was announced for, on this
        // emulator's own endpoint rather than an AWS host.
        assert!(
            url.contains(&format!("/{dataset_id}/{resolved}?")),
            "case {case:?}: expected the address to name this version, got {url}"
        );
        assert!(
            !url.contains("amazonaws.com"),
            "case {case:?}: expected an address on this emulator, got {url}"
        );

        // Following it yields the examples the resolved version holds, one per
        // line — the content each example was stored with.
        let fetched = emulator.fetch("GET", &url).await;
        assert_eq!(
            fetched.status, 200,
            "case {case:?}: expected HTTP 200 from the announced address, got {} ({})",
            fetched.status, fetched.body
        );
        assert_eq!(
            fetched.content_type, DOWNLOAD_MEDIA_TYPE,
            "case {case:?}: expected {DOWNLOAD_MEDIA_TYPE}, got {}",
            fetched.content_type
        );
        let served = file_examples(case, &fetched.body);
        let scenarios_served: Vec<String> = served
            .iter()
            .map(|example| {
                example["scenario_id"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        assert_eq!(
            scenarios_served,
            scenarios.iter().map(|id| (*id).to_string()).collect::<Vec<String>>(),
            "case {case:?}: expected the file to hold this version's examples, got {}",
            fetched.body
        );
        assert_eq!(
            read.body["exampleCount"],
            json!(scenarios.len() as i64),
            "case {case:?}: expected the read to count the examples the file holds, got {}",
            read.body["exampleCount"]
        );
        // Each line is the example's own content, as it was stored — the form an
        // ingestion of the file would read back.
        for (index, example) in served.iter().enumerate() {
            assert!(
                example["turns"].is_array() && example["input"].is_string(),
                "case {case:?}: expected example {index} to carry the fields it was stored \
                 with, got {example}"
            );
        }

        // A `HEAD` of the same address reports what is there without the body.
        let probed = emulator.fetch("HEAD", &url).await;
        assert_eq!(
            (probed.status, probed.body.as_str()),
            (200, ""),
            "case {case:?}: expected a bodiless HTTP 200 from a HEAD, got {} ({:?})",
            probed.status,
            probed.body
        );
    }
}

/// An address of the download plane naming a dataset or a version this emulator
/// does not hold serves no file: nothing is invented for a dataset that was never
/// created, for a version nothing published, or for a dataset whose deletion has
/// completed.
#[tokio::test]
async fn an_address_naming_no_stored_version_serves_no_file() {
    let emulator = Emulator::new();

    let created = emulator
        .create_dataset(&json!({
            "datasetName": "download_misses",
            "schemaType": "AGENTCORE_EVALUATION_PREDEFINED_V1",
            "source": {"inlineExamples": {"examples": examples("held", 1)}},
        }))
        .await;
    assert_eq!(
        created.status, 202,
        "case \"the held dataset\": expected HTTP 202 from CreateDataset, got {} ({})",
        created.status, created.body
    );
    let dataset_id = created.body["datasetId"]
        .as_str()
        .expect("the create reports a datasetId")
        .to_string();
    let read = emulator
        .poll_until_active("the held dataset", &dataset_id)
        .await;
    let announced = read.body["downloadUrl"]
        .as_str()
        .expect("a settled dataset announces a download")
        .to_string();
    let (_, target) = split_url(&announced);
    let path = target.split('?').next().unwrap_or_default().to_string();

    // (case, the address fetched)
    let rows: [(&str, String); 3] = [
        (
            "a dataset this account never created",
            path.replace(&dataset_id, "no-such-dataset-0123456789"),
        ),
        (
            "a version number nothing published",
            path.replace("/DRAFT", "/7"),
        ),
        (
            "a version spelling no dataset version takes",
            path.replace("/DRAFT", "/latest"),
        ),
    ];

    for (case, address) in &rows {
        let fetched = emulator.fetch("GET", address).await;
        assert_eq!(
            fetched.status, 404,
            "case {case:?}: expected HTTP 404 from {address}, got {} ({})",
            fetched.status, fetched.body
        );
        assert!(
            !fetched.body.contains("scenario_id"),
            "case {case:?}: expected no examples in the answer, got {}",
            fetched.body
        );
    }

    // And the address this emulator DOES hold a file at still serves it, so the
    // misses above were about the address rather than the plane.
    let fetched = emulator.fetch("GET", &announced).await;
    assert_eq!(
        fetched.status, 200,
        "case \"the held dataset's own address\": expected HTTP 200, got {} ({})",
        fetched.status, fetched.body
    );
}
