// SPDX-License-Identifier: CC0-1.0

//! An endpoint STREAMS the inference the model deployed behind it computed:
//! `InvokeEndpointWithResponseStream` on an `InService` endpoint answers HTTP 200 whose body
//! is an `application/vnd.amazon.eventstream` frame sequence carrying that model's bytes.
//!
//! The rules under test:
//!
//! * RULE ONE — a streamed invocation the endpoint serves is answered 200 with
//!   `Content-Type: application/vnd.amazon.eventstream`, a `PayloadPart` event frame whose
//!   payload is the inference the deployed model computed (under the content type that model
//!   rendered it in), the response header `X-Amzn-SageMaker-Content-Type` carrying that same
//!   content type, and `x-Amzn-Invoked-Production-Variant` naming the variant that served the
//!   request.
//! * RULE TWO — the two real-time routes deliver the SAME inference: what one `PayloadPart`
//!   frame of the streamed answer carries is byte for byte what `InvokeEndpoint` answers in
//!   its one body for the same endpoint and the same payload, whatever media type the model
//!   rendered it in. The streaming route differs only in the DELIVERY.
//! * RULE THREE — `x-Amzn-Invoked-Production-Variant` names the variant the request ROUTED
//!   to, so a request selecting a variant with `X-Amzn-SageMaker-Target-Variant` is attributed
//!   to that variant and one selecting none to the first variant the endpoint configuration
//!   listed.
//! * RULE FOUR — the modelled 424 `ModelError` is RESERVED for an invocation the model did
//!   not serve: a variant whose model names no artifact is answered with it, with no
//!   event-stream body and no invoked-variant header, because nothing computed a
//!   `PayloadPart`.
//!
//! Only a cross-service suite can ask this: the flow spans the SageMaker control plane (which
//! owns the model, the endpoint configuration and the endpoint), Amazon S3 (which holds the
//! deployed model artifact) and the SageMaker runtime data plane (which invokes it), over ONE
//! engine exactly as `core/router/src/lib.rs` mounts them.
//!
//! The harness (the emulator, the request builders and the deployment) is the one
//! [`crate::sagemaker_endpoint_serves_a_trained_model`] stands its own flow up with, and the
//! event-stream body is read with this test binary's one frame reader
//! ([`crate::event_stream_frames`]).
//!
//! The rows differ along what RULE ONE generalises over: what the deployed artifact carries
//! (a model's fitted PARAMETERS, and a model's own inference CODE, which is the other kind of
//! artifact a deployment is served from), the form of the payload (comma-separated records, a
//! JSON list of records, a JSON document of its own), how many records one invocation carries,
//! and the media type the payload is offered under.

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state::CSV_ANSWER_CONTENT_TYPE;
use smithy_server_runtime::MultiServiceRouter;

use crate::event_stream_frames::frames;
use crate::sagemaker_endpoint_serves_a_trained_model::{
    control_ok, deploy, emulator, given_bucket, image, invoke, send, settled, Answer, ACCOUNT,
    BUCKET, ROLE,
};

/// The media type an event-stream body carries, in both directions.
const EVENT_STREAM_MEDIA_TYPE: &str = "application/vnd.amazon.eventstream";

/// The `ResponseStream` union member one part of the model's answer travels as
/// (`smithy_query(query="shape", shape="ResponseStream")` of the SageMaker Runtime model).
const PAYLOAD_PART_EVENT: &str = "PayloadPart";

/// The content type a JSON answer carries.
const JSON_MEDIA_TYPE: &str = "application/json";

/// The media type an invocation asks its answer in, as EACH route's model binds it: the
/// buffered route reads `Accept` and the streaming route `X-Amzn-SageMaker-Accept`
/// (`smithy_query(query="operation", operation="InvokeEndpoint")` and
/// `operation="InvokeEndpointWithResponseStream"`), so a row asking for one media type carries
/// both headers and each route reads the one its own model declares.
fn asking_for(media_type: &'static str) -> Vec<(&'static str, &'static str)> {
    vec![
        ("accept", media_type),
        ("x-amzn-sagemaker-accept", media_type),
    ]
}

/// One row's request headers: the media type the payload is OFFERED under, when it names one,
/// and the media type the answer is asked in ([`asking_for`]).
fn offering(
    content_type: Option<&'static str>,
    accept: &'static str,
) -> Vec<(&'static str, &'static str)> {
    let mut headers = match content_type {
        Some(content_type) => vec![("content-type", content_type)],
        None => Vec::new(),
    };
    headers.extend(asking_for(accept));
    headers
}

/// A model's fitted PARAMETERS as the artifact of a run of this emulator holds them: the
/// linear model `{intercept, weights}` document a training job writes into its `model.tar.gz`,
/// so what the endpoint answers is `intercept + sum(weight * feature)` per record.
fn parameters_document(intercept: f64, weights: &[f64]) -> Vec<u8> {
    json!({ "model": { "intercept": intercept, "weights": weights, "epochs": 1 } })
        .to_string()
        .into_bytes()
}

/// A model's own INFERENCE CODE as the artifact of a framework deployment holds it: the
/// handler script in the artifact's `code` directory, whose functions the container calls for
/// every request it serves. This one answers the document it was handed, which is what a model
/// deployed to echo its payload does.
const ECHO_SCRIPT: &str = r#"
import json


def input_fn(body, content_type):
    return json.loads(body.decode("utf-8"))


def predict_fn(data, model):
    return {"features": data.get("features"), "label": data.get("label")}


def output_fn(prediction, accept):
    return json.dumps(prediction), "application/json"
"#;

/// Hold `entries` in Amazon S3 as one `model.tar.gz` under `key`, and answer the `s3://` URI a
/// container names it by.
///
/// The archive is built by the control plane's own writer
/// (`sagemaker::state::model_archive`), so the artifact a case deploys is laid out exactly as
/// a training run of this emulator lays one out.
async fn given_artifact(
    router: &MultiServiceRouter,
    case: &str,
    key: &str,
    entries: &[(String, Vec<u8>)],
) -> String {
    let archive = service_com_amazonaws_sagemaker_sagemaker::state::model_archive(entries)
        .unwrap_or_else(|error| panic!("case {case:?}: the model archive must be built: {error}"));
    let answer = send(
        router,
        "s3",
        "PUT",
        &format!("/{BUCKET}/{key}"),
        &[],
        archive,
    )
    .await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: the model artifact must be held, got {} {}",
        answer.status,
        answer.text()
    );
    format!("s3://{BUCKET}/{key}")
}

/// Deploy the model `name`, carrying `artifact`, behind `endpoint` on EVERY variant `variants`
/// names, and answer once the endpoint is `InService`.
///
/// The shared harness's own `deploy` hosts a model on ONE variant, which is all its flow needs;
/// an endpoint hosting SEVERAL variants of one model is what makes the attribution of an
/// invocation observable, so this builds the endpoint configuration that does.
async fn deploy_variants(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    endpoint: &str,
    variants: &[&str],
    artifact: &str,
) {
    control_ok(
        router,
        "CreateModel",
        &json!({
            "ModelName": name,
            "PrimaryContainer": { "Image": image(), "ModelDataUrl": artifact },
            "ExecutionRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/{ROLE}"),
        }),
    )
    .await;
    let config = format!("{name}-config");
    control_ok(
        router,
        "CreateEndpointConfig",
        &json!({
            "EndpointConfigName": config,
            "ProductionVariants": variants
                .iter()
                .map(|variant| json!({
                    "VariantName": variant,
                    "ModelName": name,
                    "InstanceType": "ml.m5.large",
                    "InitialInstanceCount": 1,
                }))
                .collect::<Vec<Value>>(),
        }),
    )
    .await;
    control_ok(
        router,
        "CreateEndpoint",
        &json!({ "EndpointName": endpoint, "EndpointConfigName": config }),
    )
    .await;
    settled(
        router,
        case,
        "DescribeEndpoint",
        &json!({ "EndpointName": endpoint }),
        "EndpointStatus",
        "InService",
    )
    .await;
}

/// `POST /endpoints/{endpoint}/invocations-response-stream`, the one route
/// `InvokeEndpointWithResponseStream` is bound to.
async fn invoke_stream(
    router: &MultiServiceRouter,
    endpoint: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Answer {
    send(
        router,
        "sagemaker",
        "POST",
        &format!("/endpoints/{endpoint}/invocations-response-stream"),
        headers,
        body.to_vec(),
    )
    .await
}

/// One row of the streamed-invocation table.
struct Row {
    case: &'static str,
    /// What the deployed artifact carries: the entries of its `model.tar.gz`.
    artifact: Vec<(String, Vec<u8>)>,
    /// The request headers the invocation carries.
    headers: Vec<(&'static str, &'static str)>,
    /// The payload the endpoint is asked about.
    payload: Vec<u8>,
    /// The document the model's answer must carry, as the model computes it from that payload.
    answered: Value,
}

/// The rows of RULE ONE: each deploys its own endpoint, so one row's artifact cannot answer
/// another's.
fn rows() -> Vec<Row> {
    let parameters = |intercept: f64, weights: &[f64]| {
        vec![(
            "model.json".to_string(),
            parameters_document(intercept, weights),
        )]
    };
    let script = || {
        vec![(
            "code/inference.py".to_string(),
            ECHO_SCRIPT.as_bytes().to_vec(),
        )]
    };
    vec![
        Row {
            case: "one comma-separated record, parameters",
            artifact: parameters(0.5, &[1.0, 2.0, 3.0]),
            headers: offering(Some("text/csv"), JSON_MEDIA_TYPE),
            payload: b"1,2,3".to_vec(),
            // 0.5 + 1*1 + 2*2 + 3*3 = 14.5
            answered: json!({ "predictions": [{ "score": 14.5 }] }),
        },
        Row {
            case: "three comma-separated records, parameters",
            artifact: parameters(0.0, &[1.0, 1.0]),
            headers: offering(Some("text/csv"), JSON_MEDIA_TYPE),
            payload: b"1,2\n3,4\n5,6".to_vec(),
            answered: json!({
                "predictions": [{ "score": 3.0 }, { "score": 7.0 }, { "score": 11.0 }],
            }),
        },
        Row {
            case: "a JSON instances list, parameters",
            artifact: parameters(1.0, &[2.0]),
            headers: offering(Some(JSON_MEDIA_TYPE), JSON_MEDIA_TYPE),
            payload: br#"{"instances":[[2.0],[4.0]]}"#.to_vec(),
            answered: json!({ "predictions": [{ "score": 5.0 }, { "score": 9.0 }] }),
        },
        Row {
            case: "a payload offered under no content type, parameters",
            artifact: parameters(-1.0, &[1.0]),
            headers: offering(None, JSON_MEDIA_TYPE),
            payload: b"7".to_vec(),
            answered: json!({ "predictions": [{ "score": 6.0 }] }),
        },
        Row {
            case: "a document the model's own inference code answers",
            artifact: script(),
            headers: offering(Some(JSON_MEDIA_TYPE), JSON_MEDIA_TYPE),
            payload: br#"{"features":[4.0,5.0],"label":"up","extra":1}"#.to_vec(),
            answered: json!({ "features": [4.0, 5.0], "label": "up" }),
        },
    ]
}

/// RULE ONE and RULE TWO: a streamed invocation the endpoint serves is answered 200 with an
/// event-stream body whose `PayloadPart` frame carries the inference the deployed model
/// computed, the content type it rendered it in, and the variant that served the request — and
/// that frame's bytes are what the buffered route answers for the same payload.
#[tokio::test]
async fn a_served_streamed_invocation_frames_the_inference_the_model_computed() {
    let router = emulator();
    given_bucket(&router).await;
    let variant = "streaming";

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let name = format!("streamed-{index}");
        let endpoint = format!("{name}-endpoint");
        let artifact = given_artifact(
            &router,
            case,
            &format!("{name}/model.tar.gz"),
            &row.artifact,
        )
        .await;
        deploy(&router, case, &name, &endpoint, variant, Some(&artifact)).await;

        let streamed = invoke_stream(&router, &endpoint, &row.headers, &row.payload).await;
        assert_eq!(
            streamed.status,
            200,
            "case {case:?}: expected HTTP 200 from the streamed route, got {} / {}",
            streamed.status,
            streamed.text()
        );
        assert_eq!(
            streamed.header("content-type"),
            EVENT_STREAM_MEDIA_TYPE,
            "case {case:?}: the body must be an event stream, got {:?}",
            streamed.header("content-type")
        );
        assert_eq!(
            streamed.header("x-amzn-invoked-production-variant"),
            variant,
            "case {case:?}: the answer must name the variant that served it, got {:?}",
            streamed.header("x-amzn-invoked-production-variant")
        );
        assert_eq!(
            streamed.header("x-amzn-sagemaker-content-type"),
            JSON_MEDIA_TYPE,
            "case {case:?}: the answer must carry the content type the model rendered, got {:?}",
            streamed.header("x-amzn-sagemaker-content-type")
        );

        let framed = frames(case, &streamed.body);
        assert_eq!(
            framed.len(),
            1,
            "case {case:?}: expected one PayloadPart frame, got {framed:?}"
        );
        let frame = &framed[0];
        assert_eq!(
            (frame.message_type.as_str(), frame.event_type.as_str()),
            ("event", PAYLOAD_PART_EVENT),
            "case {case:?}: expected a PayloadPart event frame, got {frame:?}"
        );
        assert_eq!(
            frame.payload_content_type, JSON_MEDIA_TYPE,
            "case {case:?}: the frame's payload carries the content type the model rendered, \
             got {:?}",
            frame.payload_content_type
        );
        assert_eq!(
            frame.payload, row.answered,
            "case {case:?}: expected the frame to carry {}, got {}",
            row.answered, frame.payload
        );

        // RULE TWO: the same endpoint and the same payload through the buffered route.
        let buffered = invoke(&router, &endpoint, &row.headers, &row.payload).await;
        assert_eq!(
            buffered.status,
            200,
            "case {case:?}: expected HTTP 200 from the buffered route, got {} / {}",
            buffered.status,
            buffered.text()
        );
        assert_eq!(
            buffered.json(),
            frame.payload,
            "case {case:?}: both routes must deliver the same inference, got {} buffered and {} \
             streamed",
            buffered.json(),
            frame.payload
        );
    }
}

/// RULE TWO over an answer that is NOT JSON: a model asked for no particular media type
/// renders a `text/csv` answer, and the stream carries those bytes under that content type —
/// the same bytes the buffered route answers.
#[tokio::test]
async fn the_stream_carries_the_answer_in_the_media_type_the_model_rendered() {
    let case = "a text/csv answer";
    let router = emulator();
    given_bucket(&router).await;
    let artifact = given_artifact(
        &router,
        case,
        "csv-answer/model.tar.gz",
        &[(
            "model.json".to_string(),
            parameters_document(0.25, &[1.0, 1.0]),
        )],
    )
    .await;
    deploy(
        &router,
        case,
        "csv-answer",
        "csv-answer-endpoint",
        "AllTraffic",
        Some(&artifact),
    )
    .await;

    let payload = b"1,2\n3,4";
    let headers = [("content-type", "text/csv")];
    let buffered = invoke(&router, "csv-answer-endpoint", &headers, payload).await;
    assert_eq!(
        buffered.status,
        200,
        "case {case:?}: expected HTTP 200 from the buffered route, got {} / {}",
        buffered.status,
        buffered.text()
    );
    assert_eq!(
        buffered.header("content-type"),
        CSV_ANSWER_CONTENT_TYPE,
        "case {case:?}: the buffered answer is rendered as {CSV_ANSWER_CONTENT_TYPE}, got {:?}",
        buffered.header("content-type")
    );

    let streamed = invoke_stream(&router, "csv-answer-endpoint", &headers, payload).await;
    assert_eq!(
        streamed.status,
        200,
        "case {case:?}: expected HTTP 200 from the streamed route, got {} / {}",
        streamed.status,
        streamed.text()
    );
    assert_eq!(
        streamed.header("content-type"),
        EVENT_STREAM_MEDIA_TYPE,
        "case {case:?}: the body must be an event stream, got {:?}",
        streamed.header("content-type")
    );
    assert_eq!(
        streamed.header("x-amzn-sagemaker-content-type"),
        CSV_ANSWER_CONTENT_TYPE,
        "case {case:?}: the answer must carry the content type the model rendered, got {:?}",
        streamed.header("x-amzn-sagemaker-content-type")
    );
    // The frame payload is not JSON, so what is asserted is that the stream carries exactly the
    // bytes the buffered route answers, inside its framing.
    assert!(
        streamed
            .body
            .windows(buffered.body.len())
            .any(|window| window == buffered.body.as_slice()),
        "case {case:?}: the stream must carry the model's own bytes {:?}, got {:?}",
        buffered.text(),
        streamed.text()
    );
}

/// RULE THREE: the invoked-variant header names the variant the request routed to — the one
/// `TargetVariant` selected, and otherwise the first the endpoint configuration listed.
#[tokio::test]
async fn the_streamed_answer_names_the_variant_the_request_routed_to() {
    let case = "two hosted variants";
    let router = emulator();
    given_bucket(&router).await;
    let artifact = given_artifact(
        &router,
        case,
        "two-variants/model.tar.gz",
        &[(
            "model.json".to_string(),
            parameters_document(0.0, &[1.0, 1.0]),
        )],
    )
    .await;
    // One model, hosted on two variants of one endpoint, so the only thing that decides the
    // attribution is which variant the request routed to.
    deploy_variants(
        &router,
        case,
        "two-variants",
        "two-variants-endpoint",
        &["first", "second"],
        &artifact,
    )
    .await;

    // Rows differ along whether the request selects a variant, and which.
    let cases = [
        ("no target variant", None, "first"),
        ("the first variant", Some("first"), "first"),
        ("the second variant", Some("second"), "second"),
    ];
    for (case, target, expected) in cases {
        let mut headers = vec![("content-type", "text/csv")];
        headers.extend(asking_for(JSON_MEDIA_TYPE));
        if let Some(target) = target {
            headers.push(("x-amzn-sagemaker-target-variant", target));
        }
        let streamed = invoke_stream(&router, "two-variants-endpoint", &headers, b"1,2").await;
        assert_eq!(
            streamed.status,
            200,
            "case {case:?}: expected HTTP 200, got {} / {}",
            streamed.status,
            streamed.text()
        );
        assert_eq!(
            streamed.header("x-amzn-invoked-production-variant"),
            expected,
            "case {case:?}: expected the answer to name {expected}, got {:?}",
            streamed.header("x-amzn-invoked-production-variant")
        );
    }
}

/// RULE FOUR: the modelled 424 `ModelError` is reserved for an invocation the model did not
/// serve — a variant whose model names no artifact has nothing to compute from, so the answer
/// carries no event stream and no invoked-variant header.
#[tokio::test]
async fn an_endpoint_with_no_artifact_to_compute_from_streams_nothing() {
    let case = "no model artifact";
    let router = emulator();
    deploy(
        &router,
        case,
        "unserved",
        "unserved-endpoint",
        "AllTraffic",
        None,
    )
    .await;

    let streamed = invoke_stream(
        &router,
        "unserved-endpoint",
        &[("content-type", "text/csv")],
        b"1,2,3",
    )
    .await;
    assert_eq!(
        streamed.status,
        424,
        "case {case:?}: expected the modelled ModelError (HTTP 424), got {} / {}",
        streamed.status,
        streamed.text()
    );
    assert_eq!(
        streamed.error_code(),
        "ModelError",
        "case {case:?}: expected ModelError, got {:?}",
        streamed.error_code()
    );
    assert_ne!(
        streamed.header("content-type"),
        EVENT_STREAM_MEDIA_TYPE,
        "case {case:?}: no event stream may be framed for an inference that never ran"
    );
    assert_eq!(
        streamed.header("x-amzn-invoked-production-variant"),
        "",
        "case {case:?}: no variant served the request, so none may be named, got {:?}",
        streamed.header("x-amzn-invoked-production-variant")
    );
}
