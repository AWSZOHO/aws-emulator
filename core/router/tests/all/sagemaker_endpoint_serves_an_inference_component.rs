// SPDX-License-Identifier: CC0-1.0

//! An endpoint serves the model an INFERENCE COMPONENT deploys on it.
//!
//! RULE: an invocation that carries `X-Amzn-SageMaker-Inference-Component` is served from the
//! model THAT COMPONENT's own specification deploys — the model it names, or the artifact its own
//! container names — and is answered HTTP 200 with the inference that model computes for the
//! payload, the content type those bytes carry, and `x-Amzn-Invoked-Production-Variant` naming
//! the production variant the component is hosted on. An endpoint that deploys its models as
//! inference components lists production variants carrying no `ModelName` at all, so nothing but
//! the component decides which model answers. A component the endpoint does not host is refused
//! with the modelled `ValidationError` (HTTP 400); the modelled 424 `ModelError` answers only an
//! invocation the model did not serve.
//!
//! That holds whatever the component's artifact carries: an artifact holding the model's own
//! INFERENCE CODE is served by RUNNING it, so the answer is the bytes that code returned under the
//! content type the CONTAINER set — the type the handler named, and otherwise the one the
//! container's own HTTP layer gives a response it was handed none for.
//!
//! Only a cross-service suite can ask this: the flow spans the services `core/router/src/lib.rs`
//! mounts on ONE engine — Amazon S3 for the deployed artifact, the SageMaker control plane to
//! deploy the endpoint and the component, and the SageMaker runtime to invoke. The emulator, the
//! request builders and the poll-until-settled reading are the serving suite's
//! ([`crate::sagemaker_endpoint_serves_a_trained_model`]) rather than a second copy of them.
//!
//! The rows differ along what the rule generalises over: how the component deploys its model (by
//! `ModelName`, or by its own `Container`'s `ArtifactUrl`), how many variants the endpoint lists
//! and whether the component names the one it is placed on, the model's own width and
//! parameters, how many records the payload carries, the media type the answer is asked for, and
//! what the artifact carries (the model's parameters, or its own inference code).

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state::{
    model_archive, CONTAINER_DEFAULT_ANSWER_CONTENT_TYPE, CSV_ANSWER_CONTENT_TYPE, JSON_MEDIA_TYPE,
};
use smithy_server_runtime::MultiServiceRouter;

// The artifact's own form, the reading of what its parameters imply and the tolerance between the
// two are the serving suites' ([`crate::sagemaker_endpoint_answer_declares_variant_and_content_type`]),
// parameterised by the coefficients and bias each row deploys rather than copied here.
use crate::sagemaker_endpoint_answer_declares_variant_and_content_type::{
    booster_document as artifact_document, linear_prediction as expected_prediction, payload,
    PREDICTION_TOLERANCE,
};
use crate::sagemaker_endpoint_serves_declared_model_data::given_bytes;
use crate::sagemaker_endpoint_serves_a_trained_model::{
    control, control_ok, given_bucket, given_object, image, invoke, predictions, settled, BUCKET,
};

/// How a component's specification deploys the model it serves.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Deploys {
    /// `InferenceComponentSpecification$ModelName`: a model this account already holds.
    NamedModel,
    /// `InferenceComponentSpecification$Container`, whose `ArtifactUrl` is "the Amazon S3 path
    /// where the model artifacts … are stored".
    OwnContainer,
}

/// One row: the deployment the component makes and what the invocation must be answered.
struct Row {
    case: &'static str,
    /// The variant names the endpoint configuration lists, in that order. None of them carries a
    /// `ModelName`: the models of such an endpoint are deployed as inference components.
    variants: Vec<&'static str>,
    /// `CreateInferenceComponent$VariantName`, when the create names the variant the component is
    /// placed on.
    placed_on: Option<&'static str>,
    deploys: Deploys,
    /// The model the component deploys: one coefficient per feature column, and its bias.
    coefficients: Vec<f64>,
    bias: f64,
    /// The request's `Accept`, when it asks for a media type.
    accept: Option<&'static str>,
    /// The records the payload carries.
    records: Vec<Vec<f64>>,
    /// The variant the answer must name.
    invoked: &'static str,
    /// The content type the answer must be served under.
    content_type: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one variant, the component names the model, no Accept",
            variants: vec!["AllTraffic"],
            placed_on: None,
            deploys: Deploys::NamedModel,
            coefficients: vec![2.0, -1.5, 0.25],
            bias: 4.0,
            accept: None,
            records: vec![vec![1.0, 2.0, 3.0]],
            invoked: "AllTraffic",
            content_type: CSV_ANSWER_CONTENT_TYPE,
        },
        Row {
            case: "the component carries its own container, application/json asked for",
            variants: vec!["hosting"],
            placed_on: Some("hosting"),
            deploys: Deploys::OwnContainer,
            coefficients: vec![1.0, 1.0, 1.0],
            bias: 0.0,
            accept: Some("application/json"),
            records: vec![vec![2.0, 5.0, 11.0], vec![-1.0, 0.0, 1.0]],
            invoked: "hosting",
            content_type: JSON_MEDIA_TYPE,
        },
        Row {
            case: "several variants, the component placed on the second",
            variants: vec!["blue", "green"],
            placed_on: Some("green"),
            deploys: Deploys::NamedModel,
            coefficients: vec![0.5, 0.0, -2.0],
            bias: -1.0,
            accept: Some("text/csv"),
            records: vec![vec![10.0, 20.0, 30.0], vec![0.0, 0.0, 0.0], vec![1.5, 2.5, 3.5]],
            invoked: "green",
            content_type: CSV_ANSWER_CONTENT_TYPE,
        },
        Row {
            case: "several variants, the component names none, so the endpoint's first serves",
            variants: vec!["first-shard-1", "second-shard-2"],
            placed_on: None,
            deploys: Deploys::NamedModel,
            coefficients: vec![3.0, 0.25],
            bias: 0.5,
            accept: None,
            records: vec![vec![4.0, 8.0]],
            invoked: "first-shard-1",
            content_type: CSV_ANSWER_CONTENT_TYPE,
        },
        Row {
            case: "its own container, a model of four feature columns",
            variants: vec!["wide"],
            placed_on: Some("wide"),
            deploys: Deploys::OwnContainer,
            coefficients: vec![1.25, -0.75, 2.0, 0.1],
            bias: 7.0,
            accept: Some("application/json"),
            records: vec![vec![1.0, 2.0, 3.0, 4.0], vec![0.5, 0.5, 0.5, 0.5]],
            invoked: "wide",
            content_type: JSON_MEDIA_TYPE,
        },
    ]
}

/// The `X-Amzn-SageMaker-Inference-Component` header, which is how a request names the component
/// to invoke.
const COMPONENT_HEADER: &str = "x-amzn-sagemaker-inference-component";

/// One `InferenceComponentSpecification`, with the compute requirement whose
/// `MinMemoryRequiredInMb` member the shape makes required.
fn specification(deploys: Deploys, model: &str, artifact: &str) -> Value {
    let mut specification = json!({
        "InstanceType": "ml.m5.large",
        "ComputeResourceRequirements": {
            "MinMemoryRequiredInMb": 1024,
            "NumberOfCpuCoresRequired": 1.0,
        },
    });
    match deploys {
        Deploys::NamedModel => specification["ModelName"] = json!(model),
        Deploys::OwnContainer => {
            specification["Container"] = json!({
                "Image": image(),
                "ArtifactUrl": artifact,
            });
        }
    }
    specification
}

/// Deploy an endpoint whose configuration lists `variants` with NO model behind any of them —
/// the shape of an endpoint whose models are deployed as inference components — and answer once
/// it reports `InService`.
async fn component_endpoint(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    endpoint: &str,
    variants: &[&str],
) {
    let production: Vec<Value> = variants
        .iter()
        .map(|variant| {
            json!({
                "VariantName": variant,
                "InstanceType": "ml.m5.large",
                "InitialInstanceCount": 1,
            })
        })
        .collect();
    let config = format!("{name}-config");
    control_ok(
        router,
        "CreateEndpointConfig",
        &json!({ "EndpointConfigName": config, "ProductionVariants": production }),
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

/// Place the component `component` on `endpoint`, deploying the model at `artifact` the way
/// `deploys` says, and answer once the component reports `InService`.
async fn placed_component(
    router: &MultiServiceRouter,
    case: &str,
    endpoint: &str,
    component: &str,
    deploys: Deploys,
    artifact: &str,
    placed_on: Option<&str>,
) {
    let model = format!("{component}-model");
    if deploys == Deploys::NamedModel {
        control_ok(
            router,
            "CreateModel",
            &json!({
                "ModelName": model,
                "PrimaryContainer": { "Image": image(), "ModelDataUrl": artifact },
            }),
        )
        .await;
    }
    let mut create = json!({
        "InferenceComponentName": component,
        "EndpointName": endpoint,
        "Specification": specification(deploys, &model, artifact),
        "RuntimeConfig": { "CopyCount": 1 },
    });
    if let Some(variant) = placed_on {
        create["VariantName"] = json!(variant);
    }
    control_ok(router, "CreateInferenceComponent", &create).await;
    settled(
        router,
        case,
        "DescribeInferenceComponent",
        &json!({ "InferenceComponentName": component }),
        "InferenceComponentStatus",
        "InService",
    )
    .await;
}

/// The rule: an invocation naming an inference component is served from the model that component
/// deploys, and names the variant it is hosted on.
#[tokio::test]
async fn an_invocation_naming_a_component_is_served_from_the_model_it_deploys() {
    let router = emulator_with_bucket().await;

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let endpoint = format!("component-endpoint-{index}");
        let component = format!("component-{index}");
        let key = format!("artifacts/component-{index}.json");
        given_object(
            &router,
            &key,
            &artifact_document(&row.coefficients, row.bias),
        )
        .await;
        let artifact = format!("s3://{BUCKET}/{key}");

        component_endpoint(
            &router,
            case,
            &format!("component-{index}"),
            &endpoint,
            &row.variants,
        )
        .await;
        placed_component(
            &router,
            case,
            &endpoint,
            &component,
            row.deploys,
            &artifact,
            row.placed_on,
        )
        .await;

        let body = payload(&row.records, false);
        let mut headers: Vec<(&str, &str)> =
            vec![("content-type", "text/csv"), (COMPONENT_HEADER, &component)];
        if let Some(accept) = row.accept {
            headers.push(("accept", accept));
        }
        let answer = invoke(&router, &endpoint, &headers, body.as_bytes()).await;

        assert_eq!(
            answer.status,
            200,
            "case {case:?}: an invocation of the component must be served, got {} with {}",
            answer.status,
            answer.text()
        );
        assert_eq!(
            answer.header("x-amzn-invoked-production-variant"),
            row.invoked,
            "case {case:?}: the answer must name the variant the component is hosted on, got {}",
            answer.header("x-amzn-invoked-production-variant")
        );
        assert_eq!(
            answer.header("content-type"),
            row.content_type,
            "case {case:?}: the answer must declare the content type its bytes carry, got {}",
            answer.header("content-type")
        );

        // The body is the inference the COMPONENT's own model implies, one prediction per record
        // in the order the payload carried them.
        let served = predictions(&answer, case);
        assert_eq!(
            served.len(),
            row.records.len(),
            "case {case:?}: one prediction per record, got {served:?}"
        );
        for (record, value) in row.records.iter().zip(&served) {
            let wanted = expected_prediction(&row.coefficients, row.bias, record);
            assert!(
                (value - wanted).abs() < PREDICTION_TOLERANCE,
                "case {case:?}: record {record:?} must be answered {wanted}, got {value}"
            );
        }

        // Invoking is a read of the deployed component: the same call is answered identically,
        // headers included, so nothing the first invocation did changed what the next caller is
        // served.
        let again = invoke(&router, &endpoint, &headers, body.as_bytes()).await;
        assert_eq!(
            (
                again.status,
                again.header("content-type"),
                again.header("x-amzn-invoked-production-variant"),
                again.text(),
            ),
            (
                answer.status,
                row.content_type.to_string(),
                row.invoked.to_string(),
                answer.text(),
            ),
            "case {case:?}: the same invocation must be answered the same way"
        );

        // And the component is untouched by what it served: it still reports itself deployed on
        // the endpoint that hosts it.
        let described = control_ok(
            &router,
            "DescribeInferenceComponent",
            &json!({ "InferenceComponentName": component }),
        )
        .await;
        assert_eq!(
            (
                described.get("InferenceComponentStatus").and_then(Value::as_str),
                described.get("EndpointName").and_then(Value::as_str),
            ),
            (Some("InService"), Some(endpoint.as_str())),
            "case {case:?}: the component is untouched by the invocations it served, got {described}"
        );
    }
}

/// The rule holds per COMPONENT: two components on one endpoint deploy two different models, and
/// each invocation is served from the one the request named.
#[tokio::test]
async fn each_component_of_one_endpoint_serves_its_own_model() {
    let router = emulator_with_bucket().await;
    let endpoint = "two-component-endpoint";
    component_endpoint(&router, "two components", "two", endpoint, &["blue", "green"]).await;

    // Two models of the same width and different parameters, so an answer from the wrong one is
    // not an answer that happens to match.
    let deployments: [(&str, Deploys, [f64; 2], f64, &str); 2] = [
        ("left", Deploys::NamedModel, [1.0, 2.0], 0.0, "blue"),
        ("right", Deploys::OwnContainer, [-3.0, 0.5], 10.0, "green"),
    ];
    for (component, deploys, coefficients, bias, variant) in deployments {
        let key = format!("artifacts/two-{component}.json");
        given_object(&router, &key, &artifact_document(&coefficients, bias)).await;
        placed_component(
            &router,
            component,
            endpoint,
            component,
            deploys,
            &format!("s3://{BUCKET}/{key}"),
            Some(variant),
        )
        .await;
    }

    let records = vec![vec![2.0, 3.0], vec![-1.0, 4.0]];
    let body = payload(&records, false);
    for (component, _, coefficients, bias, variant) in deployments {
        let answer = invoke(
            &router,
            endpoint,
            &[("content-type", "text/csv"), (COMPONENT_HEADER, component)],
            body.as_bytes(),
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "case {component:?}: the invocation must be served, got {} with {}",
            answer.status,
            answer.text()
        );
        assert_eq!(
            answer.header("x-amzn-invoked-production-variant"),
            variant,
            "case {component:?}: the answer must name the variant this component is hosted on, \
             got {}",
            answer.header("x-amzn-invoked-production-variant")
        );
        let served = predictions(&answer, component);
        for (record, value) in records.iter().zip(&served) {
            let wanted = expected_prediction(&coefficients, bias, record);
            assert!(
                (value - wanted).abs() < PREDICTION_TOLERANCE,
                "case {component:?}: record {record:?} must be answered {wanted} by this \
                 component's own model, got {value}"
            );
        }
    }
}

/// The rule's other side: a component the endpoint does not host is refused, and nothing of the
/// model behind any other component is served for it.
#[tokio::test]
async fn a_component_the_endpoint_does_not_host_is_refused() {
    let router = emulator_with_bucket().await;
    let key = "artifacts/refused.json";
    given_object(&router, key, &artifact_document(&[1.0, 1.0], 0.0)).await;
    let artifact = format!("s3://{BUCKET}/{key}");

    // One endpoint hosting one component, and a second endpoint hosting another: a component of
    // the second is not one the first hosts.
    component_endpoint(&router, "refusals", "hosted", "hosted-endpoint", &["AllTraffic"]).await;
    placed_component(
        &router,
        "refusals",
        "hosted-endpoint",
        "hosted-component",
        Deploys::NamedModel,
        &artifact,
        None,
    )
    .await;
    component_endpoint(&router, "refusals", "other", "other-endpoint", &["AllTraffic"]).await;
    placed_component(
        &router,
        "refusals",
        "other-endpoint",
        "other-component",
        Deploys::OwnContainer,
        &artifact,
        None,
    )
    .await;

    // Rows differ along WHY the name names no component of this endpoint.
    let rows = [
        ("a name nobody created", "no-such-component"),
        ("a component of another endpoint", "other-component"),
        // A name that belongs to another resource kind entirely.
        ("the endpoint's own name", "hosted-endpoint"),
        ("the model's name", "hosted-component-model"),
    ];
    for (case, named) in rows {
        let answer = invoke(
            &router,
            "hosted-endpoint",
            &[("content-type", "text/csv"), (COMPONENT_HEADER, named)],
            b"1,2",
        )
        .await;
        assert_eq!(
            (answer.status, answer.error_code().as_str()),
            (400, "ValidationError"),
            "case {case:?}: naming a component the endpoint does not host must be refused, got {} \
             with {}",
            answer.status,
            answer.text()
        );
        assert!(
            answer.message().contains(named) && answer.message().contains("hosted-component"),
            "case {case:?}: the refusal must name the component asked for and the ones the \
             endpoint hosts, got {:?}",
            answer.message()
        );
    }

    // The endpoint still serves the component it does host, so the rows above were refused for
    // the name they carried and not because the route never works.
    let served = invoke(
        &router,
        "hosted-endpoint",
        &[
            ("content-type", "text/csv"),
            (COMPONENT_HEADER, "hosted-component"),
        ],
        b"1,2",
    )
    .await;
    assert_eq!(
        served.status,
        200,
        "case \"after the refusals\": the component the endpoint hosts still serves, got {} with {}",
        served.status,
        served.text()
    );

    // And a refused invocation left the endpoint exactly as it found it.
    let (status, described) = control(
        &router,
        "DescribeEndpoint",
        &json!({ "EndpointName": "hosted-endpoint" }),
    )
    .await;
    assert_eq!(
        (status, described.get("EndpointStatus").and_then(Value::as_str)),
        (200, Some("InService")),
        "case \"after the refusals\": the endpoint is untouched, got {described}"
    );
}

/// One row of the table below: the component deploys an artifact carrying the model's OWN
/// inference code, and what the invocation must be answered with.
struct CodeRow {
    case: &'static str,
    /// The variant names the endpoint configuration lists, in that order, none of them carrying a
    /// `ModelName`.
    variants: Vec<&'static str>,
    /// `CreateInferenceComponent$VariantName`, when the create names the variant it is placed on.
    placed_on: Option<&'static str>,
    deploys: Deploys,
    /// Whether the artifact's handler NAMES the media type it rendered its answer in, which is the
    /// pair form `output_fn`/`transform_fn` answers with.
    names_media_type: bool,
    /// The factor the artifact's own parameters carry, which its code scales the payload by.
    factor: i64,
    /// The values the payload carries.
    values: Vec<i64>,
    /// The variant the answer must name.
    invoked: &'static str,
    /// The content type the answer must be served under.
    content_type: &'static str,
}

fn code_rows() -> Vec<CodeRow> {
    vec![
        CodeRow {
            case: "the component names the model, whose code names no media type",
            variants: vec!["AllTraffic"],
            placed_on: None,
            deploys: Deploys::NamedModel,
            names_media_type: false,
            factor: 3,
            values: vec![2, 5, 11],
            invoked: "AllTraffic",
            // The handler returned bare text, so it named no type and the answer carries the one
            // the container's own HTTP layer gives a response it was handed none for.
            content_type: CONTAINER_DEFAULT_ANSWER_CONTENT_TYPE,
        },
        CodeRow {
            case: "the component carries its own container, whose code names application/json",
            variants: vec!["blue", "green"],
            placed_on: Some("green"),
            deploys: Deploys::OwnContainer,
            names_media_type: true,
            factor: -2,
            values: vec![7, 0, 1, 4, 9],
            invoked: "green",
            content_type: JSON_MEDIA_TYPE,
        },
        CodeRow {
            case: "the component names no variant, so the endpoint's first one serves",
            variants: vec!["first-shard-1", "second-shard-2"],
            placed_on: None,
            deploys: Deploys::NamedModel,
            names_media_type: false,
            factor: 1,
            values: vec![42],
            invoked: "first-shard-1",
            content_type: CONTAINER_DEFAULT_ANSWER_CONTENT_TYPE,
        },
    ]
}

/// The handler script a framework inference container runs out of the artifact's `code`
/// directory: its `model_fn` loads the parameters the model directory holds and its `transform_fn`
/// answers what the payload's own values and those parameters imply.
///
/// `names_media_type` renders the answer as the PAIR form a handler names its own media type with;
/// the other form returns bare text, which names none.
fn scale_script(names_media_type: bool) -> String {
    let answered = if names_media_type {
        "return json.dumps(answered), \"application/json\""
    } else {
        "return json.dumps(answered)"
    };
    format!(
        r#"
import json
import os


def model_fn(model_dir):
    with open(os.path.join(model_dir, "parameters.json")) as held:
        return json.load(held)


def transform_fn(model, input_data, content_type, accept):
    values = json.loads(input_data.decode("utf-8"))["values"]
    factor = model["factor"]
    answered = {{"count": len(values), "scaled": [value * factor for value in values]}}
    {answered}
"#
    )
}

/// The artifact such a model is deployed from: ONE gzip-compressed tar archive holding the handler
/// script in its `code` directory and the parameters that script loads beside it.
fn script_archive(names_media_type: bool, factor: i64) -> Vec<u8> {
    let entries = vec![
        (
            "code/inference.py".to_string(),
            scale_script(names_media_type).into_bytes(),
        ),
        (
            "parameters.json".to_string(),
            json!({ "factor": factor }).to_string().into_bytes(),
        ),
    ];
    model_archive(&entries).expect("the model archive is built")
}

/// What that code computes for `values` under `factor` — the answer the invocation must carry,
/// computed here from the row rather than taken from any one run.
fn scaled_answer(values: &[i64], factor: i64) -> Value {
    json!({
        "count": values.len(),
        "scaled": values.iter().map(|value| value * factor).collect::<Vec<i64>>(),
    })
}

/// The rule for a component whose artifact carries the model's OWN inference code: the invocation
/// is answered HTTP 200 with what that code returned, under the content type the CONTAINER set,
/// naming the production variant the component is hosted on. The modelled 424 `ModelError` is for
/// an invocation the model did not serve, so none of these is answered with it.
#[tokio::test]
async fn a_component_whose_artifact_carries_inference_code_is_served_by_running_it() {
    let router = emulator_with_bucket().await;

    for (index, row) in code_rows().iter().enumerate() {
        let case = row.case;
        let endpoint = format!("code-endpoint-{index}");
        let component = format!("code-component-{index}");
        let key = format!("artifacts/code-{index}.tar.gz");
        given_bytes(
            &router,
            case,
            &key,
            script_archive(row.names_media_type, row.factor),
        )
        .await;
        let artifact = format!("s3://{BUCKET}/{key}");

        component_endpoint(
            &router,
            case,
            &format!("code-{index}"),
            &endpoint,
            &row.variants,
        )
        .await;
        placed_component(
            &router,
            case,
            &endpoint,
            &component,
            row.deploys,
            &artifact,
            row.placed_on,
        )
        .await;

        let payload = json!({ "values": row.values }).to_string();
        let answer = invoke(
            &router,
            &endpoint,
            &[
                ("content-type", JSON_MEDIA_TYPE),
                (COMPONENT_HEADER, &component),
            ],
            payload.as_bytes(),
        )
        .await;

        assert_eq!(
            answer.status,
            200,
            "case {case:?}: an invocation the component's own code serves must be answered 200, \
             got {} with {}",
            answer.status,
            answer.text()
        );
        assert_eq!(
            answer.json(),
            scaled_answer(&row.values, row.factor),
            "case {case:?}: the answer must be what the component's own code computed for the \
             payload, got {}",
            answer.text()
        );
        assert_eq!(
            answer.header("content-type"),
            row.content_type,
            "case {case:?}: the answer must carry the content type the container set, got {}",
            answer.header("content-type")
        );
        assert_eq!(
            answer.header("x-amzn-invoked-production-variant"),
            row.invoked,
            "case {case:?}: the answer must name the variant the component is hosted on, got {}",
            answer.header("x-amzn-invoked-production-variant")
        );
    }
}

/// A handler script that RAISES rather than answering, which is a failure of the model's own code.
const RAISING_SCRIPT: &str = r#"
def transform_fn(model, input_data, content_type, accept):
    raise ValueError("this model serves no payload of that shape")
"#;

/// The other side of the rule: the modelled 424 `ModelError` is for an invocation THE MODEL did not
/// serve, so it answers a component whose own code failed — carrying what that code reported — and
/// a component of the same endpoint whose code answers is still served.
#[tokio::test]
async fn model_error_answers_a_component_whose_own_code_failed() {
    let router = emulator_with_bucket().await;
    let endpoint = "failing-code-endpoint";
    component_endpoint(&router, "failing code", "failing", endpoint, &["AllTraffic"]).await;

    let raising = model_archive(&[(
        "code/inference.py".to_string(),
        RAISING_SCRIPT.as_bytes().to_vec(),
    )])
    .expect("the model archive is built");
    given_bytes(&router, "raising", "artifacts/raising.tar.gz", raising).await;
    placed_component(
        &router,
        "raising",
        endpoint,
        "raising-component",
        Deploys::OwnContainer,
        &format!("s3://{BUCKET}/artifacts/raising.tar.gz"),
        None,
    )
    .await;

    given_bytes(
        &router,
        "answering",
        "artifacts/answering.tar.gz",
        script_archive(false, 4),
    )
    .await;
    placed_component(
        &router,
        "answering",
        endpoint,
        "answering-component",
        Deploys::NamedModel,
        &format!("s3://{BUCKET}/artifacts/answering.tar.gz"),
        None,
    )
    .await;

    let payload = json!({ "values": [1, 6] }).to_string();
    let refused = invoke(
        &router,
        endpoint,
        &[
            ("content-type", JSON_MEDIA_TYPE),
            (COMPONENT_HEADER, "raising-component"),
        ],
        payload.as_bytes(),
    )
    .await;
    assert_eq!(
        (refused.status, refused.error_code().as_str()),
        (424, "ModelError"),
        "case \"the component's own code raised\": the invocation the model did not serve must \
         answer the modelled ModelError, got {} with {}",
        refused.status,
        refused.text()
    );
    assert!(
        refused.message().contains("ValueError")
            && refused
                .message()
                .contains("this model serves no payload of that shape"),
        "case \"the component's own code raised\": the failure must carry what that code reported, \
         got {:?}",
        refused.message()
    );

    // And the component beside it on the same endpoint still serves, so the refusal above is the
    // CODE's failure rather than the hosting path's.
    let served = invoke(
        &router,
        endpoint,
        &[
            ("content-type", JSON_MEDIA_TYPE),
            (COMPONENT_HEADER, "answering-component"),
        ],
        payload.as_bytes(),
    )
    .await;
    assert_eq!(
        (served.status, served.json()),
        (200, scaled_answer(&[1, 6], 4)),
        "case \"the component beside it\": its own code must still serve, got {} with {}",
        served.status,
        served.text()
    );
    assert_eq!(
        (
            served.header("content-type"),
            served.header("x-amzn-invoked-production-variant"),
        ),
        (
            CONTAINER_DEFAULT_ANSWER_CONTENT_TYPE.to_string(),
            "AllTraffic".to_string(),
        ),
        "case \"the component beside it\": the answer must carry the container's content type and \
         name the variant, got {} and {}",
        served.header("content-type"),
        served.header("x-amzn-invoked-production-variant")
    );
}

/// The emulator the suites share, with the bucket the artifacts live in.
async fn emulator_with_bucket() -> MultiServiceRouter {
    let router = crate::sagemaker_endpoint_serves_a_trained_model::emulator();
    given_bucket(&router).await;
    router
}
