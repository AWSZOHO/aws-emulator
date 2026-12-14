// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the IN-PLACE update of a dataset's examples.
//!
//! The rule under test: a write of an example under an id the DRAFT working copy already
//! holds REPLACES that example's stored document and takes the latest write position, so
//! every read of the working copy reports the LAST write of every id it holds, newest
//! last. `UpdateDatasetExamples` is the call that states which example each element is
//! about — "each element is a JSON object containing a required `exampleId` field
//! identifying the existing example, plus the replacement fields" (`smithy_query doc
//! shape=UpdateDatasetExamplesRequest member=examples`) — and the batch is one commit:
//! every id is resolved and every example checked against the dataset's schema BEFORE
//! anything is written, so a batch naming an id the draft does not hold is refused whole
//! with the working copy exactly as it was.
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

/// The `DatasetSchemaType` these datasets are created with, which keys an example by its
/// scenario (`smithy_query shape=DatasetSchemaType`).
const SIMULATED: &str = "AGENTCORE_EVALUATION_SIMULATED_V1";

/// The member a listing carries an example's own id under, and the member an update names
/// the example it is about by.
const EXAMPLE_ID: &str = "exampleId";

/// The field both AgentCore evaluation schemas key an example by.
const SCENARIO_ID: &str = "scenario_id";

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

    /// `CreateDataset`: `POST /datasets`, holding `examples` from the start.
    async fn create(&self, case: &str, name: &str, examples: &[Value]) -> String {
        let created = self
            .call(
                "POST",
                "/datasets",
                Some(&json!({
                    "datasetName": name,
                    "schemaType": SIMULATED,
                    "source": {"inlineExamples": {"examples": examples}},
                })),
            )
            .await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: expected HTTP 202 from CreateDataset, got {} and body {}",
            created.status, created.body
        );
        created.text("datasetId")
    }

    /// `GetDataset`: `GET /datasets/{datasetId}`.
    async fn get_dataset(&self, dataset_id: &str) -> Answer {
        self.call("GET", &format!("/datasets/{dataset_id}"), None)
            .await
    }

    /// `UpdateDatasetExamples`: `POST /datasets/{datasetId}/examples/update`.
    async fn update_examples(&self, dataset_id: &str, examples: &[Value]) -> Answer {
        self.call(
            "POST",
            &format!("/datasets/{dataset_id}/examples/update"),
            Some(&json!({"examples": examples})),
        )
        .await
    }

    /// `ListDatasetExamples`: `POST /datasets/{datasetId}/examples/list`.
    async fn list_examples(&self, dataset_id: &str) -> Answer {
        self.call(
            "POST",
            &format!("/datasets/{dataset_id}/examples/list"),
            Some(&json!({})),
        )
        .await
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

/// One answer from the emulator: its status, its error code and its JSON body.
struct Answer {
    status: u16,
    error_type: String,
    body: Value,
}

impl Answer {
    fn of(response: http::Response<Bytes>) -> Self {
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Self {
            status,
            error_type,
            body,
        }
    }

    fn text(&self, member: &str) -> String {
        self.body
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    fn number(&self, member: &str) -> i64 {
        self.body
            .get(member)
            .and_then(Value::as_i64)
            .unwrap_or(i64::MIN)
    }

    /// The `examples` a listing answered, each the example document itself.
    fn examples(&self) -> Vec<Value> {
        self.body
            .get("examples")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    /// The `exampleId` of each listed example, in the order the listing reported them.
    fn listed_ids(&self) -> Vec<String> {
        self.examples()
            .iter()
            .map(|example| {
                example
                    .get(EXAMPLE_ID)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            })
            .collect()
    }

    /// The listed example recorded under `example_id`, if the listing reports one.
    fn listed(&self, example_id: &str) -> Option<Value> {
        self.examples()
            .into_iter()
            .find(|example| example.get(EXAMPLE_ID).and_then(Value::as_str) == Some(example_id))
    }
}

/// An example of an AgentCore evaluation dataset, as a SOURCE carries it: the scenario it
/// is, and the turns written for that scenario.
fn scenario(scenario_id: &str, turn: &str) -> Value {
    json!({
        SCENARIO_ID: scenario_id,
        "turns": [{"input": turn}],
    })
}

/// The same example as an UPDATE carries it: the id it names the stored example by, plus
/// the replacement fields.
fn replacement(example_id: &str, turns: &[&str]) -> Value {
    let turns: Vec<Value> = turns.iter().map(|turn| json!({"input": turn})).collect();
    json!({
        EXAMPLE_ID: example_id,
        SCENARIO_ID: example_id,
        "turns": turns,
    })
}

/// Assert the listed example under `example_id` carries every member the request
/// submitted for it.
fn assert_rewritten(case: &str, listed: &Answer, example_id: &str, submitted: &Value) {
    let found = listed.listed(example_id).unwrap_or_else(|| {
        panic!(
            "case {case:?}: the listing reports the updated example {example_id:?}, got {}",
            listed.body
        )
    });
    let members = submitted
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: the submitted example is a JSON object"));
    for (member, value) in members {
        assert_eq!(
            found.get(member),
            Some(value),
            "case {case:?}: expected the listed example to carry {member:?} as submitted \
             ({value}), got {found}"
        );
    }
}

/// One batch of in-place updates, and what the working copy reports afterwards.
struct UpdateRow {
    case: &'static str,
    /// The dataset it runs against, which must be a `DatasetName`
    /// (`^[a-zA-Z][a-zA-Z0-9_]{0,47}$`).
    name: &'static str,
    /// The examples the create ingests, in order.
    at_create: Vec<Value>,
    /// The batch the update carries.
    batch: Vec<Value>,
    /// The `updatedCount` the call answers.
    updated_count: i64,
    /// The ids a listing reports afterwards, in order.
    listed: Vec<&'static str>,
}

/// An in-place update rewrites the examples it names and leaves every other one alone,
/// and the working copy reports its examples in the order they were last written.
///
/// The rows differ along what the rule generalises over: which example of the working copy
/// is rewritten (the only one, the first, the last), how many of them one batch rewrites,
/// the order the batch names them in, and a batch that names one example twice.
#[tokio::test]
async fn an_update_rewrites_the_named_examples_and_reports_them_last() {
    let emulator = Emulator::new();

    let rows: [UpdateRow; 6] = [
        UpdateRow {
            case: "the only example of the working copy",
            name: "update_only",
            at_create: vec![scenario("alpha", "first")],
            batch: vec![replacement("alpha", &["second", "and more"])],
            updated_count: 1,
            listed: vec!["alpha"],
        },
        UpdateRow {
            case: "the FIRST of three, which the listing then reports last",
            name: "update_first",
            at_create: vec![
                scenario("alpha", "first"),
                scenario("beta", "first"),
                scenario("gamma", "first"),
            ],
            batch: vec![replacement("alpha", &["second"])],
            updated_count: 1,
            listed: vec!["beta", "gamma", "alpha"],
        },
        UpdateRow {
            case: "the LAST of three, which is already last",
            name: "update_last",
            at_create: vec![
                scenario("alpha", "first"),
                scenario("beta", "first"),
                scenario("gamma", "first"),
            ],
            batch: vec![replacement("gamma", &["second"])],
            updated_count: 1,
            listed: vec!["alpha", "beta", "gamma"],
        },
        UpdateRow {
            case: "two of three, in the order the batch names them",
            name: "update_two",
            at_create: vec![
                scenario("alpha", "first"),
                scenario("beta", "first"),
                scenario("gamma", "first"),
            ],
            batch: vec![
                replacement("gamma", &["second"]),
                replacement("alpha", &["second", "and more"]),
            ],
            updated_count: 2,
            listed: vec!["beta", "gamma", "alpha"],
        },
        UpdateRow {
            case: "every example of the working copy",
            name: "update_all",
            at_create: vec![scenario("alpha", "first"), scenario("beta", "first")],
            batch: vec![
                replacement("beta", &["second"]),
                replacement("alpha", &["second"]),
            ],
            updated_count: 2,
            listed: vec!["beta", "alpha"],
        },
        UpdateRow {
            case: "one example named twice in one batch, which is one example",
            name: "update_twice",
            at_create: vec![scenario("alpha", "first"), scenario("beta", "first")],
            batch: vec![
                replacement("alpha", &["second"]),
                replacement("alpha", &["third", "and more"]),
            ],
            updated_count: 1,
            listed: vec!["beta", "alpha"],
        },
    ];

    // Every row's dataset is created first, so the span the clock owes each of them runs
    // beside the others rather than one row at a time.
    let mut datasets: Vec<(usize, String)> = Vec::new();
    for (at, row) in rows.iter().enumerate() {
        let dataset_id = emulator.create(row.case, row.name, &row.at_create).await;
        datasets.push((at, dataset_id));
    }

    for (at, dataset_id) in &datasets {
        let row = &rows[*at];
        let case = row.case;
        emulator.poll_until_settled(case, dataset_id).await;

        let updated = emulator.update_examples(dataset_id, &row.batch).await;
        assert_eq!(
            updated.status, 202,
            "case {case:?}: expected HTTP 202 from UpdateDatasetExamples, got {} and body {}",
            updated.status, updated.body
        );
        assert_eq!(
            updated.number("updatedCount"),
            row.updated_count,
            "case {case:?}: expected {} examples updated, got {}",
            row.updated_count,
            updated.body["updatedCount"]
        );
        assert_eq!(
            updated.text("datasetId"),
            *dataset_id,
            "case {case:?}: the update reports the dataset it rewrote, got {}",
            updated.body
        );
        assert_eq!(
            updated.text("status"),
            "UPDATING",
            "case {case:?}: an example mutation in progress reports UPDATING, got {}",
            updated.body
        );

        // The working copy reflects the LAST write of every id it holds, newest last, and
        // holds no more examples than it did before the update.
        let listed = emulator.list_examples(dataset_id).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected HTTP 200 from ListDatasetExamples, got {} and body {}",
            listed.status, listed.body
        );
        let expected: Vec<String> = row.listed.iter().map(|id| (*id).to_string()).collect();
        assert_eq!(
            listed.listed_ids(),
            expected,
            "case {case:?}: expected the examples in the order they were last written, got {}",
            listed.body
        );
        // The LAST element the batch carried for an id is the document that id now holds.
        for submitted in &row.batch {
            let example_id = submitted
                .get(EXAMPLE_ID)
                .and_then(Value::as_str)
                .expect("the submitted element names the example it is about");
            let last = row
                .batch
                .iter()
                .rfind(|element| {
                    element.get(EXAMPLE_ID).and_then(Value::as_str) == Some(example_id)
                })
                .expect("the batch carries the element it was read from");
            assert_rewritten(case, &listed, example_id, last);
        }

        let read = emulator.poll_until_settled(case, dataset_id).await;
        assert_eq!(
            read.number("exampleCount"),
            i64::try_from(row.at_create.len()).expect("the example count fits a Long"),
            "case {case:?}: an in-place update does not grow the working copy, got {}",
            read.body
        );
        assert_eq!(
            read.text("status"),
            "ACTIVE",
            "case {case:?}: the dataset settles ACTIVE after the mutation, got {}",
            read.body
        );
    }
}

/// One batch that must be refused whole, and the refusal it earns.
struct RefusalRow {
    case: &'static str,
    /// The batch the update carries.
    batch: Vec<Value>,
    status: u16,
    error_type: &'static str,
    /// The message the refusal states.
    message: String,
}

/// A batch the working copy cannot serve is rejected WHOLE: nothing of it is written, and
/// the refusal names what the caller has to correct.
///
/// The rows differ along what the rule generalises over: where in the batch the bad
/// element sits, how many ids are unknown, and whether the element names an example at
/// all or fails the dataset's own schema.
#[tokio::test]
async fn a_batch_the_working_copy_cannot_serve_is_rejected_whole() {
    let emulator = Emulator::new();
    let case = "a dataset holding two examples";
    let at_create = [scenario("alpha", "first"), scenario("beta", "first")];
    let dataset_id = emulator.create(case, "update_refused", &at_create).await;
    emulator.poll_until_settled(case, &dataset_id).await;

    let rows: [RefusalRow; 6] = [
        RefusalRow {
            case: "the only element names an id the draft never held",
            batch: vec![replacement("delta", &["second"])],
            status: 404,
            error_type: "ResourceNotFoundException",
            message: "The following example IDs were not found: delta".to_string(),
        },
        RefusalRow {
            case: "the SECOND element names an unknown id, the first a known one",
            batch: vec![
                replacement("alpha", &["second"]),
                replacement("delta", &["second"]),
            ],
            status: 404,
            error_type: "ResourceNotFoundException",
            message: "The following example IDs were not found: delta".to_string(),
        },
        RefusalRow {
            case: "the FIRST element names an unknown id",
            batch: vec![
                replacement("delta", &["second"]),
                replacement("beta", &["second"]),
            ],
            status: 404,
            error_type: "ResourceNotFoundException",
            message: "The following example IDs were not found: delta".to_string(),
        },
        RefusalRow {
            case: "two unknown ids, both named in the order the request carried them",
            batch: vec![
                replacement("delta", &["second"]),
                replacement("alpha", &["second"]),
                replacement("epsilon", &["second"]),
            ],
            status: 404,
            error_type: "ResourceNotFoundException",
            message: "The following example IDs were not found: delta, epsilon".to_string(),
        },
        RefusalRow {
            case: "an element naming no example at all",
            batch: vec![
                replacement("alpha", &["second"]),
                json!({SCENARIO_ID: "alpha", "turns": [{"input": "second"}]}),
            ],
            status: 400,
            error_type: "ValidationException",
            message: "Example at index 1 failed schema validation: Required field 'exampleId' \
                      is missing from example content"
                .to_string(),
        },
        RefusalRow {
            case: "an element that does not satisfy the dataset's own schema",
            batch: vec![json!({EXAMPLE_ID: "alpha", "turns": [{"input": "second"}]})],
            status: 400,
            error_type: "ValidationException",
            message: "Example at index 0 failed schema validation: Required field \
                      'scenario_id' is missing from example content"
                .to_string(),
        },
    ];

    for row in &rows {
        let case = row.case;
        let refused = emulator.update_examples(&dataset_id, &row.batch).await;
        assert_eq!(
            (refused.status, refused.error_type.as_str()),
            (row.status, row.error_type),
            "case {case:?}: expected HTTP {} {}, got {} {:?} with body {}",
            row.status,
            row.error_type,
            refused.status,
            refused.error_type,
            refused.body
        );
        assert_eq!(
            refused.text("message"),
            row.message,
            "case {case:?}: expected the refusal to state {:?}, got {:?}",
            row.message,
            refused.text("message")
        );

        // Nothing of a refused batch is written: both examples are still there, under the
        // turns the create gave them.
        let listed = emulator.list_examples(&dataset_id).await;
        assert_eq!(
            listed.listed_ids(),
            vec!["alpha".to_string(), "beta".to_string()],
            "case {case:?}: a rejected batch leaves the working copy as it was, got {}",
            listed.body
        );
        for submitted in &at_create {
            let example_id = submitted
                .get(SCENARIO_ID)
                .and_then(Value::as_str)
                .expect("the created example carries a scenario id");
            assert_rewritten(case, &listed, example_id, submitted);
        }
    }

    // A dataset no update rewrote never left ACTIVE: a refused batch starts no mutation.
    let read = emulator.get_dataset(&dataset_id).await;
    assert_eq!(
        read.text("status"),
        "ACTIVE",
        "case \"after every refusal\": a refused batch starts no mutation, got {}",
        read.body
    );
    assert_eq!(
        read.number("exampleCount"),
        2,
        "case \"after every refusal\": the working copy still holds its two examples, got {}",
        read.body
    );
}

/// An update names a dataset, so an id naming none is the modelled 404, and a dataset
/// whose own mutation is still in flight blocks the write.
#[tokio::test]
async fn an_update_resolves_its_dataset_and_waits_for_the_mutation_in_flight() {
    let emulator = Emulator::new();

    let absent = emulator
        .update_examples("no_such_dataset", &[replacement("alpha", &["second"])])
        .await;
    assert_eq!(
        (absent.status, absent.error_type.as_str()),
        (404, "ResourceNotFoundException"),
        "case \"a dataset id naming nothing\": expected HTTP 404 ResourceNotFoundException, \
         got {} {:?} with body {}",
        absent.status,
        absent.error_type,
        absent.body
    );
    assert_eq!(
        absent.text("message"),
        "The specified dataset does not exist. Please verify the datasetId and try again.",
        "case \"a dataset id naming nothing\": got {:?}",
        absent.text("message")
    );

    let case = "a dataset whose ingestion is still in flight";
    let dataset_id = emulator
        .create(case, "update_busy", &[scenario("alpha", "first")])
        .await;
    let during_create = emulator
        .update_examples(&dataset_id, &[replacement("alpha", &["second"])])
        .await;
    assert_eq!(
        (during_create.status, during_create.error_type.as_str()),
        (409, "ConflictException"),
        "case {case:?}: expected HTTP 409 ConflictException while the dataset is CREATING, \
         got {} {:?} with body {}",
        during_create.status,
        during_create.error_type,
        during_create.body
    );
    assert_eq!(
        during_create.text("message"),
        "Dataset is not in a state that allows this operation: CREATING",
        "case {case:?}: the refusal names the state the dataset is in, got {:?}",
        during_create.text("message")
    );

    // The conflict is transient: once the clock settles the dataset, the same update is
    // served, and the example reads back rewritten.
    emulator.poll_until_settled(case, &dataset_id).await;
    let rewritten = replacement("alpha", &["second", "and more"]);
    let served = emulator
        .update_examples(&dataset_id, std::slice::from_ref(&rewritten))
        .await;
    assert_eq!(
        served.status, 202,
        "case \"settled\": expected HTTP 202 from an update of a settled dataset, got {} and \
         body {}",
        served.status, served.body
    );
    let listed = emulator.list_examples(&dataset_id).await;
    assert_rewritten("settled", &listed, "alpha", &rewritten);
}
