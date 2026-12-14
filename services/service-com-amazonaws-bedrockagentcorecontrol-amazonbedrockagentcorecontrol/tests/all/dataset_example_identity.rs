// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the IDENTITY a dataset example is recorded under.
//!
//! The rule under test: an example entering a dataset is recorded under the identity its
//! own source content carries — the scenario the example is, which both AgentCore
//! evaluation schemas key an example by — whenever that value is one `ExampleId` admits,
//! and under a generated UUID only when it carries no such identity; the id an add
//! answers, the `exampleId` a listing reports and the id a delete names are therefore one
//! and the same value, whichever call put the example there. One id addresses ONE example,
//! so an example entering under an identity the working copy already holds REPLACES that
//! example — the stored document is the one just submitted — and the working copy reports
//! its examples in the order they were last written, so the replacement is reported last.
//!
//! Every test drives the service the way the router does: an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`), the boundary
//! constraint validation and the handlers are all exercised. The store is the one shared
//! engine, so what one request writes is what the next request reads.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Map, Value};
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

/// `DatasetSchemaType` values this suite creates datasets with, from `smithy_query
/// shape=DatasetSchemaType`.
const PREDEFINED: &str = "AGENTCORE_EVALUATION_PREDEFINED_V1";
const SIMULATED: &str = "AGENTCORE_EVALUATION_SIMULATED_V1";

/// The member a listing carries an example's own id under: "each element is a JSON object
/// containing at least an `exampleId` field plus the schema-specific content fields"
/// (`smithy_query shape=ListDatasetExamplesResponse member=examples`).
const LISTED_ID: &str = "exampleId";

/// The field both AgentCore evaluation schemas key an example by (`smithy_query doc
/// shape=DatasetSchemaType member=AGENTCORE_EVALUATION_SIMULATED_V1`).
const SCENARIO_ID: &str = "scenario_id";

/// The longest value `ExampleId` admits: `@length(max: 256)` (`smithy_query
/// shape=ExampleId`).
const MAX_EXAMPLE_ID_LENGTH: usize = 256;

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

    /// `CreateDataset`: `POST /datasets`.
    async fn create_dataset(&self, body: &Value) -> Answer {
        self.call("POST", "/datasets", Some(body)).await
    }

    /// `GetDataset`: `GET /datasets/{datasetId}`.
    async fn get_dataset(&self, dataset_id: &str) -> Answer {
        self.call("GET", &format!("/datasets/{dataset_id}"), None)
            .await
    }

    /// `AddDatasetExamples`: `POST /datasets/{datasetId}/examples/add`.
    async fn add_examples(&self, dataset_id: &str, examples: Vec<Value>) -> Answer {
        self.call(
            "POST",
            &format!("/datasets/{dataset_id}/examples/add"),
            Some(&json!({"source": {"inlineExamples": {"examples": examples}}})),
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

    /// `DeleteDatasetExamples`: `POST /datasets/{datasetId}/examples/delete`.
    async fn delete_examples(&self, dataset_id: &str, example_ids: &[String]) -> Answer {
        self.call(
            "POST",
            &format!("/datasets/{dataset_id}/examples/delete"),
            Some(&json!({"exampleIds": example_ids})),
        )
        .await
    }

    /// Create a dataset of `schema_type` (when it names one) holding `examples`, and
    /// answer its `datasetId`. The clock-owed transition is NOT waited out here, so a
    /// table can create every row's dataset before waiting on any of them.
    async fn create(
        &self,
        case: &str,
        name: &str,
        schema_type: Option<&str>,
        examples: Vec<Value>,
    ) -> String {
        let mut body = Map::new();
        body.insert("datasetName".to_string(), json!(name));
        if let Some(schema_type) = schema_type {
            body.insert("schemaType".to_string(), json!(schema_type));
        }
        if !examples.is_empty() {
            body.insert(
                "source".to_string(),
                json!({"inlineExamples": {"examples": examples}}),
            );
        }
        let created = self.create_dataset(&Value::Object(body)).await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: expected HTTP 202 from CreateDataset, got {} and body {}",
            created.status, created.body
        );
        created.text("datasetId")
    }

    /// Look at the dataset until it reports a status the clock has SETTLED it in, and
    /// answer that read. Waits for the CONDITION: it polls until the status holds or
    /// [`POLL_DEADLINE`] passes, so it never depends on how fast the host runs.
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

    fn number(&self, member: &str) -> i64 {
        self.body
            .get(member)
            .and_then(Value::as_i64)
            .unwrap_or(i64::MIN)
    }

    /// The `exampleIds` an add answered.
    fn example_ids(&self) -> Vec<String> {
        self.body
            .get("exampleIds")
            .and_then(Value::as_array)
            .map(|ids| {
                ids.iter()
                    .map(|id| id.as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default()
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
                    .get(LISTED_ID)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            })
            .collect()
    }
}

/// Whether `id` is a value `ExampleId` admits: `^[a-zA-Z0-9_.:-]+$` with
/// `@length(max: 256)` (`smithy_query shape=ExampleId`), checked by hand because this
/// crate carries no regex engine.
fn is_modelled_example_id(id: &str) -> bool {
    (1..=MAX_EXAMPLE_ID_LENGTH).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b':' | b'-'))
}

/// Whether `id` carries the shape of the generated identifier the model documents for an
/// example the source gave no identity of its own ("each example is assigned an
/// auto-generated UUID", `smithy_query doc shape=InlineExamplesSource member=examples`):
/// eight, four, four, four and twelve hex digits, dash-separated.
fn is_uuid_shaped(id: &str) -> bool {
    let groups: Vec<&str> = id.split('-').collect();
    groups.len() == 5
        && [8, 4, 4, 4, 12]
            .iter()
            .zip(&groups)
            .all(|(width, group)| {
                group.len() == *width && group.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
}

/// An example of an AgentCore evaluation dataset: the scenario `scenario_id` names, with
/// the content fields a schema-specific example carries beside it — the turns written for
/// the scenario, which the predefined schema requires of one, and the turn's input.
fn scenario(scenario_id: Value, turn: &str) -> Value {
    json!({
        SCENARIO_ID: scenario_id,
        "turns": [{"role": "user", "content": turn}],
        "input": turn,
        "expected": {"score": 1},
    })
}

/// Assert one listed example reports `expected_id` as its own id, carries the content the
/// source submitted, and — when that content carries a scenario id the service could
/// address it by — agrees with it.
fn assert_listed(case: &str, listed: &Value, expected_id: &str, submitted: &Value) {
    assert_eq!(
        listed.get(LISTED_ID).and_then(Value::as_str),
        Some(expected_id),
        "case {case:?}: expected the listed {LISTED_ID} to be {expected_id:?}, got {listed}"
    );
    let submitted_members = submitted
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: the submitted example is a JSON object"));
    for (member, value) in submitted_members {
        assert_eq!(
            listed.get(member),
            Some(value),
            "case {case:?}: expected the listed example to carry {member:?} as submitted \
             ({value}), got {listed}"
        );
    }
    if let Some(carried) = submitted.get(SCENARIO_ID).and_then(Value::as_str) {
        if is_modelled_example_id(carried) {
            assert_eq!(
                listed.get(LISTED_ID).and_then(Value::as_str),
                Some(carried),
                "case {case:?}: a listed example's {LISTED_ID} and {SCENARIO_ID} name one \
                 identity, got {listed}"
            );
        }
    }
}

/// One example whose content decides the id it is recorded under.
struct IdentityRow {
    case: &'static str,
    /// The dataset it enters, which must be a `DatasetName`
    /// (`^[a-zA-Z][a-zA-Z0-9_]{0,47}$`).
    name: &'static str,
    /// The dataset's schema type, or none for a dataset that defines no structure for an
    /// example and so accepts content carrying no scenario at all.
    schema_type: Option<&'static str>,
    /// The `scenario_id` the example carries, if any.
    scenario_id: Option<Value>,
    /// The id the service must record it under, or `None` when the content carries no
    /// identity the service can address the example by, so it assigns one.
    expected_id: Option<String>,
}

/// An example is recorded under the identity its own content carries, and under a
/// generated id only when it carries none.
///
/// The rows differ along what the rule generalises over: a plain scenario id, one using
/// every character class `ExampleId` admits, one at the modelled maximum length, one a
/// character past it, one carrying a character the pattern rejects, a `scenario_id` that
/// is not a string at all, and an example carrying no `scenario_id`.
#[tokio::test]
async fn an_example_is_recorded_under_the_identity_its_source_carries() {
    let emulator = Emulator::new();

    let longest = "a".repeat(MAX_EXAMPLE_ID_LENGTH);
    let too_long = "a".repeat(MAX_EXAMPLE_ID_LENGTH + 1);
    let rows: [IdentityRow; 7] = [
        IdentityRow {
            case: "a scenario id the model admits",
            name: "identity_plain",
            schema_type: Some(SIMULATED),
            scenario_id: Some(json!("address-change")),
            expected_id: Some("address-change".to_string()),
        },
        IdentityRow {
            case: "every character class an ExampleId admits",
            name: "identity_charset",
            schema_type: Some(PREDEFINED),
            scenario_id: Some(json!("Case_1.2:3-4")),
            expected_id: Some("Case_1.2:3-4".to_string()),
        },
        IdentityRow {
            case: "a scenario id at the modelled maximum length",
            name: "identity_longest",
            schema_type: Some(SIMULATED),
            scenario_id: Some(json!(longest)),
            expected_id: Some(longest.clone()),
        },
        IdentityRow {
            case: "a scenario id one character past the maximum",
            name: "identity_too_long",
            schema_type: Some(SIMULATED),
            scenario_id: Some(json!(too_long)),
            expected_id: None,
        },
        IdentityRow {
            case: "a scenario id carrying a character ExampleId rejects",
            name: "identity_unspellable",
            schema_type: Some(SIMULATED),
            scenario_id: Some(json!("case/one two")),
            expected_id: None,
        },
        IdentityRow {
            case: "a scenario id that is not a string",
            name: "identity_not_a_string",
            schema_type: Some(SIMULATED),
            scenario_id: Some(json!(7)),
            expected_id: None,
        },
        IdentityRow {
            case: "an example carrying no scenario at all",
            name: "identity_absent",
            schema_type: None,
            scenario_id: None,
            expected_id: None,
        },
    ];

    // Every row's dataset is created first, so the span the clock owes each of them runs
    // beside the others rather than one row at a time.
    let mut datasets: Vec<(&IdentityRow, Value, String)> = Vec::new();
    for row in &rows {
        let submitted = match &row.scenario_id {
            Some(scenario_id) => scenario(scenario_id.clone(), "the only turn"),
            None => json!({"input": "the only turn"}),
        };
        let dataset_id = emulator
            .create(row.case, row.name, row.schema_type, Vec::new())
            .await;
        datasets.push((row, submitted, dataset_id));
    }

    for (row, submitted, dataset_id) in &datasets {
        let case = row.case;
        emulator.poll_until_settled(case, dataset_id).await;

        let added = emulator
            .add_examples(dataset_id, vec![submitted.clone()])
            .await;
        assert_eq!(
            added.status, 202,
            "case {case:?}: expected HTTP 202 from AddDatasetExamples, got {} and body {}",
            added.status, added.body
        );
        let ids = added.example_ids();
        assert_eq!(
            ids.len(),
            1,
            "case {case:?}: expected one exampleId for the one example added, got {ids:?}"
        );
        let answered = &ids[0];
        assert!(
            is_modelled_example_id(answered),
            "case {case:?}: expected an ExampleId matching ^[a-zA-Z0-9_.:-]+$, got {answered:?}"
        );
        match &row.expected_id {
            Some(expected) => assert_eq!(
                answered, expected,
                "case {case:?}: expected the example's own identity as its id, got {answered:?}"
            ),
            None => {
                assert!(
                    is_uuid_shaped(answered),
                    "case {case:?}: an example carrying no identity of its own is assigned a \
                     generated UUID, got {answered:?}"
                );
            }
        }

        // The id the add answered is the id the listing reports, so a client that holds
        // it addresses the example it named.
        let listed = emulator.list_examples(dataset_id).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected HTTP 200 from ListDatasetExamples, got {} and body {}",
            listed.status, listed.body
        );
        let examples = listed.examples();
        assert_eq!(
            examples.len(),
            1,
            "case {case:?}: expected the one added example, got {examples:?}"
        );
        assert_listed(case, &examples[0], answered, submitted);
    }
}

/// A batch's ids are the identities the batch carried, in order, and every later read and
/// write of those examples uses the same values: the listing reports them, a delete names
/// one of them, and the survivors keep theirs.
#[tokio::test]
async fn a_batch_keeps_its_identities_through_listing_and_deletion() {
    let emulator = Emulator::new();
    let case = "a batch of scenarios";

    // The examples the CREATE's own source carried get their identities the same way: an
    // example is recorded under the identity it carries wherever it entered.
    let at_create = vec![scenario(json!("card-freeze"), "freeze my card")];
    let dataset_id = emulator
        .create(case, "identity_batch", Some(SIMULATED), at_create.clone())
        .await;
    emulator.poll_until_settled(case, &dataset_id).await;

    let listed = emulator.list_examples(&dataset_id).await;
    assert_eq!(
        listed.listed_ids(),
        vec!["card-freeze".to_string()],
        "case {case:?}: an example the create ingested is recorded under its own identity, \
         got {}",
        listed.body
    );

    let batch = vec![
        scenario(json!("address-change"), "I moved house"),
        scenario(json!("statement-copy"), "send me a statement"),
    ];
    let added = emulator.add_examples(&dataset_id, batch.clone()).await;
    assert_eq!(
        added.status, 202,
        "case {case:?}: expected HTTP 202 from AddDatasetExamples, got {} and body {}",
        added.status, added.body
    );
    assert_eq!(
        added.example_ids(),
        vec!["address-change".to_string(), "statement-copy".to_string()],
        "case {case:?}: expected the submitted identities in the order the batch carried \
         them, got {:?}",
        added.example_ids()
    );
    assert_eq!(
        added.number("addedCount"),
        2,
        "case {case:?}: expected the two examples the batch carried, got {}",
        added.body["addedCount"]
    );

    // Every listed example agrees with itself: its `exampleId` is its own scenario id.
    let listed = emulator.list_examples(&dataset_id).await;
    assert_eq!(
        listed.listed_ids(),
        vec![
            "card-freeze".to_string(),
            "address-change".to_string(),
            "statement-copy".to_string(),
        ],
        "case {case:?}: expected the draft's examples under their own identities, got {}",
        listed.body
    );
    for (submitted, listed_example) in at_create
        .iter()
        .chain(batch.iter())
        .zip(listed.examples())
    {
        let expected = submitted
            .get(SCENARIO_ID)
            .and_then(Value::as_str)
            .expect("the submitted example carries a scenario id");
        assert_listed(case, &listed_example, expected, submitted);
    }

    // A delete names an id the client itself supplied, and only that example goes.
    emulator.poll_until_settled(case, &dataset_id).await;
    let deleted = emulator
        .delete_examples(&dataset_id, &["address-change".to_string()])
        .await;
    assert_eq!(
        deleted.status, 202,
        "case {case:?}: expected HTTP 202 deleting an example by the id its source carried, \
         got {} and body {}",
        deleted.status, deleted.body
    );
    assert_eq!(
        deleted.number("deletedCount"),
        1,
        "case {case:?}: expected the one named example deleted, got {}",
        deleted.body["deletedCount"]
    );

    let survivors = emulator.list_examples(&dataset_id).await;
    assert_eq!(
        survivors.listed_ids(),
        vec!["card-freeze".to_string(), "statement-copy".to_string()],
        "case {case:?}: the surviving examples keep their own identities, got {}",
        survivors.body
    );
    for listed_example in survivors.examples() {
        let id = listed_example
            .get(LISTED_ID)
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            listed_example.get(SCENARIO_ID).and_then(Value::as_str),
            Some(id),
            "case {case:?}: a surviving example's {LISTED_ID} and {SCENARIO_ID} still name \
             one identity, got {listed_example}"
        );
    }
}

/// An `ExampleId` addresses ONE example of a dataset, so an example entering under an
/// identity the working copy already holds REPLACES the example it names: the dataset never
/// holds two examples under one id, the stored document is the one just submitted, and the
/// replaced example takes the latest write position.
#[tokio::test]
async fn a_repeated_identity_replaces_the_example_already_held() {
    let emulator = Emulator::new();
    let case = "an identity the draft already holds";

    let dataset_id = emulator
        .create(
            case,
            "identity_repeated",
            Some(SIMULATED),
            vec![
                scenario(json!("card-freeze"), "freeze my card"),
                scenario(json!("statement-copy"), "send me a statement"),
            ],
        )
        .await;
    emulator.poll_until_settled(case, &dataset_id).await;

    // Two examples in ONE batch name an identity already recorded: one the draft holds,
    // one another example of the same batch holds.
    let replacement = scenario(json!("card-freeze"), "freeze it again");
    let second_replacement = scenario(json!("card-freeze"), "and keep it frozen");
    let added = emulator
        .add_examples(
            &dataset_id,
            vec![replacement.clone(), second_replacement.clone()],
        )
        .await;
    assert_eq!(
        added.status, 202,
        "case {case:?}: expected HTTP 202 from AddDatasetExamples, got {} and body {}",
        added.status, added.body
    );
    assert_eq!(
        added.example_ids(),
        vec!["card-freeze".to_string(), "card-freeze".to_string()],
        "case {case:?}: an example entering under an identity already recorded is answered \
         under that identity, got {:?}",
        added.example_ids()
    );

    // The draft holds ONE example per id: the untouched one, and the re-added one under
    // the document it was last written with, in the LATEST position.
    let listed = emulator.list_examples(&dataset_id).await;
    let listed_ids = listed.listed_ids();
    assert_eq!(
        listed_ids,
        vec!["statement-copy".to_string(), "card-freeze".to_string()],
        "case {case:?}: expected the untouched example first and the re-added one last, got {}",
        listed.body
    );
    let distinct: BTreeSet<&String> = listed_ids.iter().collect();
    assert_eq!(
        distinct.len(),
        listed_ids.len(),
        "case {case:?}: no two examples of one dataset share an id, got {listed_ids:?}"
    );
    assert_listed(
        case,
        &listed.examples()[1],
        "card-freeze",
        &second_replacement,
    );

    // And the dataset counts what it really holds.
    let read = emulator.poll_until_settled(case, &dataset_id).await;
    assert_eq!(
        read.number("exampleCount"),
        2,
        "case {case:?}: a replacement does not grow the working copy, got {}",
        read.body
    );
}

/// One row of [`the_working_copy_reflects_the_last_write_of_every_identity`]: what the row is
/// a case of, the dataset's name, the examples the create ingests, the batch a later add
/// carries, and the ids a listing reports afterwards, in order.
type LastWriteRow = (
    &'static str,
    &'static str,
    Vec<Value>,
    Vec<Value>,
    Vec<&'static str>,
);

/// The working copy reflects the LAST write of every id it holds, and reports its examples
/// in the order they were last written — whichever call wrote them.
///
/// The rows differ along what the rule generalises over: which call first recorded the
/// example (the create's own source or an add), how many examples the re-add names at once,
/// where in the working copy the replaced example sat, and whether the batch also carries
/// examples entering for the first time.
#[tokio::test]
async fn the_working_copy_reflects_the_last_write_of_every_identity() {
    let emulator = Emulator::new();

    // (case, dataset name, the examples the CREATE ingests, the batch a later add carries,
    //  the ids a listing reports afterwards, in order)
    let rows: [LastWriteRow; 5] = [
        (
            "the only example the create ingested, re-added",
            "lastwrite_only",
            vec![scenario(json!("alpha"), "first")],
            vec![scenario(json!("alpha"), "second")],
            vec!["alpha"],
        ),
        (
            "the FIRST of the create's examples, re-added",
            "lastwrite_first",
            vec![
                scenario(json!("alpha"), "first"),
                scenario(json!("beta"), "first"),
            ],
            vec![scenario(json!("alpha"), "second")],
            vec!["beta", "alpha"],
        ),
        (
            "the LAST of the create's examples, re-added: it is already last",
            "lastwrite_last",
            vec![
                scenario(json!("alpha"), "first"),
                scenario(json!("beta"), "first"),
            ],
            vec![scenario(json!("beta"), "second")],
            vec!["alpha", "beta"],
        ),
        (
            "two of three re-added, in the order the batch carries them",
            "lastwrite_two",
            vec![
                scenario(json!("alpha"), "first"),
                scenario(json!("beta"), "first"),
                scenario(json!("gamma"), "first"),
            ],
            vec![
                scenario(json!("gamma"), "second"),
                scenario(json!("alpha"), "second"),
            ],
            vec!["beta", "gamma", "alpha"],
        ),
        (
            "a batch mixing a replacement with an example entering for the first time",
            "lastwrite_mixed",
            vec![
                scenario(json!("alpha"), "first"),
                scenario(json!("beta"), "first"),
            ],
            vec![
                scenario(json!("alpha"), "second"),
                scenario(json!("delta"), "first"),
            ],
            vec!["beta", "alpha", "delta"],
        ),
    ];

    // Every row's dataset is created first, so the span the clock owes each of them runs
    // beside the others rather than one row at a time.
    let mut datasets: Vec<(usize, String)> = Vec::new();
    for (at, (case, name, at_create, _, _)) in rows.iter().enumerate() {
        let dataset_id = emulator
            .create(case, name, Some(SIMULATED), at_create.clone())
            .await;
        datasets.push((at, dataset_id));
    }

    for (at, dataset_id) in &datasets {
        let (case, _, _, batch, expected_ids) = &rows[*at];
        emulator.poll_until_settled(case, dataset_id).await;
        let added = emulator.add_examples(dataset_id, batch.clone()).await;
        assert_eq!(
            added.status, 202,
            "case {case:?}: expected HTTP 202 from AddDatasetExamples, got {} and body {}",
            added.status, added.body
        );

        let listed = emulator.list_examples(dataset_id).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected HTTP 200 from ListDatasetExamples, got {} and body {}",
            listed.status, listed.body
        );
        let expected: Vec<String> = expected_ids.iter().map(|id| (*id).to_string()).collect();
        assert_eq!(
            listed.listed_ids(),
            expected,
            "case {case:?}: expected the examples in the order they were last written, got {}",
            listed.body
        );
        // Every id the batch wrote carries the document that batch submitted: the LAST one
        // it carried for that id.
        for submitted in batch {
            let id = submitted
                .get(SCENARIO_ID)
                .and_then(Value::as_str)
                .expect("the submitted example carries a scenario id");
            let found = listed
                .examples()
                .into_iter()
                .find(|example| example.get(LISTED_ID).and_then(Value::as_str) == Some(id))
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: the listing reports the example {id:?} the add wrote, \
                         got {}",
                        listed.body
                    )
                });
            assert_listed(case, &found, id, submitted);
        }
    }
}
