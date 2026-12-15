// SPDX-License-Identifier: CC0-1.0

//! Which of a metadata put's refusals of its `datasetArn` comes first, over the wire.
//!
//! RULE: a metadata put asks its `datasetArn` two questions whose answers no later moment
//! changes — does it resolve, and does it resolve to a dataset of the type this operation
//! serves — and both are answered BEFORE the dataset's transient busy state, so a put a
//! dataset of another type can never serve is refused as the input fault it is
//! (`InvalidInputException`, 400, worded by the operation carrying the records) even while
//! that dataset is in use, rather than with the retryable `ResourceInUseException` (409).
//! A dataset of the MATCHING type that is in use still answers 409: being busy is the one
//! fault a later call can get past.
//!
//! The suite drives the three puts through the production router, so what it asserts is
//! what a client sees — the status, the `x-amzn-errortype` and the `message` — and reads
//! back through the shared engine's store what a refused call must not have persisted.
//!
//! The rows are a table. They differ along what the rule generalises over: the operation
//! (and so the type its records are), the type the in-use dataset IS — every published
//! type the put does not serve, in the casing a dataset ARN renders it and in the lower
//! case the control plane documents as equivalent, plus segments naming no published type
//! at all — and the ARN's partition, region, account and dataset-group name.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::state::{
    service_state, ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState, DatasetType,
    MetadataKind,
};

/// The region the request's SigV4 credential scope names. Nothing in this service is
/// regional; the scope is what routes the request.
const REGION: &str = "us-east-1";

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
/// (`CreateDataset` lives in the `personalize` service) and read back what a put persisted.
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

    /// Register a dataset as `CreateDataset` does, optionally busy the way whoever holds it
    /// (an import job) would mark it.
    fn seed_dataset(&self, dataset_arn: &str, in_use: bool) {
        self.store()
            .lock()
            .register_dataset(dataset_arn)
            .expect("the store accepts the dataset")
            .in_use = in_use;
    }

    /// The ids the dataset holds in its `kind` collection, in the store's own order.
    fn stored_ids(&self, dataset_arn: &str, kind: MetadataKind) -> Vec<String> {
        let store = self.store();
        let guard = store.lock();
        guard
            .datasets
            .get(dataset_arn)
            .map(|dataset| dataset.records(kind).keys().cloned().collect())
            .unwrap_or_default()
    }
}

/// One metadata put, as a row addresses it: the route, the records member and the member a
/// record of it carries its own id in (`smithy_query(query="shape", shape="Item,User,
/// Action")`).
struct Put {
    route: &'static str,
    kind: MetadataKind,
    collection: &'static str,
    id_member: &'static str,
}

const PUTS: [Put; 3] = [
    Put {
        route: "/items",
        kind: MetadataKind::Items,
        collection: "items",
        id_member: "itemId",
    },
    Put {
        route: "/users",
        kind: MetadataKind::Users,
        collection: "users",
        id_member: "userId",
    },
    Put {
        route: "/actions",
        kind: MetadataKind::Actions,
        collection: "actions",
        id_member: "actionId",
    },
];

impl Put {
    /// A minimal one-record body for this put.
    fn body(&self, dataset_arn: &str, id: &str) -> Value {
        json!({ "datasetArn": dataset_arn, self.collection: [{ self.id_member: id }] })
    }

    /// The type of dataset this put serves, upper-cased the way a dataset ARN's last
    /// segment renders it.
    fn own_segment(&self) -> String {
        self.kind.dataset_type().as_str().to_ascii_uppercase()
    }

    /// What this put answers for a `datasetArn` that RESOLVES but names a dataset of
    /// another type, written out here independently of the service's own helper so a drift
    /// in that helper fails this suite: the actions put names the offending dataset and the
    /// type it ingests, while the items and users puts state the field-level refusal of the
    /// input member.
    fn type_mismatch_message(&self, dataset_arn: &str) -> String {
        match self.kind {
            MetadataKind::Actions => format!("{dataset_arn} is not a valid ACTIONS dataset."),
            MetadataKind::Items | MetadataKind::Users => INVALID_DATASET_ARN.to_string(),
        }
    }
}

/// What a metadata put answers for a `datasetArn` that resolves to no dataset: the input
/// member's name prefixed with `Invalid `, with nothing from the request in it.
const INVALID_DATASET_ARN: &str = "Invalid datasetArn";

/// A Personalize dataset ARN naming `segment` as its type: the resource of a dataset ARN is
/// `dataset/<dataset group name>/<DATASET_TYPE>`.
fn dataset_arn(partition: &str, region: &str, account: &str, group: &str, segment: &str) -> String {
    format!("arn:{partition}:personalize:{region}:{account}:dataset/{group}/{segment}")
}

/// The type segments `put` cannot serve: every other published type ([`DatasetType::ALL`],
/// whose doc cites the control plane's documented `datasetType` list) upper- and
/// lower-cased, then segments naming no published type at all — a near miss and a name.
fn segments_the_put_cannot_serve(put: &Put) -> Vec<String> {
    let serves = put.kind.dataset_type();
    let mut segments: Vec<String> = Vec::new();
    for other in DatasetType::ALL.into_iter().filter(|other| *other != serves) {
        segments.push(other.as_str().to_ascii_uppercase());
        segments.push(other.as_str().to_ascii_lowercase());
    }
    segments.push("ITEM".to_string());
    segments.push("my-dataset".to_string());
    segments
}

fn assert_refused(case: &str, reply: &Reply, status: u16, error_type: &str) {
    assert_eq!(
        reply.status, status,
        "case {case:?}: expected HTTP {status}, got {} / {:?} {:?}",
        reply.status, reply.error_type, reply.body
    );
    assert_eq!(
        reply.error_type, error_type,
        "case {case:?}: expected the error type {error_type:?}, got {:?}",
        reply.error_type
    );
}

/// RULE: a `datasetArn` naming a dataset of a type the put does not serve is refused
/// `InvalidInputException` (400) with that operation's wording whether or not the dataset is
/// in use, because no retry changes the type a submitted ARN resolves to.
#[tokio::test]
async fn an_in_use_dataset_of_another_type_is_still_refused_as_an_input_fault() {
    // The ARN shapes the fault is addressed through: the model's `datasetArn` pattern
    // (`^arn:([a-z\d-]+):personalize:.*:.*:.+$`) admits each of these.
    let shapes: [(&str, &str, &str); 3] = [
        ("aws", "us-east-1", "123456789012"),
        ("aws-cn", "cn-north-1", "210987654321"),
        ("aws-us-gov", "us-gov-west-1", ""),
    ];
    let emulator = Emulator::new();

    for (index, (partition, region, account)) in shapes.into_iter().enumerate() {
        for put in &PUTS {
            for segment in segments_the_put_cannot_serve(put) {
                let group = format!("busy-wrong-{index}-{}-{segment}", put.collection);
                let arn = dataset_arn(partition, region, account, &group, &segment);
                emulator.seed_dataset(&arn, true);

                let case = format!("{} into an IN-USE {segment:?} dataset {arn:?}", put.route);
                let reply = emulator.post(put.route, &put.body(&arn, "record-1")).await;
                assert_refused(&case, &reply, 400, "InvalidInputException");
                let expected = put.type_mismatch_message(&arn);
                assert_eq!(
                    reply.message(),
                    expected,
                    "case {case:?}: expected the message {expected:?}, got {:?}",
                    reply.message()
                );
                assert_eq!(
                    emulator.stored_ids(&arn, put.kind),
                    Vec::<String>::new(),
                    "case {case:?}: a refused put must store nothing, got {:?}",
                    emulator.stored_ids(&arn, put.kind)
                );
            }
        }
    }
}

/// RULE, from the other side: the busy state is still answered for the one dataset the put
/// could otherwise serve, so reaching the type fault first takes nothing away from the
/// modelled `ResourceInUseException` (409).
#[tokio::test]
async fn an_in_use_dataset_of_the_matching_type_still_answers_the_modelled_in_use_error() {
    let emulator = Emulator::new();

    for put in &PUTS {
        let arn = dataset_arn(
            "aws",
            "us-east-1",
            "123456789012",
            &format!("busy-own-{}", put.collection),
            &put.own_segment(),
        );
        emulator.seed_dataset(&arn, true);

        let case = format!("{} into an in-use dataset of its own type", put.route);
        let reply = emulator.post(put.route, &put.body(&arn, "record-1")).await;
        assert_refused(&case, &reply, 409, "ResourceInUseException");
        assert_eq!(
            emulator.stored_ids(&arn, put.kind),
            Vec::<String>::new(),
            "case {case:?}: a refused put must store nothing, got {:?}",
            emulator.stored_ids(&arn, put.kind)
        );
    }
}

/// RULE: the other two answers the same `datasetArn` can earn are unchanged by the order —
/// an ARN resolving to no dataset is the field-level refusal of the member, and a dataset of
/// the matching type that is not busy takes the records.
#[tokio::test]
async fn an_unresolvable_arn_and_a_ready_dataset_answer_as_before() {
    let emulator = Emulator::new();

    for put in &PUTS {
        let absent = dataset_arn(
            "aws",
            "us-east-1",
            "123456789012",
            &format!("never-registered-{}", put.collection),
            &put.own_segment(),
        );
        let case = format!("{} into an unregistered dataset", put.route);
        let reply = emulator
            .post(put.route, &put.body(&absent, "record-1"))
            .await;
        assert_refused(&case, &reply, 400, "InvalidInputException");
        assert_eq!(
            reply.message(),
            INVALID_DATASET_ARN,
            "case {case:?}: expected the message {INVALID_DATASET_ARN:?}, got {:?}",
            reply.message()
        );

        let ready = dataset_arn(
            "aws",
            "us-east-1",
            "123456789012",
            &format!("ready-{}", put.collection),
            &put.own_segment(),
        );
        emulator.seed_dataset(&ready, false);
        let case = format!("{} into a ready dataset of its own type", put.route);
        let reply = emulator.post(put.route, &put.body(&ready, "record-1")).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected HTTP 200, got {} / {:?} {:?}",
            reply.status, reply.error_type, reply.body
        );
        assert_eq!(
            emulator.stored_ids(&ready, put.kind),
            vec!["record-1".to_string()],
            "case {case:?}: expected exactly the record it carried, got {:?}",
            emulator.stored_ids(&ready, put.kind)
        );
    }
}
