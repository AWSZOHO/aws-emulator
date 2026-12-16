// SPDX-License-Identifier: CC0-1.0

//! Which tracking ids `PutActionInteractions` can ingest an action-interaction stream
//! through, over the wire.
//!
//! RULE: ingesting action interactions is a capability of what a `trackingId` names, not of
//! the registry holding the id — the stream belongs to an Action interactions dataset, so a
//! tracking id serves it only where the dataset group behind that id holds a registered
//! dataset of that type. A tracking id without one is refused as the input fault it is
//! (`InvalidInputException`, 400, with the service's fixed capability sentence) and
//! persists nothing, exactly as a metadata put refuses a `datasetArn` naming a dataset of a
//! type its records are not; like that refusal it is answered before the tracker's
//! transient busy state, because no retry puts a dataset behind a tracking id.
//!
//! The bound of the rule is the other stream: the item interactions a tracker ingests are
//! the event tracker's own, so `PutEvents` asks only whether the tracking id resolves and
//! ingests through a tracker this put cannot serve.
//!
//! The suite drives the puts through the production router, so what it asserts is what a
//! client sees — the status, the `x-amzn-errortype` and the `message` — and reads back
//! through the shared engine's store what a refused call must not have persisted (every
//! operation of this service answers an empty body).
//!
//! The rows are a table. They differ along what the rule generalises over: what stands
//! behind the tracking id (nothing at all, a tracker with no dataset group, a group holding
//! no dataset, a group holding a dataset of every OTHER published type, a dataset of that
//! type in a different group, segments naming no published type), the casing the dataset
//! ARN's type segment is written in, and the ARN's partition, region, account and
//! dataset-group name.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::state::{service_state, ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState, DatasetType};

/// The region the request's SigV4 credential scope names. Nothing in this service is
/// regional; the scope is what routes the request.
const REGION: &str = "us-east-1";

/// What this operation answers for a tracking id it can ingest no action-interaction stream
/// through, written out here independently of the service's own constant so a drift in that
/// constant fails this suite. The whole sentence is fixed text.
const ACTION_INTERACTIONS_NOT_SUPPORTED: &str = "ActionInteractions is not supported.";

/// One wire answer, reduced to what a client can branch on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_type: String,
    body: String,
}

impl Reply {
    /// The `message` of a refusal, or the empty string for an answer carrying none.
    fn message(&self) -> String {
        serde_json::from_str::<Value>(&self.body)
            .ok()
            .and_then(|body| {
                body.get("message")
                    .or_else(|| body.get("Message"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default()
    }
}

/// This service alone on a fresh engine, driven in-process through the production router.
/// The engine is kept so the suite can seed the registry the control plane fills
/// (`CreateDataset` / `CreateEventTracker` live in the `personalize` service) and read back
/// what a put persisted.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<::engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are verified by the emulator, never by a service; this suite is about
        // behaviour, so nothing is verified. The header is still what routes the request.
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn post(&self, uri: &str, body: &Value) -> Reply {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/personalize/aws4_request, \
             SignedHeaders=host, Signature=deadbeef"
        );
        let request = ::http::Request::builder()
            .method("POST")
            .uri(uri)
            .header("host", format!("personalize-events.{REGION}.amazonaws.com"))
            .header("authorization", authorization)
            .header("content-type", "application/json")
            .body(::bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = String::from_utf8_lossy(&response.into_body()).to_string();
        Reply {
            status,
            error_type,
            body,
        }
    }

    fn store(
        &self,
    ) -> ::engine::ServiceState<ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState> {
        service_state(&*self.engine).expect("the shared engine holds this service's store")
    }

    /// Register an event tracker against the dataset group whoever minted the tracking id
    /// recorded for it, as `CreateEventTracker` does — or, for an Action interactions
    /// dataset's tracking id, as `CreateDataset` does.
    fn seed_tracker(&self, tracking_id: &str, dataset_group_arn: Option<&str>) {
        self.store()
            .lock()
            .register_event_tracker(tracking_id, dataset_group_arn.map(str::to_string))
            .expect("the store accepts the tracker");
    }

    /// Register a dataset, as `CreateDataset` does. The type comes from the ARN, which is
    /// where the control plane records it.
    fn seed_dataset(&self, dataset_arn: &str) {
        self.store()
            .lock()
            .register_dataset(dataset_arn)
            .expect("the store accepts the dataset");
    }

    /// Withdraw a dataset, as `DeleteDataset` does.
    fn forget_dataset(&self, dataset_arn: &str) {
        self.store().lock().forget_dataset(dataset_arn);
    }

    /// Mark a registered tracker busy, the way an import job holding it would.
    fn mark_tracker_in_use(&self, tracking_id: &str) {
        self.store()
            .lock()
            .event_tracker_mut(tracking_id)
            .expect("the tracker is registered")
            .in_use = true;
    }

    /// How many records the tracker's action-interaction stream holds.
    fn stored_interactions(&self, tracking_id: &str) -> usize {
        let store = self.store();
        let guard = store.lock();
        guard
            .event_trackers
            .get(tracking_id)
            .map_or(0, |tracker| tracker.action_interactions.len())
    }

    /// How many records the tracker's item-interaction stream holds.
    fn stored_events(&self, tracking_id: &str) -> usize {
        let store = self.store();
        let guard = store.lock();
        guard
            .event_trackers
            .get(tracking_id)
            .map_or(0, |tracker| tracker.events.len())
    }
}

/// A Personalize dataset group ARN, whose resource is `dataset-group/<name>`.
fn group_arn(partition: &str, region: &str, account: &str, name: &str) -> String {
    format!("arn:{partition}:personalize:{region}:{account}:dataset-group/{name}")
}

/// A Personalize dataset ARN of the group `group`, whose resource is
/// `dataset/<dataset group name>/<DATASET_TYPE>`.
fn dataset_arn(partition: &str, region: &str, account: &str, group: &str, segment: &str) -> String {
    format!("arn:{partition}:personalize:{region}:{account}:dataset/{group}/{segment}")
}

/// A minimal, otherwise valid one-record `PutActionInteractions` body.
fn put_action_interactions_body(tracking_id: &str) -> Value {
    json!({
        "trackingId": tracking_id,
        "actionInteractions": [{
            "actionId": "action-1",
            "sessionId": "session-1",
            "timestamp": 1_764_000_000.0,
            "eventType": "Taken",
        }],
    })
}

/// A minimal, otherwise valid one-record `PutEvents` body.
fn put_events_body(tracking_id: &str) -> Value {
    json!({
        "trackingId": tracking_id,
        "sessionId": "session-1",
        "eventList": [{ "eventType": "click", "sentAt": 1_764_000_000.0 }],
    })
}

/// One row of the table: what the registry holds behind the tracking id, and whether the
/// put is served.
struct Row {
    label: String,
    /// The dataset group recorded for the tracker, or `None` for a tracker registered
    /// without one.
    group: Option<String>,
    /// The datasets registered before the call.
    datasets: Vec<String>,
    served: bool,
}

/// The rows, over three ARN shapes the model's `datasetArn` pattern admits.
fn rows() -> Vec<Row> {
    // (partition, region, account), as `datasetArn`'s pattern
    // (`^arn:([a-z\d-]+):personalize:.*:.*:.+$`) admits each.
    let shapes: [(&str, &str, &str); 3] = [
        ("aws", "us-east-1", "123456789012"),
        ("aws-cn", "cn-north-1", "210987654321"),
        ("aws-us-gov", "us-gov-west-1", ""),
    ];
    let mut rows = Vec::new();
    for (index, (partition, region, account)) in shapes.into_iter().enumerate() {
        let name = format!("group-{index}");
        let group = group_arn(partition, region, account, &name);
        let of_group = |segment: &str| dataset_arn(partition, region, account, &name, segment);

        // The type segment as a dataset ARN renders it, and in the lower case the control
        // plane documents as an equivalent spelling of the same type.
        for segment in ["ACTION_INTERACTIONS", "action_interactions"] {
            rows.push(Row {
                label: format!("an {segment} dataset of the tracker's own group {group}"),
                group: Some(group.clone()),
                datasets: vec![of_group(segment)],
                served: true,
            });
        }
        rows.push(Row {
            label: format!("a group holding no dataset at all ({group})"),
            group: Some(group.clone()),
            datasets: Vec::new(),
            served: false,
        });
        // Every OTHER published type, from the service's own catalog of them (whose doc
        // cites the control plane's documented `datasetType` list) rather than a list
        // restated here — none of them is the dataset this stream belongs to.
        for other in DatasetType::ALL
            .into_iter()
            .filter(|other| *other != DatasetType::ActionInteractions)
        {
            let segment = other.as_str().to_ascii_uppercase();
            rows.push(Row {
                label: format!("a group holding only a {segment} dataset"),
                group: Some(group.clone()),
                datasets: vec![of_group(&segment)],
                served: false,
            });
        }
        // A near miss on the type segment and a name that is no type at all: the segment IS
        // the dataset's type, so a dataset whose segment names no published type is a
        // dataset of no type.
        for segment in ["ACTIONINTERACTIONS", "my-dataset"] {
            rows.push(Row {
                label: format!("a group holding a dataset whose type segment is {segment:?}"),
                group: Some(group.clone()),
                datasets: vec![of_group(segment)],
                served: false,
            });
        }
        rows.push(Row {
            label: format!("an ACTION_INTERACTIONS dataset of ANOTHER group than {group}"),
            group: Some(group.clone()),
            datasets: vec![dataset_arn(
                partition,
                region,
                account,
                &format!("other-{index}"),
                "ACTION_INTERACTIONS",
            )],
            served: false,
        });
        rows.push(Row {
            label: "a tracker registered with no dataset group, beside that dataset"
                .to_string(),
            group: None,
            datasets: vec![of_group("ACTION_INTERACTIONS")],
            served: false,
        });
    }
    rows
}

fn assert_capability_fault(case: &str, reply: &Reply, tracking_id: &str) {
    assert_eq!(
        reply.status, 400,
        "case {case:?}: expected HTTP 400, got {} / {:?} {:?}",
        reply.status, reply.error_type, reply.body
    );
    assert_eq!(
        reply.error_type, "InvalidInputException",
        "case {case:?}: expected the error type \"InvalidInputException\", got {:?}",
        reply.error_type
    );
    // Equality is what rules out an echo of the submitted id: any id spliced into the
    // sentence would make it differ from the one the service words.
    assert_eq!(
        reply.message(),
        ACTION_INTERACTIONS_NOT_SUPPORTED,
        "case {case:?}: expected the message {ACTION_INTERACTIONS_NOT_SUPPORTED:?}, got {:?}",
        reply.message()
    );
    assert!(
        !reply.body.contains(tracking_id),
        "case {case:?}: the refusal must not echo the submitted tracking id, got {:?}",
        reply.body
    );
}

/// RULE: a `trackingId` ingests an action-interaction stream only where the dataset group
/// behind it holds a registered Action interactions dataset; any other registry state is
/// the capability fault, and persists nothing.
#[tokio::test]
async fn action_interactions_ingest_only_where_an_action_interactions_dataset_stands_behind_the_id() {
    for row in rows() {
        // A fresh emulator per row, so the row's own call is all its store holds.
        let emulator = Emulator::new();
        let tracking_id = "tracker-1";
        for dataset in &row.datasets {
            emulator.seed_dataset(dataset);
        }
        emulator.seed_tracker(tracking_id, row.group.as_deref());

        let case = format!("/action-interactions with {}", row.label);
        let reply = emulator
            .post(
                "/action-interactions",
                &put_action_interactions_body(tracking_id),
            )
            .await;
        if row.served {
            assert_eq!(
                (reply.status, reply.body.as_str()),
                (200, ""),
                "case {case:?}: expected HTTP 200 with an empty body, got {} / {:?} {:?}",
                reply.status,
                reply.error_type,
                reply.body
            );
            assert_eq!(
                emulator.stored_interactions(tracking_id),
                1,
                "case {case:?}: expected the one record it carried to be persisted, got {}",
                emulator.stored_interactions(tracking_id)
            );
        } else {
            assert_capability_fault(&case, &reply, tracking_id);
            assert_eq!(
                emulator.stored_interactions(tracking_id),
                0,
                "case {case:?}: a refused call must persist nothing, got {}",
                emulator.stored_interactions(tracking_id)
            );
        }
    }
}

/// RULE, from the registry's side: the capability is a question about what the store holds
/// at the call, so the identical call is refused, then served once the dataset the stream
/// belongs to is registered, then refused again once it is withdrawn.
#[tokio::test]
async fn ingestion_follows_the_dataset_the_control_plane_reports() {
    let emulator = Emulator::new();
    let tracking_id = "tracker-1";
    let group = group_arn("aws", REGION, "123456789012", "demo");
    let dataset = dataset_arn("aws", REGION, "123456789012", "demo", "ACTION_INTERACTIONS");
    emulator.seed_tracker(tracking_id, Some(&group));
    let body = put_action_interactions_body(tracking_id);

    let before = emulator.post("/action-interactions", &body).await;
    assert_capability_fault("before the dataset is registered", &before, tracking_id);

    emulator.seed_dataset(&dataset);
    let served = emulator.post("/action-interactions", &body).await;
    assert_eq!(
        (served.status, served.body.as_str()),
        (200, ""),
        "case \"with the dataset registered\": expected HTTP 200 with an empty body, got {} / \
         {:?} {:?}",
        served.status,
        served.error_type,
        served.body
    );
    assert_eq!(
        emulator.stored_interactions(tracking_id),
        1,
        "case \"with the dataset registered\": expected one persisted record, got {}",
        emulator.stored_interactions(tracking_id)
    );

    emulator.forget_dataset(&dataset);
    let after = emulator.post("/action-interactions", &body).await;
    assert_capability_fault("after the dataset is withdrawn", &after, tracking_id);
    assert_eq!(
        emulator.stored_interactions(tracking_id),
        1,
        "case \"after the dataset is withdrawn\": the refused call must persist nothing, got {}",
        emulator.stored_interactions(tracking_id)
    );
}

/// RULE: the capability is answered BEFORE the tracker's transient busy state, because no
/// retry puts a dataset behind a tracking id — while a tracker the put CAN serve still
/// answers the modelled `ResourceInUseException` (409), so reaching the capability fault
/// first takes nothing away from it.
#[tokio::test]
async fn a_busy_tracker_answers_the_capability_fault_first_and_the_in_use_error_otherwise() {
    let emulator = Emulator::new();
    let group = group_arn("aws", REGION, "123456789012", "demo");
    let dataset = dataset_arn("aws", REGION, "123456789012", "demo", "ACTION_INTERACTIONS");

    // A busy tracker with nothing behind it: the input fault, not the retryable 409.
    let without = "tracker-without-the-dataset";
    emulator.seed_tracker(without, Some(&group));
    emulator.mark_tracker_in_use(without);
    let reply = emulator
        .post("/action-interactions", &put_action_interactions_body(without))
        .await;
    assert_capability_fault("an in-use tracker with no dataset behind it", &reply, without);

    // The same tracker once the dataset stands behind it: the modelled busy state.
    emulator.seed_dataset(&dataset);
    let reply = emulator
        .post("/action-interactions", &put_action_interactions_body(without))
        .await;
    assert_eq!(
        reply.status, 409,
        "case \"an in-use tracker the put can serve\": expected HTTP 409, got {} / {:?} {:?}",
        reply.status, reply.error_type, reply.body
    );
    assert_eq!(
        reply.error_type, "ResourceInUseException",
        "case \"an in-use tracker the put can serve\": expected the modelled in-use error, got {:?}",
        reply.error_type
    );
    assert_eq!(
        emulator.stored_interactions(without),
        0,
        "case \"an in-use tracker the put can serve\": a refused call persists nothing, got {}",
        emulator.stored_interactions(without)
    );
}

/// The BOUND of the rule: the item-interaction stream belongs to the event tracker itself,
/// so `PutEvents` asks only whether the tracking id resolves — the same tracker that can
/// ingest no action interactions ingests events.
#[tokio::test]
async fn put_events_ingests_through_a_tracker_that_serves_no_action_interactions() {
    let emulator = Emulator::new();
    let group = group_arn("aws", REGION, "123456789012", "demo");

    for (case, tracking_id, tracker_group) in [
        ("a tracker with no dataset group", "tracker-1", None),
        (
            "a tracker whose group holds no dataset",
            "tracker-2",
            Some(group.as_str()),
        ),
    ] {
        emulator.seed_tracker(tracking_id, tracker_group);

        let interactions = emulator
            .post(
                "/action-interactions",
                &put_action_interactions_body(tracking_id),
            )
            .await;
        assert_capability_fault(case, &interactions, tracking_id);

        let events = emulator
            .post("/events", &put_events_body(tracking_id))
            .await;
        assert_eq!(
            (events.status, events.body.as_str()),
            (200, ""),
            "case {case:?}: expected /events to be served with HTTP 200 and an empty body, got \
             {} / {:?} {:?}",
            events.status,
            events.error_type,
            events.body
        );
        assert_eq!(
            emulator.stored_events(tracking_id),
            1,
            "case {case:?}: expected the event to be persisted, got {}",
            emulator.stored_events(tracking_id)
        );
    }
}
