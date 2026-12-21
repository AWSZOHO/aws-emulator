// SPDX-License-Identifier: CC0-1.0

//! An inference router SENDS the invocation to its destination endpoint and answers what that
//! endpoint served.
//!
//! The rule under test: a routing target's destination names "the endpoint or inference component
//! that served the request" (`InvokeInferenceRouterOutput$InvokedRoutedResourceArn`), so an
//! invocation on that target is answered by the model DEPLOYED behind the destination, computed
//! from the payload the request carried — the same inference `InvokeEndpoint` answers for a
//! request addressed straight at that endpoint — with the destination's ARN in
//! `X-Amzn-SageMaker-Invoked-Routed-Resource-Arn` and the production variant that served it in
//! `X-Amzn-Invoked-Production-Variant`. A destination that cannot serve is reported as the
//! condition the model declares for it: `ModelError` (424) where its model returned an error
//! instead of an inference, `ModelNotReadyException` (429) where it is not ready. The
//! service-common `ServiceUnavailableException` (503) says the SERVICE is unavailable and is not
//! how a destination of this account is reported.
//!
//! Only a cross-service suite can ask this: the flow spans five services over ONE engine the way
//! `core/router/src/lib.rs` mounts them — IAM for the execution role, Amazon S3 for the model
//! data, the SageMaker control plane to deploy the endpoint and create the router, the inference
//! router's runtime to invoke it, and the SageMaker runtime to invoke the same endpoint directly.
//! The harness (the request builders, the role, the bucket and the poll-until-settled reading) is
//! the serving suite's ([`crate::sagemaker_endpoint_serves_a_trained_model`]) rather than a second
//! copy of it.
//!
//! The rows differ along what the rule generalises over: what the destination's model data holds
//! (the model's own inference code with the parameters it loads, the fitted parameters alone,
//! nothing at all), the payload and the media types it is offered and asked for in, and whether
//! the destination is a resource this account's state can speak for at all.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state::{
    model_archive, CSV_ANSWER_CONTENT_TYPE, JSON_MEDIA_TYPE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::sagemaker_endpoint_serves_a_trained_model::{
    control_ok, given_bucket, given_role, image, invoke, send, settled, Answer, ACCOUNT, BUCKET,
};
use crate::sagemaker_endpoint_serves_declared_model_data::given_bytes;

/// The variant every endpoint below hosts its one model on.
const VARIANT: &str = "AllTraffic";

/// The router every case invokes.
const ROUTER: &str = "front-door";

/// The factor the deployed parameters hold, which only a model LOADED from the destination's
/// model data knows — so an answer carrying it is an answer that endpoint computed.
const FACTOR: i64 = 7;

/// The handler script the destination endpoint's framework container runs out of its model
/// data's `code` directory: `model_fn` loads the parameters the model directory holds and
/// `transform_fn` scales the payload's own values by the factor only those parameters carry.
const SCALING_SCRIPT: &str = r#"
import json
import os


def model_fn(model_dir):
    with open(os.path.join(model_dir, "parameters.json")) as held:
        return json.load(held)


def transform_fn(model, input_data, content_type, accept):
    payload = json.loads(input_data.decode("utf-8"))
    scaled = [value * model["factor"] for value in payload["values"]]
    return json.dumps({"scaled": scaled}), "application/json"
"#;

/// The model data of the SCRIPTED destination: the handler script in its `code` directory and the
/// parameters it loads beside it, as the one gzip-compressed tar archive `ModelDataUrl` names.
fn scripted_archive() -> Vec<u8> {
    let files = vec![
        (
            "code/inference.py".to_string(),
            SCALING_SCRIPT.as_bytes().to_vec(),
        ),
        (
            "parameters.json".to_string(),
            json!({ "factor": FACTOR }).to_string().into_bytes(),
        ),
    ];
    model_archive(&files).expect("the model archive is built")
}

/// The model data of the PARAMETERS destination: the parameters a run of this emulator fitted,
/// which the service computes a prediction from record by record.
fn fitted_document() -> Vec<u8> {
    json!({ "model": { "intercept": 1.0, "weights": [2.0, 3.0], "epochs": 4 } })
        .to_string()
        .into_bytes()
}

/// The five services the flow spans, on ONE engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the emulator's concern, not any of these services'.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_sagemaker_sagemaker::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_sagemakerruntime_amazonsagemakerruntime::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_sagemakerinferencerouterruntime_sagemakerinferencerouterruntime::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// `POST /inference-routers/{router}/invocations`, the one route `InvokeInferenceRouter` is bound
/// to, naming the routing target in the header its member binds.
async fn invoke_router(
    router: &MultiServiceRouter,
    target: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Answer {
    let mut carried = vec![("x-amzn-sagemaker-routing-target-name", target)];
    carried.extend_from_slice(headers);
    send(
        router,
        "sagemaker",
        "POST",
        &format!("/inference-routers/{ROUTER}/invocations"),
        &carried,
        body.to_vec(),
    )
    .await
}

/// Deploy the model `name`, whose `PrimaryContainer` declares `declared`, behind the endpoint
/// `endpoint` under the execution role `role_arn`, and answer its ARN once it is `InService`.
async fn deployed_endpoint(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    role_arn: &str,
    declared: Value,
) -> String {
    let mut container = json!({ "Image": image() });
    for (member, value) in declared.as_object().expect("the row declares an object") {
        container[member.as_str()] = value.clone();
    }
    control_ok(
        router,
        "CreateModel",
        &json!({
            "ModelName": name,
            "PrimaryContainer": container,
            "ExecutionRoleArn": role_arn,
        }),
    )
    .await;
    let config = format!("{name}-config");
    let endpoint = format!("{name}-endpoint");
    control_ok(
        router,
        "CreateEndpointConfig",
        &json!({
            "EndpointConfigName": config,
            "ProductionVariants": [{
                "VariantName": VARIANT,
                "ModelName": name,
                "InstanceType": "ml.m5.large",
                "InitialInstanceCount": 1,
            }],
        }),
    )
    .await;
    control_ok(
        router,
        "CreateEndpoint",
        &json!({ "EndpointName": endpoint, "EndpointConfigName": config }),
    )
    .await;
    let described = settled(
        router,
        case,
        "DescribeEndpoint",
        &json!({ "EndpointName": endpoint }),
        "EndpointStatus",
        "InService",
    )
    .await;
    described
        .get("EndpointArn")
        .and_then(Value::as_str)
        .expect("a serving endpoint reports its ARN")
        .to_string()
}

/// The media types a JSON row offers and asks for.
fn json_headers() -> Vec<(&'static str, &'static str)> {
    vec![
        ("content-type", JSON_MEDIA_TYPE),
        ("accept", JSON_MEDIA_TYPE),
    ]
}

/// What one row's invocation must be answered with.
enum Expected {
    /// HTTP 200 carrying this body under this content type, served by [`VARIANT`].
    Served {
        body: String,
        content_type: &'static str,
    },
    /// The modelled 424: the destination's model returned no inference, and this is the sentence
    /// it reported.
    ModelError(String),
    /// The modelled 429: the destination is not ready to serve the model.
    NotReady(String),
}

/// One row of the destination table: a case label, the routing target the invocation names, the
/// payload and the headers it carries, the destination that must serve it, and what it must be
/// answered with.
struct Row {
    case: &'static str,
    target: &'static str,
    payload: &'static str,
    headers: Vec<(&'static str, &'static str)>,
    destination: String,
    expected: Expected,
}

/// THE RULE, end to end: the router sends the request to the destination the routing target lists
/// and answers with what the model deployed behind that destination computed for THIS payload.
#[tokio::test]
async fn a_router_answers_with_what_its_destination_endpoint_served() {
    let router = emulator();
    given_bucket(&router).await;
    let role_arn = given_role(&router).await;
    given_bytes(&router, "scripted", "router/scripted.tar.gz", scripted_archive()).await;
    given_bytes(&router, "parameters", "router/fitted.json", fitted_document()).await;

    // Three destinations of this account, each a deployed endpoint, and one that names an
    // endpoint in another Region — a destination this account's state cannot speak for.
    let scripted = deployed_endpoint(
        &router,
        "a destination whose model data holds the model's own inference code",
        "router-scripted",
        &role_arn,
        json!({ "ModelDataUrl": format!("s3://{BUCKET}/router/scripted.tar.gz") }),
    )
    .await;
    let parameters = deployed_endpoint(
        &router,
        "a destination whose model data holds the fitted parameters alone",
        "router-parameters",
        &role_arn,
        json!({
            "ModelDataSource": {
                "S3DataSource": {
                    "S3Uri": format!("s3://{BUCKET}/router/fitted.json"),
                    "S3DataType": "S3Object",
                    "CompressionType": "None",
                },
            },
        }),
    )
    .await;
    let artifactless = deployed_endpoint(
        &router,
        "a destination whose container declares no model data",
        "router-artifactless",
        &role_arn,
        json!({}),
    )
    .await;
    let elsewhere = format!("arn:aws:sagemaker:eu-west-1:{ACCOUNT}:endpoint/other-region");

    control_ok(
        &router,
        "CreateInferenceRouter",
        &json!({
            "InferenceRouterName": ROUTER,
            "RoutingTargets": [
                { "Name": "scripted", "Destinations": [{ "ResourceArn": scripted.clone() }] },
                { "Name": "parameters", "Destinations": [{ "ResourceArn": parameters.clone() }] },
                {
                    "Name": "artifactless",
                    "Destinations": [{ "ResourceArn": artifactless.clone() }],
                },
                { "Name": "elsewhere", "Destinations": [{ "ResourceArn": elsewhere.clone() }] },
            ],
        }),
    )
    .await;

    let rows: Vec<Row> = vec![
        Row {
            case: "the model's own code, scaling three values",
            target: "scripted",
            payload: r#"{"values": [1, 2, 5]}"#,
            headers: json_headers(),
            destination: scripted.clone(),
            expected: Expected::Served {
                // The script's own rendering, as `json.dumps` writes it.
                body: r#"{"scaled": [7, 14, 35]}"#.to_string(),
                content_type: JSON_MEDIA_TYPE,
            },
        },
        Row {
            // The same destination and a DIFFERENT payload: the answer is computed from this
            // request rather than replayed from the one before it.
            case: "the model's own code, scaling one other value",
            target: "scripted",
            payload: r#"{"values": [3]}"#,
            headers: json_headers(),
            destination: scripted.clone(),
            expected: Expected::Served {
                body: r#"{"scaled": [21]}"#.to_string(),
                content_type: JSON_MEDIA_TYPE,
            },
        },
        Row {
            case: "the fitted parameters, scoring one CSV record",
            target: "parameters",
            payload: "2,3",
            headers: vec![("content-type", "text/csv")],
            destination: parameters.clone(),
            expected: Expected::Served {
                // 1 + 2*2 + 3*3, the score the deployed parameters imply for the record.
                body: "14".to_string(),
                content_type: CSV_ANSWER_CONTENT_TYPE,
            },
        },
        Row {
            case: "a destination whose container declares no model data",
            target: "artifactless",
            payload: r#"{"values": [1]}"#,
            headers: json_headers(),
            destination: artifactless.clone(),
            expected: Expected::ModelError(
                "Model router-artifactless carries no ModelDataUrl, so there are no model \
                 artifacts to compute an inference from."
                    .to_string(),
            ),
        },
        Row {
            case: "a destination in another Region, which nothing here can check",
            target: "elsewhere",
            payload: r#"{"values": [1]}"#,
            headers: json_headers(),
            destination: elsewhere.clone(),
            expected: Expected::NotReady(format!(
                "Destination {elsewhere} isn't ready to serve the model. Retry the request later."
            )),
        },
    ];

    for row in rows {
        let Row {
            case,
            target,
            payload,
            headers,
            destination,
            expected,
        } = row;
        let answered = invoke_router(&router, target, &headers, payload.as_bytes()).await;
        match expected {
            Expected::Served { body, content_type } => {
                assert_eq!(
                    (answered.status, answered.text()),
                    (200, body),
                    "case {case:?}: the router must answer what the destination computed, got {} \
                     with {}",
                    answered.status,
                    answered.text()
                );
                assert_eq!(
                    (
                        answered.header("content-type"),
                        answered.header("x-amzn-sagemaker-invoked-routed-resource-arn"),
                        answered.header("x-amzn-invoked-production-variant"),
                        answered.header("x-amzn-sagemaker-invoked-routing-reason"),
                    ),
                    (
                        content_type.to_string(),
                        destination.clone(),
                        VARIANT.to_string(),
                        "local-preferred".to_string(),
                    ),
                    "case {case:?}: the answer must report the destination that served it, its \
                     variant and the reason it was chosen, got {:?}",
                    answered.headers
                );
            }
            Expected::ModelError(message) => {
                assert_eq!(
                    (answered.status, answered.error_code(), answered.message()),
                    (424, "ModelError".to_string(), message),
                    "case {case:?}: a destination whose model answered no inference is the \
                     modelled 424, got {} with {}",
                    answered.status,
                    answered.text()
                );
            }
            Expected::NotReady(message) => {
                assert_eq!(
                    (answered.status, answered.error_code(), answered.message()),
                    (429, "ModelNotReadyException".to_string(), message),
                    "case {case:?}: a destination that cannot take the request is the modelled \
                     429, got {} with {}",
                    answered.status,
                    answered.text()
                );
            }
        }
        assert_ne!(
            answered.error_code(),
            "ServiceUnavailableException",
            "case {case:?}: a destination of this account is never reported as the service being \
             unavailable, got {} with {}",
            answered.status,
            answered.text()
        );
    }
}

/// RULE: the router and the endpoint's own data plane serve from the SAME deployment, so the
/// answer a request gets through the router is the answer that request gets addressed straight at
/// the destination — the router adds the attribution headers and changes nothing else.
#[tokio::test]
async fn the_router_and_the_endpoint_answer_one_payload_the_same_way() {
    let router = emulator();
    given_bucket(&router).await;
    let role_arn = given_role(&router).await;
    given_bytes(&router, "same answer", "same/scripted.tar.gz", scripted_archive()).await;
    let destination = deployed_endpoint(
        &router,
        "the same deployment through both data planes",
        "same-answer",
        &role_arn,
        json!({ "ModelDataUrl": format!("s3://{BUCKET}/same/scripted.tar.gz") }),
    )
    .await;
    control_ok(
        &router,
        "CreateInferenceRouter",
        &json!({
            "InferenceRouterName": ROUTER,
            "RoutingTargets": [
                { "Name": "scorer", "Destinations": [{ "ResourceArn": destination.clone() }] },
            ],
        }),
    )
    .await;

    // Two payloads, so the equality is of the COMPUTATION rather than of one recorded answer.
    for payload in [r#"{"values": [2, 4]}"#, r#"{"values": [10]}"#] {
        let through_router = invoke_router(&router, "scorer", &json_headers(), payload.as_bytes())
            .await;
        let direct = invoke(
            &router,
            "same-answer-endpoint",
            &json_headers(),
            payload.as_bytes(),
        )
        .await;
        assert_eq!(
            (through_router.status, through_router.text()),
            (direct.status, direct.text()),
            "case {payload:?}: both data planes serve the same deployment, so both answer the \
             same body"
        );
        assert_eq!(
            through_router.header("x-amzn-invoked-production-variant"),
            direct.header("x-amzn-invoked-production-variant"),
            "case {payload:?}: both attribute the inference to the variant that served it"
        );
        assert_eq!(
            through_router.header("x-amzn-sagemaker-invoked-routed-resource-arn"),
            destination,
            "case {payload:?}: only the router names the destination it routed to, got {:?}",
            through_router.headers
        );
    }
}
