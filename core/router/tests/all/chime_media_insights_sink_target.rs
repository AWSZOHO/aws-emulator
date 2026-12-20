// SPDX-License-Identifier: CC0-1.0

//! WHEN a media insights pipeline configuration names where its insights are to be delivered,
//! the service that OWNS that destination decides whether the configuration is created at all.
//!
//! RULE: **`CreateMediaInsightsPipelineConfiguration` resolves every sink element's
//! `InsightsTarget` against the service that owns it — a `KinesisDataStreamSink` against Amazon
//! Kinesis — before it stores anything, and a target that service reports it holds nothing
//! under is refused with the modelled `NotFoundException` (HTTP 404) with NOTHING stored, so
//! the name stays free.** The verdict is read from CURRENT Kinesis state at every create, so a
//! target accepted while the stream is held is refused once it has been deleted.
//!
//! This suite needs the Chime SDK media pipelines service and Amazon Kinesis on ONE engine: the
//! media-pipelines service asks the owning service through the in-process callback, so a
//! single-service router has nothing to ask and refuses nothing on a sink target. The service
//! crate's own `insights_element_topology` suite pins everything that does not need Kinesis
//! (the element-set rules, the channel rule, what a refusal leaves behind), so neither suite
//! can prove this hand-off alone.
//!
//! The rows differ along what the rule generalises over: whether the owning service holds the
//! stream at all (held, never created, deleted), which position in the `Elements` list carries
//! the absent target, how many data-stream sinks the list carries, a sink carrying no target,
//! and a target naming no Kinesis resource — on which nothing is established, so nothing is
//! refused.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmediapipelines_chimesdkmediapipelinesservice::state::NOT_FOUND_MESSAGE;
use service_com_amazonaws_kinesis_kinesis_20131202::state::{STREAM_ACTIVE, STREAM_MODE_ON_DEMAND};
use smithy_server_runtime::MultiServiceRouter;

// A SigV4 `Authorization` header whose credential scope names the signing name, from the
// router suite that already states that rule — one `Authorization` builder per test binary.
use crate::rds_docdb_neptune_signing_name_routing::authorization;

/// The Region every request here is signed for, which is the Region the credential scope
/// [`authorization`] builds names, and the one every ARN below carries.
const REGION: &str = "us-east-1";

/// The Chime SDK media pipelines endpoint host, and the collection route the configuration
/// operations hang off (`smithy_query(query="digest")`).
const CHIME_HOST: &str = "media-pipelines-chime.us-east-1.amazonaws.com";
const CONFIGURATIONS: &str = "/media-insights-pipeline-configurations";

/// The error shape a create naming an unheld target carries, and the `ErrorCode` that shape
/// carries beside its message. Sources:
/// `smithy_query(query="operation",operation="CreateMediaInsightsPipelineConfiguration")` and
/// `smithy_query(query="shape",shape="ErrorCode")`.
const NOT_FOUND: &str = "NotFoundException";
const NOT_FOUND_CODE: &str = "NotFound";

/// A `ResourceAccessRoleArn` satisfying the modelled `Arn` shape. No IAM is mounted here, so
/// nothing is established about the role and the create refuses nothing on it.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/media-insights-access";

/// How long a wait for a stream to reach a state of its own is given. Generous on purpose:
/// what is under test is the state the stream settles in, never how fast the host gets there.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How often such a wait looks again.
const LOOK_AGAIN: Duration = Duration::from_millis(20);

/// This emulator: the two services the rule spans, on ONE shared engine, with request
/// authentication off — each call carries a credential scope (which is what names the Region)
/// without a computed signature.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_chimesdkmediapipelines_chimesdkmediapipelinesservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_kinesis_kinesis_20131202::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// One `awsJson1_1` Amazon Kinesis operation, answering its status and parsed body.
    async fn kinesis(&self, operation: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://kinesis.{REGION}.amazonaws.com/"))
            .header("host", format!("kinesis.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("Kinesis_20131202.{operation}"))
            .header("authorization", authorization("kinesis"))
            .body(bytes::Bytes::from(body.to_string()))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One Amazon Kinesis operation that must succeed.
    async fn kinesis_ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, parsed) = self.kinesis(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: kinesis {operation} must succeed, got {status} {parsed}"
        );
        parsed
    }

    /// Create the data stream `name`, wait for it to report `ACTIVE`, and answer the
    /// `StreamARN` Kinesis itself reports for it — never one this suite assembles.
    ///
    /// The wait looks again until the status holds or a generous deadline passes; it bounds
    /// nothing by how long the transition took.
    async fn active_stream(&self, name: &str) -> String {
        self.kinesis_ok(
            name,
            "CreateStream",
            &json!({
                "StreamName": name,
                "StreamModeDetails": { "StreamMode": STREAM_MODE_ON_DEMAND },
            }),
        )
        .await;
        let deadline = Instant::now() + SETTLE_DEADLINE;
        loop {
            let summary = self
                .kinesis_ok(name, "DescribeStreamSummary", &json!({ "StreamName": name }))
                .await;
            let reported = &summary["StreamDescriptionSummary"];
            if reported["StreamStatus"].as_str() == Some(STREAM_ACTIVE) {
                return reported["StreamARN"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {name:?}: an ACTIVE stream reports its ARN, got {summary}")
                    })
                    .to_string();
            }
            assert!(
                Instant::now() < deadline,
                "case {name:?}: the stream {name} never reported {STREAM_ACTIVE}, last {summary}"
            );
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }

    /// Delete the stream `name` and wait until its own control plane reports it gone, which is
    /// when the answer the media-pipelines service reads becomes "there is no such stream".
    async fn delete_stream_and_wait(&self, name: &str) {
        self.kinesis_ok(name, "DeleteStream", &json!({ "StreamName": name }))
            .await;
        let deadline = Instant::now() + SETTLE_DEADLINE;
        loop {
            let (status, described) = self
                .kinesis("DescribeStreamSummary", &json!({ "StreamName": name }))
                .await;
            if status != 200 {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "case {name:?}: the deleted stream is still reported by its own control plane: \
                 {status} with {described}"
            );
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }

    /// One Chime SDK media pipelines request.
    async fn chime(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let payload = match body {
            Some(value) => bytes::Bytes::from(value.to_string()),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{CHIME_HOST}{path}"))
            .header("host", CHIME_HOST)
            .header("content-type", "application/json")
            .header("authorization", authorization("chime"))
            .body(payload)
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }
}

/// A data-stream sink element targeting `target`, or one carrying no target at all.
fn data_stream_sink(target: Option<&str>) -> Value {
    match target {
        Some(arn) => json!({
            "Type": "KinesisDataStreamSink",
            "KinesisDataStreamSinkConfiguration": { "InsightsTarget": arn },
        }),
        None => json!({ "Type": "KinesisDataStreamSink" }),
    }
}

/// The error shape a refusal names, out of the restJson1 envelope's `__type`, which may carry
/// the shape's namespace.
fn error_shape_of(payload: &Value) -> String {
    payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// One row: the elements a create carries, and whether the owning service refuses it.
struct Row {
    case: &'static str,
    elements: Vec<Value>,
    refused: bool,
}

/// RULE: every sink target a create names is resolved where its owning service holds it; one
/// that service holds nothing under is the modelled 404 and stores nothing, while a create
/// whose targets all resolve — and one naming nothing that service owns — is served and reads
/// back with the targets it carried.
#[tokio::test]
async fn a_configuration_resolves_every_sink_target_in_its_owning_service() {
    let emulator = Emulator::new();
    let held = emulator.active_stream("insights-held").await;
    let second = emulator.active_stream("insights-second").await;
    let removed = emulator.active_stream("insights-removed").await;
    emulator.delete_stream_and_wait("insights-removed").await;

    // The target forms the rows name beside the held one, each well-formed under the member's
    // modelled `@pattern` (`^arn[\/\:\-\_\.a-zA-Z0-9]+$`).
    let account = engine::EMULATOR_ACCOUNT_ID;
    let never_created = format!("arn:aws:kinesis:{REGION}:{account}:stream/insights-never-created");
    let other_region = "arn:aws:kinesis:eu-west-1:000000000000:stream/insights-held".to_string();
    let not_kinesis = format!("arn:aws:sqs:{REGION}:{account}:insights");

    let rows = [
        Row {
            case: "a stream the owning service holds",
            elements: vec![data_stream_sink(Some(&held))],
            refused: false,
        },
        Row {
            case: "two held streams",
            elements: vec![
                data_stream_sink(Some(&held)),
                data_stream_sink(Some(&second)),
            ],
            refused: false,
        },
        Row {
            case: "a sink carrying no target at all",
            elements: vec![data_stream_sink(None)],
            refused: false,
        },
        Row {
            case: "a target naming no resource of that service",
            elements: vec![data_stream_sink(Some(&not_kinesis))],
            refused: false,
        },
        Row {
            case: "a stream name nothing was ever created under",
            elements: vec![data_stream_sink(Some(&never_created))],
            refused: true,
        },
        Row {
            case: "the ARN of a stream whose delete has completed",
            elements: vec![data_stream_sink(Some(&removed))],
            refused: true,
        },
        Row {
            case: "the held stream's name in another Region",
            elements: vec![data_stream_sink(Some(&other_region))],
            refused: true,
        },
        Row {
            case: "two sinks of which only the second is absent",
            elements: vec![
                data_stream_sink(Some(&held)),
                data_stream_sink(Some(&never_created)),
            ],
            refused: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let name = format!("sink-target-{index}");
        let (status, answered) = emulator
            .chime(
                "POST",
                CONFIGURATIONS,
                Some(json!({
                    "MediaInsightsPipelineConfigurationName": name,
                    "ResourceAccessRoleArn": ROLE_ARN,
                    "Elements": row.elements,
                })),
            )
            .await;

        if row.refused {
            assert_eq!(
                status, 404,
                "case {case:?}: expected the modelled 404, got {status} with {answered}"
            );
            assert_eq!(
                error_shape_of(&answered),
                NOT_FOUND,
                "case {case:?}: expected the modelled error shape, got {answered}"
            );
            assert_eq!(
                answered["Code"].as_str().unwrap_or_default(),
                NOT_FOUND_CODE,
                "case {case:?}: expected the modelled ErrorCode, got {answered}"
            );
            assert_eq!(
                answered["Message"].as_str().unwrap_or_default(),
                NOT_FOUND_MESSAGE,
                "case {case:?}: expected this service's not-found sentence, got {answered}"
            );

            // Nothing was stored, so reading the name back is the same 404 and the name is
            // still free: the create that names a HELD target under it is served.
            let (read_status, read) = emulator
                .chime("GET", &format!("{CONFIGURATIONS}/{name}"), None)
                .await;
            assert_eq!(
                read_status, 404,
                "case {case:?}: a refused create must store nothing, got {read_status} with {read}"
            );
            let (retry_status, retried) = emulator
                .chime(
                    "POST",
                    CONFIGURATIONS,
                    Some(json!({
                        "MediaInsightsPipelineConfigurationName": name,
                        "ResourceAccessRoleArn": ROLE_ARN,
                        "Elements": [data_stream_sink(Some(&held))],
                    })),
                )
                .await;
            assert_eq!(
                retry_status, 201,
                "case {case:?}: a refused create must leave the name free, got {retry_status} \
                 with {retried}"
            );
        } else {
            assert_eq!(
                status, 201,
                "case {case:?}: expected the modelled 201, got {status} with {answered}"
            );
            let (read_status, read) = emulator
                .chime("GET", &format!("{CONFIGURATIONS}/{name}"), None)
                .await;
            assert_eq!(
                read_status, 200,
                "case {case:?}: the created configuration must read back, got {read_status} \
                 with {read}"
            );
            assert_eq!(
                read["MediaInsightsPipelineConfiguration"]["Elements"],
                answered["MediaInsightsPipelineConfiguration"]["Elements"],
                "case {case:?}: the stored elements must be what the create reported: {read}"
            );
        }
    }
}

/// RULE (the same resolution when the stream goes away): a target accepted while the owning
/// service holds the stream is refused once that stream has been deleted, and the
/// configuration already stored under it is left alone.
#[tokio::test]
async fn a_deleted_stream_is_refused_at_the_next_create() {
    let emulator = Emulator::new();
    let target = emulator.active_stream("insights-transient").await;
    let elements = vec![data_stream_sink(Some(&target))];

    let (status, created) = emulator
        .chime(
            "POST",
            CONFIGURATIONS,
            Some(json!({
                "MediaInsightsPipelineConfigurationName": "sink-target-live",
                "ResourceAccessRoleArn": ROLE_ARN,
                "Elements": elements,
            })),
        )
        .await;
    assert_eq!(
        status, 201,
        "case \"while the stream is held\": expected 201, got {status} with {created}"
    );

    emulator.delete_stream_and_wait("insights-transient").await;

    let (status, refused) = emulator
        .chime(
            "POST",
            CONFIGURATIONS,
            Some(json!({
                "MediaInsightsPipelineConfigurationName": "sink-target-gone",
                "ResourceAccessRoleArn": ROLE_ARN,
                "Elements": elements,
            })),
        )
        .await;
    assert_eq!(
        status, 404,
        "case \"once the stream is deleted\": expected the modelled 404, got {status} with \
         {refused}"
    );
    assert_eq!(
        refused["Message"].as_str().unwrap_or_default(),
        NOT_FOUND_MESSAGE,
        "case \"once the stream is deleted\": expected this service's not-found sentence, got \
         {refused}"
    );

    // The configuration created while the stream was held is untouched by the refusal.
    let (read_status, read) = emulator
        .chime("GET", &format!("{CONFIGURATIONS}/sink-target-live"), None)
        .await;
    assert_eq!(
        read_status, 200,
        "the stored configuration must still read back, got {read_status} with {read}"
    );
    assert_eq!(
        read["MediaInsightsPipelineConfiguration"]["Elements"],
        created["MediaInsightsPipelineConfiguration"]["Elements"],
        "the stored configuration must be the one the create reported: {read}"
    );
}
