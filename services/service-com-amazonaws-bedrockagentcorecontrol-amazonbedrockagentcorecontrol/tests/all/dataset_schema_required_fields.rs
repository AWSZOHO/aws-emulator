// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the CONTENT an example of a dataset must carry: the fields the
//! dataset's declared `schemaType` defines for one.
//!
//! THE RULE UNDER TEST: a `DatasetSchemaType` value "identifies both the source format and
//! the version of that format's schema", so a submitted example must carry the content
//! fields its dataset's schema defines — checked before anything is persisted, with the
//! whole batch refused as the modelled 400 `ValidationException` naming the zero-based
//! position of the first offending example and the field it omits. Which fields those are
//! is each schema's own account of what it holds: the predefined evaluation schema is a
//! "dataset with pre-written inputs per conversation turn", so an example is a scenario
//! together with the turns written for it; the simulated schema is one "where each example
//! is a scenario used to generate full conversations", so the scenario is the whole of an
//! example; and the third-party schema "supports single-turn (string input) and multi-turn
//! (message list input)", so an example IS its input.
//!
//! The rule holds for every batch, whichever call carries it: `CreateDataset`'s initial
//! source and the `AddDatasetExamples` that grows the working copy afterwards are checked
//! against the same schema.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every request in this suite signs for.
const REGION: &str = "eu-west-1";

/// The fields an example of each `DatasetSchemaType` value must carry, in the order the
/// schema defines them.
///
/// Source: each enum member's own documentation
/// (`smithy_query(query="shape",shape="DatasetSchemaType")`) — the per-example field
/// requirements are not expressible in the model, whose `DatasetExampleList` member is the
/// free-form `SensitiveJson` document, so they are the service's own.
const SCHEMA_FIELDS: [(&str, &[&str]); 3] = [
    ("AGENTCORE_EVALUATION_PREDEFINED_V1", &["scenario_id", "turns"]),
    ("AGENTCORE_EVALUATION_SIMULATED_V1", &["scenario_id"]),
    ("THIRD_PARTY_EVALUATION_V1", &["input"]),
];

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(EmulatedService::new(engine));
    router
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "bedrock-agentcore-control.amazonaws.com")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/aws4_request, SignedHeaders=host, Signature=deadbeef"
            ),
        );
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The error code `restJson1` puts in `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// How long a poll waits for a clock-owed transition: generous, so the wait never depends
/// on how fast the host runs.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll pauses between looks.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Read the dataset until it reports the status the clock owes it — any status other than
/// the transient `CREATING` and `UPDATING`, in both of which "all writes are blocked" while
/// the service works — and answer that read. Waits for the CONDITION, never for a fixed
/// time.
async fn poll_until_settled(router: &MultiServiceRouter, case: &str, dataset_id: &str) -> Value {
    let started = Instant::now();
    loop {
        let (status, read) = send(router, "GET", &format!("/datasets/{dataset_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetDataset must answer 200, got {status} ({read})"
        );
        if read["status"] != json!("CREATING") && read["status"] != json!("UPDATING") {
            return read;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: the dataset never settled within {POLL_DEADLINE:?}, last read {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A value for one content field of an example, in the shape that field holds: `turns` is
/// the list of written conversation turns, `input` the turn's own text, and anything else a
/// string naming it.
fn field_value(field: &str, label: &str) -> Value {
    match field {
        "turns" => json!([{"role": "user", "content": format!("turn of {label}")}]),
        "input" => json!(format!("the input of {label}")),
        _ => json!(format!("{field}-{label}")),
    }
}

/// An example carrying exactly `fields`, and nothing else: the smallest content a schema
/// requiring those fields admits.
fn example_of(fields: &[&str], label: &str) -> Value {
    let mut content = Map::new();
    for field in fields {
        content.insert((*field).to_string(), field_value(field, label));
    }
    Value::Object(content)
}

/// A `CreateDataset` body over an inline batch.
fn inline_create(name: &str, schema_type: &str, examples: Vec<Value>) -> Value {
    json!({
        "datasetName": name,
        "schemaType": schema_type,
        "source": {"inlineExamples": {"examples": examples}},
    })
}

/// The refusal a batch earns when its example at `index` omits `field`.
fn expected_message(index: usize, field: &str) -> String {
    format!(
        "Example at index {index} failed schema validation: Required field '{field}' is missing \
         from example content"
    )
}

/// An example of `fields` with one of them left out.
fn example_without(fields: &[&str], omitted: &str, label: &str) -> Value {
    let kept: Vec<&str> = fields
        .iter()
        .copied()
        .filter(|field| *field != omitted)
        .collect();
    example_of(&kept, label)
}

/// `CreateDataset` refuses a batch whose example omits ANY field the declared schema
/// defines, naming that example's position and the field, and creates nothing.
///
/// The table spans the class the rule generalises over: every `DatasetSchemaType` value,
/// every field that schema requires (one row per field, the example carrying all the
/// others), and the position of the offending example in batches of one, two and three.
#[tokio::test]
async fn a_create_refuses_an_example_missing_any_field_its_schema_defines() {
    let router = router();

    // (case, dataset name, schema type, the field the offending example omits, its position
    //  in the batch, the batch's size)
    let mut rows: Vec<(String, String, &str, &str, usize, usize)> = Vec::new();
    for (schema_index, (schema_type, fields)) in SCHEMA_FIELDS.iter().enumerate() {
        for (field_index, omitted) in fields.iter().enumerate() {
            // The batch grows with the row, and the offending example sits at a different
            // position in each: first of one, last of two, middle of three.
            let size = 1 + field_index + schema_index;
            let index = (size - 1) / 2;
            rows.push((
                format!("{schema_type} without {omitted}, {index} of {size}"),
                format!("Refused{schema_index}{field_index}"),
                schema_type,
                omitted,
                index,
                size,
            ));
        }
    }

    for (case, name, schema_type, omitted, index, size) in &rows {
        let fields = SCHEMA_FIELDS
            .iter()
            .find(|(schema, _)| schema == schema_type)
            .map(|(_, fields)| *fields)
            .unwrap_or_default();
        let mut examples: Vec<Value> = (0..*size)
            .map(|position| example_of(fields, &format!("example-{position}")))
            .collect();
        examples[*index] = example_without(fields, omitted, "offending");

        let (status, refused) =
            send(&router, "POST", "/datasets", Some(&inline_create(name, schema_type, examples)))
                .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected HTTP 400 ValidationException, got {status} ({refused})"
        );
        assert_eq!(
            refused["message"].as_str().unwrap_or_default(),
            expected_message(*index, omitted),
            "case {case:?}: the refusal names the offending example and the field it omits, got \
             {refused}"
        );
        assert_eq!(
            refused["reason"].as_str().unwrap_or_default(),
            "FieldValidationFailed",
            "case {case:?}: a content field that failed validation is reported as such, got \
             {refused}"
        );
    }

    // Nothing any refused call carried was persisted.
    let (status, listed) = send(&router, "POST", "/datasets/list", Some(&json!({}))).await;
    assert_eq!(
        (status, listed["datasets"].clone()),
        (200, json!([])),
        "the refused creates left no dataset behind, got {status} ({listed})"
    );
}

/// An example carrying exactly the fields its schema defines — and nothing else — is
/// accepted, and the dataset reads back holding it.
///
/// One row per `DatasetSchemaType` value, so the minimum each schema admits is pinned
/// beside the refusals above.
#[tokio::test]
async fn a_create_accepts_the_smallest_example_each_schema_defines() {
    let router = router();

    let mut created: Vec<(&str, String)> = Vec::new();
    for (index, (schema_type, fields)) in SCHEMA_FIELDS.iter().enumerate() {
        let name = format!("Accepted{index}");
        let examples = vec![
            example_of(fields, "first"),
            example_of(fields, "second"),
        ];
        let (status, answer) = send(
            &router,
            "POST",
            "/datasets",
            Some(&inline_create(&name, schema_type, examples)),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {schema_type:?}: expected HTTP 202 from CreateDataset, got {status} ({answer})"
        );
        let dataset_id = answer["datasetId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {schema_type:?}: the create reported no datasetId"))
            .to_string();
        created.push((schema_type, dataset_id));
    }

    for (schema_type, dataset_id) in &created {
        let read = poll_until_settled(&router, schema_type, dataset_id).await;
        assert_eq!(
            (read["status"].clone(), read["exampleCount"].clone()),
            (json!("ACTIVE"), json!(2)),
            "case {schema_type:?}: the dataset reads back holding the batch it accepted, got \
             {read}"
        );
        assert_eq!(
            read["schemaType"].as_str().unwrap_or_default(),
            *schema_type,
            "case {schema_type:?}: the read reports the schema the create declared, got {read}"
        );
    }
}

/// The same schema governs a batch added LATER: `AddDatasetExamples` refuses an example
/// missing a field the dataset's schema defines and writes nothing, and accepts one that
/// carries them all.
#[tokio::test]
async fn an_add_is_checked_against_the_datasets_own_schema() {
    let router = router();
    let case = "a predefined dataset grown after it settled";
    let fields = SCHEMA_FIELDS[0].1;

    let (status, created) = send(
        &router,
        "POST",
        "/datasets",
        Some(&inline_create(
            "GrownDataset",
            SCHEMA_FIELDS[0].0,
            vec![example_of(fields, "first")],
        )),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected HTTP 202 from CreateDataset, got {status} ({created})"
    );
    let dataset_id = created["datasetId"]
        .as_str()
        .expect("the create reported a datasetId")
        .to_string();
    poll_until_settled(&router, case, &dataset_id).await;

    // `AddDatasetExamples`: `POST /datasets/{datasetId}/examples/add` (`smithy_query
    // operation=AddDatasetExamples`).
    let uri = format!("/datasets/{dataset_id}/examples/add");
    for omitted in fields {
        let (status, refused) = send(
            &router,
            "POST",
            &uri,
            Some(&json!({"source": {"inlineExamples": {"examples": [
                example_of(fields, "kept"),
                example_without(fields, omitted, "offending"),
            ]}}})),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?} without {omitted:?}: expected HTTP 400 ValidationException, got \
             {status} ({refused})"
        );
        assert_eq!(
            refused["message"].as_str().unwrap_or_default(),
            expected_message(1, omitted),
            "case {case:?} without {omitted:?}: the refusal names the offending example and the \
             field it omits, got {refused}"
        );
    }

    // All-or-nothing: the example beside each offending one was not written either.
    let read = poll_until_settled(&router, case, &dataset_id).await;
    assert_eq!(
        read["exampleCount"].clone(),
        json!(1),
        "case {case:?}: a refused batch writes nothing, got {read}"
    );

    let (status, added) = send(
        &router,
        "POST",
        &uri,
        Some(&json!({"source": {"inlineExamples": {"examples": [
            example_of(fields, "second"),
        ]}}})),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected HTTP 202 from AddDatasetExamples, got {status} ({added})"
    );
    let read = poll_until_settled(&router, case, &dataset_id).await;
    assert_eq!(
        read["exampleCount"].clone(),
        json!(2),
        "case {case:?}: an example satisfying the schema is written, got {read}"
    );
}
