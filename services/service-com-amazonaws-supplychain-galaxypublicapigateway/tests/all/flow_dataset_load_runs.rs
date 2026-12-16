// SPDX-License-Identifier: CC0-1.0

//! End-to-end behaviour of the runs a LOAD of records into a data-lake dataset begins, driven
//! over the real wire path: a restJson1 request through the router into the mounted service,
//! so every load a case makes is a load a client made and every run it asserts is one a client
//! reads.
//!
//! RULE under test: a flow a caller writes runs when the data at one of its sources changes
//! (the `triggerType` of `SOURCE_CHANGE` its read publishes), and for a `DATASET` source the
//! data at the source is the records of the data-lake dataset it names — so every load of
//! records into that dataset begins one run of each flow of that instance that reads it,
//! whatever runs that flow already holds. The flow WRITE sees only the records the dataset
//! already held; the loads made afterwards are changes the write cannot see, and
//! `SendDataIntegrationEvent` is this service's one loader of a dataset — whether the event
//! names its target dataset itself or is loaded into the dataset the service keeps for its
//! event type. A load that wrote no dataset of the addressed lake begins no run at all.
//!
//! Nothing here seeds the run store: every run a case asserts was begun by the service itself.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_supplychain_galaxypublicapigateway::state::{
    service_state, DataIntegrationFlowExecutionRecord,
};
use service_com_amazonaws_supplychain_galaxypublicapigateway::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these cases sign for.
const REGION: &str = "us-east-1";

/// The one event type that names its own target dataset ("Send data directly to any specified
/// dataset", the `eventType` member's documentation).
const DATASET_EVENT_TYPE: &str = "scn.data.dataset";

/// The emulator under test: one engine, one service, driven through the router.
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
        Self { router, engine }
    }

    /// Send one request and return its HTTP status and JSON body.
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

    /// `CreateDataLakeNamespace` for `name`, asserted to succeed.
    async fn given_namespace(&self, instance_id: &str, name: &str) {
        let (status, body) = self
            .send(
                "PUT",
                &format!("/api/datalake/instance/{instance_id}/namespaces/{name}"),
                Some(json!({})),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup: CreateDataLakeNamespace expected 200, got {status} with {body}"
        );
    }

    /// `CreateDataLakeDataset` for one triple, returning the ARN the create reported — the
    /// identifier a flow source names that dataset by, and the one a run over it reports.
    ///
    /// The schema declares primary keys, so the dataset admits every load the modelled
    /// `DataIntegrationEventDatasetOperationType` names, not only the one that appends.
    async fn given_dataset(&self, instance_id: &str, namespace: &str, name: &str) -> String {
        let (status, body) = self
            .send(
                "PUT",
                &format!(
                    "/api/datalake/instance/{instance_id}/namespaces/{namespace}/datasets/{name}"
                ),
                Some(json!({
                    "schema": {
                        "name": "SimSchema",
                        "fields": [
                            { "name": "id", "type": "STRING", "isRequired": true },
                            { "name": "sku", "type": "STRING", "isRequired": false },
                        ],
                        "primaryKeys": [{ "name": "id" }],
                    }
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup: CreateDataLakeDataset expected 200, got {status} with {body}"
        );
        body["dataset"]["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("setup: the dataset create carried no arn: {body}"))
            .to_string()
    }

    /// A flow of `instance_id` reading the dataset `identifier` names, created through
    /// `CreateDataIntegrationFlow`.
    async fn given_dataset_sourced_flow(&self, instance_id: &str, name: &str, identifier: &str) {
        let (status, body) = self
            .send(
                "PUT",
                &format!(
                    "/api/data-integration/instance/{instance_id}/data-integration-flows/{name}"
                ),
                Some(json!({
                    "sources": [{
                        "sourceType": "DATASET",
                        "sourceName": "records",
                        "datasetSource": { "datasetIdentifier": identifier },
                    }],
                    "transformation": { "transformationType": "NONE" },
                    "target": {
                        "targetType": "S3",
                        "s3Target": { "bucketName": "supply-exports", "prefix": "orders/" },
                    },
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup: CreateDataIntegrationFlow expected 200, got {status} with {body}"
        );
    }

    /// `SendDataIntegrationEvent` for one instance, with `request` as its body.
    async fn send_event(&self, instance_id: &str, request: Value) -> (u16, Value) {
        self.send(
            "POST",
            &format!("/api-data/data-integration/instance/{instance_id}/data-integration-events"),
            Some(request),
        )
        .await
    }

    /// `GetDataIntegrationEvent` for one (instance, event) pair.
    async fn get_event(&self, instance_id: &str, event_id: &str) -> (u16, Value) {
        self.send(
            "GET",
            &format!(
                "/api-data/data-integration/instance/{instance_id}/data-integration-events/\
                 {event_id}"
            ),
            None,
        )
        .await
    }

    /// Every run flow `flow_name` of `instance_id` holds IN THE STORE, read through the same
    /// accessor the handlers answer from — so no clock-owed settlement is materialised by the
    /// look and no case depends on how fast the host got there.
    fn stored_runs(
        &self,
        instance_id: &str,
        flow_name: &str,
    ) -> Vec<DataIntegrationFlowExecutionRecord> {
        let state = service_state(&*self.engine).expect("the supplychain store");
        let store = state.lock();
        store
            .flow_executions_from(instance_id, flow_name, "")
            .cloned()
            .collect()
    }

    /// How many runs `instance_id` holds in the store, across every one of its flows.
    fn stored_instance_run_count(&self, instance_id: &str) -> usize {
        let state = service_state(&*self.engine).expect("the supplychain store");
        let store = state.lock();
        store.instance_flow_execution_count(instance_id)
    }

    /// The runs `ListDataIntegrationFlowExecutions` reports for one flow — what a client
    /// polling for its pipeline to have run actually reads.
    async fn listed_runs(&self, case: &str, instance_id: &str, flow: &str) -> Vec<Value> {
        let (status, body) = self
            .send(
                "GET",
                &format!(
                    "/api-data/data-integration/instance/{instance_id}/data-integration-flows/\
                     {flow}/executions?maxResults=20"
                ),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListDataIntegrationFlowExecutions expected 200, got {status} with \
             {body}"
        );
        body["flowExecutions"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: the listing carried no flowExecutions: {body}"))
            .clone()
    }
}

/// The error code a refusal envelope carries.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// One record, in the `JsonObject` form the `data` member documents for a single record.
fn one_record() -> String {
    json!({ "id": "sim-1", "sku": "sku-1" }).to_string()
}

/// A send of the type that names its own target dataset, loading into `identifier` with
/// `operation_type`.
fn dataset_event(identifier: &str, operation_type: &str) -> Value {
    json!({
        "eventType": DATASET_EVENT_TYPE,
        "eventGroupId": "g1",
        "data": one_record(),
        "datasetTarget": {
            "datasetIdentifier": identifier,
            "operationType": operation_type,
        },
    })
}

/// A send of an ENTITY type, whose records go into the dataset the service keeps for that
/// type — no target of its own.
fn entity_event(event_type: &str) -> Value {
    json!({
        "eventType": event_type,
        "eventGroupId": "g1",
        "data": one_record(),
    })
}

/// The dataset identifier each of `runs` reports, in identifier order.
fn run_datasets(runs: &[DataIntegrationFlowExecutionRecord]) -> Vec<String> {
    let mut named: Vec<String> = runs
        .iter()
        .filter_map(|record| {
            record
                .source_info
                .as_ref()
                .and_then(|info| info.dataset_source.as_ref())
                .map(|source| source.dataset_identifier.clone())
        })
        .collect();
    named.sort();
    named
}

/// RULE: a load of records into a data-lake dataset is a change at the data of that dataset,
/// so it begins one run of each flow of that instance whose `DATASET` source reads it — over
/// the dataset's own ARN, however the flow and the load each spelled the identifier, whichever
/// load the event asked for, and whether the event named its target dataset itself or was
/// loaded into the dataset the service keeps for its event type.
#[tokio::test]
async fn a_load_into_a_dataset_begins_one_run_of_each_flow_that_reads_it() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;
    emulator.given_namespace(&instance_id, "warehouse").await;
    let orders = emulator
        .given_dataset(&instance_id, "warehouse", "orders")
        .await;
    let returns = emulator
        .given_dataset(&instance_id, "warehouse", "returns")
        .await;
    emulator.given_namespace(&instance_id, "inbound").await;
    let lines = emulator
        .given_dataset(&instance_id, "inbound", "lines")
        .await;
    // The datasets the service keeps for two ENTITY event types: the names its `eventType`
    // member documents ("scn.data.inventorylevel - Send data to inv_level dataset",
    // "scn.data.forecast - Send data to forecast dataset"), in the `asc` namespace.
    let inv_level = emulator
        .given_dataset(&instance_id, "asc", "inv_level")
        .await;
    let forecast = emulator.given_dataset(&instance_id, "asc", "forecast").await;
    // The account-less spelling of one dataset, which a flow source's own `DatasetIdentifier`
    // pattern (`^[-_/A-Za-z0-9:]+$`) admits beside the full ARN — a send's target must be the
    // full ARN its own `@pattern` fixes, so only the FLOW spells a dataset this way.
    let orders_without_account =
        format!("arn:aws:scn/{instance_id}/namespaces/warehouse/datasets/orders");

    // A flow that reads a dataset NO case loads: its one run, the one its write began, must
    // still be its one run after every load below.
    emulator
        .given_dataset_sourced_flow(&instance_id, "bystander", &returns)
        .await;

    // Rows differ along what the load is: how the FLOW spells the dataset it reads, how the
    // SEND names the dataset it loads (its own target, in either spelling, or the dataset the
    // service keeps for an entity type), and which of the modelled operation types the load
    // performs.
    let rows: Vec<(&str, String, Value, String)> = vec![
        (
            "an event naming its target dataset, appending records",
            orders.clone(),
            dataset_event(&orders, "APPEND"),
            orders.clone(),
        ),
        (
            "an event naming its target dataset, merging records by primary key",
            orders.clone(),
            dataset_event(&orders, "UPSERT"),
            orders.clone(),
        ),
        (
            "an event naming its target dataset, removing records by primary key",
            orders.clone(),
            dataset_event(&orders, "DELETE"),
            orders.clone(),
        ),
        (
            "a dataset of another namespace of the same lake",
            lines.clone(),
            dataset_event(&lines, "APPEND"),
            lines.clone(),
        ),
        (
            "a flow reading the dataset by its account-less spelling",
            orders_without_account.clone(),
            dataset_event(&orders, "APPEND"),
            orders.clone(),
        ),
        (
            "an inventory-level event, loaded into the dataset the service keeps for it",
            inv_level.clone(),
            entity_event("scn.data.inventorylevel"),
            inv_level.clone(),
        ),
        (
            "a forecast event, loaded into the dataset the service keeps for it",
            forecast.clone(),
            entity_event("scn.data.forecast"),
            forecast.clone(),
        ),
    ];

    for (index, (case, flow_source, event, expected_dataset)) in rows.iter().enumerate() {
        let flow = format!("reader-{index}");
        emulator
            .given_dataset_sourced_flow(&instance_id, &flow, flow_source)
            .await;
        // The write begins the one run the records the dataset ALREADY held are owed, so the
        // run the load begins is the one this case is about.
        let before = emulator.stored_runs(&instance_id, &flow).len();
        assert_eq!(
            before, 1,
            "case {case:?}: the flow write begins one run over the dataset it comes to read, \
             got {before}"
        );

        let (status, body) = emulator.send_event(&instance_id, event.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: SendDataIntegrationEvent expected 200, got {status} with {body}"
        );
        let event_id = body["eventId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the send carried no eventId: {body}"))
            .to_string();
        // The service REPORTS the records as loaded...
        let (read_status, read_body) = emulator.get_event(&instance_id, &event_id).await;
        assert_eq!(
            (
                read_status,
                read_body["event"]["datasetTargetDetails"]["datasetLoadExecution"]["status"]
                    .as_str()
            ),
            (200, Some("SUCCEEDED")),
            "case {case:?}: the event must report its load as succeeded, got {read_status} with \
             {read_body}"
        );

        // ...so the flow defined to consume them has run over them: one further run, over the
        // dataset's own ARN, beside the one the write began.
        let after = emulator.stored_runs(&instance_id, &flow);
        assert_eq!(
            after.len(),
            2,
            "case {case:?}: the load must begin one further run of the reading flow, got \
             {after:?}"
        );
        assert_eq!(
            run_datasets(&after),
            vec![expected_dataset.clone(), expected_dataset.clone()],
            "case {case:?}: every run of the flow must report the dataset it read, got {after:?}"
        );

        // And a client reads those runs back, each under its own id.
        let listed = emulator.listed_runs(case, &instance_id, &flow).await;
        let mut ids: Vec<String> = listed
            .iter()
            .map(|run| run["executionId"].as_str().unwrap_or_default().to_string())
            .collect();
        ids.sort();
        ids.dedup();
        assert_eq!(
            ids.len(),
            2,
            "case {case:?}: the listing must report both runs, each under its own executionId, \
             got {listed:?}"
        );
        for run in &listed {
            assert_eq!(
                run["sourceInfo"]["datasetSource"]["datasetIdentifier"].as_str(),
                Some(expected_dataset.as_str()),
                "case {case:?}: a listed run must name the dataset it read, got {run}"
            );
        }

        // The flow that reads another dataset was not loaded, so it has run no further.
        let bystander = emulator.stored_runs(&instance_id, "bystander");
        assert_eq!(
            bystander.len(),
            1,
            "case {case:?}: a flow whose dataset nothing loaded must hold only the run its \
             write began, got {bystander:?}"
        );
    }
}

/// RULE: each load is a change of its own — the data it writes is data no earlier run read —
/// so a dataset loaded again and again begins a run per load, however many runs the flow
/// already holds over that source; a send that recorded no second event (a replayed
/// `clientToken`) loaded nothing twice and begins nothing further.
#[tokio::test]
async fn each_load_into_a_dataset_begins_its_own_run() {
    let case = "loads arriving one after another";
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;
    emulator.given_namespace(&instance_id, "warehouse").await;
    let orders = emulator
        .given_dataset(&instance_id, "warehouse", "orders")
        .await;
    emulator
        .given_dataset_sourced_flow(&instance_id, "orders-flow", &orders)
        .await;

    // Load after load into the one dataset: each is a further change at the flow's source, so
    // the flow's runs grow by exactly one per load — the write's run plus one per send.
    for load in 1..=4 {
        let (status, body) = emulator
            .send_event(&instance_id, dataset_event(&orders, "APPEND"))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: load {load}: SendDataIntegrationEvent expected 200, got {status} \
             with {body}"
        );
        let runs = emulator.stored_runs(&instance_id, "orders-flow");
        assert_eq!(
            runs.len(),
            1 + load,
            "case {case:?}: after {load} load(s) the flow must hold the write's run and one per \
             load, got {runs:?}"
        );
        assert_eq!(
            run_datasets(&runs).len(),
            1 + load,
            "case {case:?}: every run of the flow must report the dataset it read, got {runs:?}"
        );
    }

    // Every run is its own run: distinct ids, all over the one dataset, all readable.
    let listed = emulator.listed_runs(case, &instance_id, "orders-flow").await;
    let mut ids: Vec<String> = listed
        .iter()
        .map(|run| run["executionId"].as_str().unwrap_or_default().to_string())
        .collect();
    ids.sort();
    ids.dedup();
    assert_eq!(
        ids.len(),
        5,
        "case {case:?}: the listing must report one run per change at the source, each under \
         its own executionId, got {listed:?}"
    );

    // A RETRY of one send records no second event, so nothing was loaded a second time and no
    // further run is owed: the token is `@idempotencyToken` on an `@idempotent` operation.
    let token = format!("retry{}", "0".repeat(28));
    let mut request = dataset_event(&orders, "APPEND");
    request["clientToken"] = json!(token);
    let (status, body) = emulator.send_event(&instance_id, request.clone()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the tokened send expected 200, got {status} with {body}"
    );
    let after_first = emulator.stored_runs(&instance_id, "orders-flow").len();
    assert_eq!(
        after_first, 6,
        "case {case:?}: the tokened load is a change of its own, got {after_first} runs"
    );
    let (retry_status, retry_body) = emulator.send_event(&instance_id, request).await;
    assert_eq!(
        (retry_status, retry_body["eventId"].as_str()),
        (200, body["eventId"].as_str()),
        "case {case:?}: the retry must answer with the event the first send recorded, got \
         {retry_status} with {retry_body}"
    );
    let after_retry = emulator.stored_runs(&instance_id, "orders-flow").len();
    assert_eq!(
        after_retry, 6,
        "case {case:?}: a retry that recorded no second event loaded nothing and begins no \
         further run, got {after_retry} runs"
    );
}

/// RULE: only a load that actually WROTE a dataset of the addressed lake is a change at that
/// dataset — a send refused before anything was recorded, a load into the destination the
/// service keeps for an entity type that this lake holds no dataset of that name for, and a
/// load into another dataset each begin no run.
#[tokio::test]
async fn a_load_that_wrote_no_dataset_of_a_flow_begins_no_run() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance().await;
    emulator.given_namespace(&instance_id, "warehouse").await;
    let orders = emulator
        .given_dataset(&instance_id, "warehouse", "orders")
        .await;
    let returns = emulator
        .given_dataset(&instance_id, "warehouse", "returns")
        .await;
    let shipment = emulator
        .given_dataset(&instance_id, "asc", "shipment")
        .await;
    emulator
        .given_dataset_sourced_flow(&instance_id, "orders-flow", &orders)
        .await;
    emulator
        .given_dataset_sourced_flow(&instance_id, "shipment-flow", &shipment)
        .await;
    // A well-formed dataset ARN of this instance the lake holds no dataset under.
    let never_created = format!(
        "arn:aws:scn:{REGION}:000000000000:instance/{instance_id}/namespaces/warehouse/datasets/\
         shipments"
    );

    // The two writes began one run each, and nothing below may add to them.
    let baseline = emulator.stored_instance_run_count(&instance_id);
    assert_eq!(
        baseline, 2,
        "setup: each flow write begins one run over the dataset it reads, got {baseline}"
    );

    // Rows differ along WHY the load wrote no dataset either flow reads: the target is not in
    // the lake at all (refused, nothing recorded), the event's records went into the
    // destination the service keeps for its type and this lake holds no dataset of that name
    // for a flow to read (recorded, the load succeeded), or the records went into another
    // dataset of the same lake.
    let rows: Vec<(&str, Value, u16, Option<&str>)> = vec![
        (
            "a target the lake holds no dataset under",
            dataset_event(&never_created, "APPEND"),
            404,
            None,
        ),
        (
            "an entity type whose dataset of that name the lake does not hold",
            entity_event("scn.data.supplyplan"),
            200,
            Some("SUCCEEDED"),
        ),
        (
            "a load into another dataset of the same lake",
            dataset_event(&returns, "APPEND"),
            200,
            Some("SUCCEEDED"),
        ),
    ];

    for (case, event, expected_status, expected_load) in rows {
        let (status, body) = emulator.send_event(&instance_id, event).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected {expected_status}, got {status} with {body}"
        );
        match expected_load {
            None => assert_eq!(
                error_code(&body),
                "ResourceNotFoundException",
                "case {case:?}: a target nothing holds is the service's not-found, got {body}"
            ),
            Some(expected) => {
                let event_id = body["eventId"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: the send carried no eventId: {body}"))
                    .to_string();
                let (read_status, read_body) = emulator.get_event(&instance_id, &event_id).await;
                assert_eq!(
                    (
                        read_status,
                        read_body["event"]["datasetTargetDetails"]["datasetLoadExecution"]
                            ["status"]
                            .as_str()
                    ),
                    (200, Some(expected)),
                    "case {case:?}: the event must report the load it drove, got {read_status} \
                     with {read_body}"
                );
            }
        }
        let total = emulator.stored_instance_run_count(&instance_id);
        assert_eq!(
            total, baseline,
            "case {case:?}: a load that wrote no dataset these flows read begins no run, got \
             {total} runs"
        );
        for flow in ["orders-flow", "shipment-flow"] {
            let runs = emulator.stored_runs(&instance_id, flow);
            assert_eq!(
                runs.len(),
                1,
                "case {case:?}: {flow} must still hold only the run its write began, got {runs:?}"
            );
        }
    }
}
