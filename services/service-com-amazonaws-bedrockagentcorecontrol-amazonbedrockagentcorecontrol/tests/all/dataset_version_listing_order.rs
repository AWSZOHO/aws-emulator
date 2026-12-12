// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the ORDER `ListDatasetVersions` reports a dataset's
//! published versions in.
//!
//! The rule under test: the listing reports the published versions "sorted by version
//! number descending (newest first)" (`smithy_query doc shape=ListDatasetVersions`), so
//! the first element is the latest published version with its own counts, and a paginated
//! walk visits them in that same order.
//!
//! Every test drives the service the way the router does: an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`), the boundary
//! constraint validation and the handlers are all exercised. The store is the one shared
//! engine, so what one request writes is what the next request reads.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore;

/// The region the tests sign for.
const REGION: &str = "us-west-2";

/// How long a poll waits for a status the clock owes before giving up. Generous: it
/// bounds a transition the emulator makes in seconds, so a loaded host still passes.
const POLL_DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll waits between looks. Short enough that the loop is cheap, and never
/// asserted on: the test waits for the CONDITION.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The transient statuses a dataset leaves on its own, in which "all writes are blocked"
/// (`smithy_query shape=DatasetStatus`).
const TRANSIENT_STATUSES: [&str; 2] = ["CREATING", "UPDATING"];

/// A `DatasetSchemaType` value, from `smithy_query shape=DatasetSchemaType`.
const SIMULATED: &str = "AGENTCORE_EVALUATION_SIMULATED_V1";

/// This emulator: the control plane over one shared engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        // `default()` registers no authenticator, so the suite exercises routing and the
        // handlers rather than this process's SigV4 keys.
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
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261029/{REGION}/bedrock-agentcore/\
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
        Answer::of(self.router.dispatch(request).await)
    }

    /// `GetDataset`: `GET /datasets/{datasetId}`.
    async fn get_dataset(&self, dataset_id: &str) -> Answer {
        self.call("GET", &format!("/datasets/{dataset_id}"), None)
            .await
    }

    /// `CreateDatasetVersion`: `POST /datasets/{datasetId}/versions`.
    async fn publish(&self, case: &str, dataset_id: &str) -> String {
        let published = self
            .call(
                "POST",
                &format!("/datasets/{dataset_id}/versions"),
                Some(&json!({})),
            )
            .await;
        assert_eq!(
            published.status, 202,
            "case {case:?}: expected HTTP 202 from CreateDatasetVersion, got {} and body {}",
            published.status, published.body
        );
        published.text("datasetVersion")
    }

    /// `AddDatasetExamples`: `POST /datasets/{datasetId}/examples/add`.
    async fn add_examples(&self, case: &str, dataset_id: &str, examples: Vec<Value>) {
        let added = self
            .call(
                "POST",
                &format!("/datasets/{dataset_id}/examples/add"),
                Some(&json!({"source": {"inlineExamples": {"examples": examples}}})),
            )
            .await;
        assert_eq!(
            added.status, 202,
            "case {case:?}: expected HTTP 202 from AddDatasetExamples, got {} and body {}",
            added.status, added.body
        );
    }

    /// `ListDatasetVersions`: `POST /datasets/{datasetId}/versions/list`.
    async fn list_versions(&self, dataset_id: &str, body: &Value) -> Answer {
        self.call(
            "POST",
            &format!("/datasets/{dataset_id}/versions/list"),
            Some(body),
        )
        .await
    }

    /// Create a dataset holding one example, settled and ready to publish from.
    async fn settled_dataset(&self, case: &str, name: &str) -> String {
        let created = self
            .call(
                "POST",
                "/datasets",
                Some(&json!({
                    "datasetName": name,
                    "schemaType": SIMULATED,
                    "source": {"inlineExamples": {"examples": [example(0)]}},
                })),
            )
            .await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: expected HTTP 202 from CreateDataset, got {} and body {}",
            created.status, created.body
        );
        let dataset_id = created.text("datasetId");
        self.poll_until_settled(case, &dataset_id).await;
        dataset_id
    }

    /// Look at the dataset until it reports a status the clock has SETTLED it in. Waits
    /// for the CONDITION: it polls until the status holds or [`POLL_DEADLINE`] passes, so
    /// it never depends on how fast the host runs.
    async fn poll_until_settled(&self, case: &str, dataset_id: &str) -> Answer {
        let started = Instant::now();
        loop {
            let read = self.get_dataset(dataset_id).await;
            if !TRANSIENT_STATUSES.contains(&read.text("status").as_str()) {
                return read;
            }
            assert!(
                started.elapsed() < POLL_DEADLINE,
                "case {case:?}: dataset {dataset_id} never settled, last read was status {:?} \
                 and body {}",
                read.text("status"),
                read.body
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// One answer from the emulator: its status and its JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    fn of(response: http::Response<Bytes>) -> Self {
        let status = response.status().as_u16();
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Self { status, body }
    }

    fn text(&self, member: &str) -> String {
        self.body
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The `versions` a listing answered.
    fn versions(&self) -> Vec<Value> {
        self.body
            .get("versions")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    /// Each listed version's `datasetVersion`, in the order the listing reported them.
    fn listed_versions(&self) -> Vec<String> {
        self.versions()
            .iter()
            .map(|version| {
                version
                    .get("datasetVersion")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            })
            .collect()
    }

    /// Each listed version's `exampleCount`, in the order the listing reported them.
    fn listed_counts(&self) -> Vec<i64> {
        self.versions()
            .iter()
            .map(|version| {
                version
                    .get("exampleCount")
                    .and_then(Value::as_i64)
                    .unwrap_or(i64::MIN)
            })
            .collect()
    }

    /// The `nextToken` a page handed back, if any.
    fn next_token(&self) -> Option<String> {
        self.body
            .get("nextToken")
            .and_then(Value::as_str)
            .map(ToString::to_string)
    }
}

/// One example of an AgentCore evaluation dataset, keyed by the scenario it is.
fn example(index: usize) -> Value {
    json!({
        "scenario_id": format!("scenario-{index}"),
        "input": format!("turn {index}"),
    })
}

/// How many versions the suite publishes. Each publication snapshots a draft holding one
/// more example than the last, so a transposed listing shows up in the counts as well as
/// in the version numbers.
const PUBLISHED: usize = 3;

/// The published versions are reported newest first, each carrying its own counts, and a
/// paginated walk visits them in that same order.
#[tokio::test]
async fn published_versions_are_listed_newest_first() {
    let emulator = Emulator::new();
    let case = "three published versions";
    let dataset_id = emulator.settled_dataset(case, "version_order_set").await;

    // Version n snapshots a draft holding n examples, so each version's own example count
    // is its version number.
    for version in 1..=PUBLISHED {
        let published = emulator.publish(case, &dataset_id).await;
        assert_eq!(
            published,
            version.to_string(),
            "case {case:?}: versions are published in order, got {published:?}"
        );
        emulator.poll_until_settled(case, &dataset_id).await;
        if version < PUBLISHED {
            emulator
                .add_examples(case, &dataset_id, vec![example(version)])
                .await;
            emulator.poll_until_settled(case, &dataset_id).await;
        }
    }

    // The newest version is at the head, and every element's counts travel with it.
    let newest_first: Vec<String> = (1..=PUBLISHED).rev().map(|n| n.to_string()).collect();
    let newest_first_counts: Vec<i64> = (1..=PUBLISHED)
        .rev()
        .map(|n| i64::try_from(n).expect("a count that fits a Long"))
        .collect();
    let listed = emulator.list_versions(&dataset_id, &json!({})).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: expected HTTP 200 from ListDatasetVersions, got {} and body {}",
        listed.status, listed.body
    );
    assert_eq!(
        listed.listed_versions(),
        newest_first,
        "case {case:?}: expected the versions newest first, got {}",
        listed.body
    );
    assert_eq!(
        listed.listed_counts(),
        newest_first_counts,
        "case {case:?}: expected each version's own exampleCount beside it, got {}",
        listed.body
    );
    for version in listed.versions() {
        let number = version
            .get("datasetVersion")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            version.get("exampleCountByField"),
            Some(&json!({"turns": 0, "input": number.parse::<i64>().unwrap_or_default(), "actorProfile": 0})),
            "case {case:?}: version {number} reports the per-field counts of its own \
             snapshot, got {version}"
        );
    }

    // A paginated walk visits them in the same order: each page's `nextToken` resumes
    // strictly after the version the page ended on.
    for page_size in [1, 2] {
        let case = &format!("{case} paged {page_size} at a time");
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut body = json!({"maxResults": page_size});
            if let Some(token) = &token {
                body["nextToken"] = json!(token);
            }
            let page = emulator.list_versions(&dataset_id, &body).await;
            assert_eq!(
                page.status, 200,
                "case {case:?}: expected HTTP 200 from a page, got {} and body {}",
                page.status, page.body
            );
            let listed = page.listed_versions();
            assert!(
                !listed.is_empty() && listed.len() <= page_size,
                "case {case:?}: expected between one and {page_size} versions per page, got {}",
                page.body
            );
            walked.extend(listed);
            token = page.next_token();
            if token.is_none() {
                break;
            }
            assert!(
                walked.len() <= PUBLISHED,
                "case {case:?}: the walk reported more versions than the dataset holds: \
                 {walked:?}"
            );
        }
        assert_eq!(
            walked, newest_first,
            "case {case:?}: expected the paginated walk to visit the versions newest first, \
             got {walked:?}"
        );
    }
}
