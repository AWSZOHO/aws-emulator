// SPDX-License-Identifier: CC0-1.0

//! What the router answers is what the DESTINATION answered.
//!
//! The rule: an invocation on a routing target is SENT to the destination the selection chose —
//! the request's payload, content type, accept and inference id are handed to it unchanged — and
//! the response reports what that destination came back with: its body, its content type and the
//! production variant of it that served the request. A destination that cannot serve is reported
//! as the condition the model declares for it — `ModelNotReadyException` (429) for one that is
//! not ready, `ModelError` (424) for one whose model returned an error instead of an inference —
//! and the service-common `ServiceUnavailableException` (503) is left for a destination nothing
//! answered for at all.
//!
//! The resources a destination names belong to another service, which hands this registry what
//! reaches them (`state::dispatch`). These cases drive that seam directly, with a dispatch
//! scripted per destination, so every branch of the rule is exercised without a second service:
//! the rows differ along what the destination answered (an inference, not-ready, a model error, a
//! fault, nothing this emulator can reach) and along what the request carried.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use serde_json::Value;
use service_com_amazonaws_sagemakerinferencerouterruntime_sagemakerinferencerouterruntime::state::{
    not_ready_because, Destination, DestinationAnswer, DestinationDispatch, DestinationInvocation,
    DestinationRefusal, DestinationResponse, DestinationServed, InvocationOutcome, RoutingTarget,
};
use service_com_amazonaws_sagemakerinferencerouterruntime_sagemakerinferencerouterruntime::ComAmazonawsSagemakerinferencerouterruntimeSagemakerinferencerouterruntimeState as RouterState;
use smithy_server_runtime::MultiServiceRouter;

/// The Region the router in these cases is in, and the one every request is signed for.
const REGION: &str = "us-east-1";

/// The account segment every emulator ARN carries.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The router and the routing target every case invokes.
const ROUTER: &str = "dispatched";
const TARGET: &str = "scorer";

/// The ARN of the SageMaker endpoint `name`, as a destination names the resource it routes to.
fn endpoint_arn(name: &str) -> String {
    format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:endpoint/{name}")
}

/// What one invocation handed the destination, as the scripted dispatch below saw it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    operation: String,
    routed_resource_arn: String,
    body: Vec<u8>,
    content_type: Option<String>,
    accept: Option<String>,
    inference_id: Option<String>,
}

/// A dispatch that answers each destination ARN what a case scripted for it, and records every
/// invocation it was handed.
#[derive(Debug)]
struct ScriptedDispatch {
    answers: BTreeMap<String, Result<DestinationServed, DestinationRefusal>>,
    seen: Mutex<Vec<Seen>>,
}

impl ScriptedDispatch {
    fn new(answers: Vec<(String, Result<DestinationServed, DestinationRefusal>)>) -> Self {
        Self {
            answers: answers.into_iter().collect(),
            seen: Mutex::new(Vec::new()),
        }
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().expect("the recorder is not poisoned").clone()
    }
}

impl DestinationDispatch for ScriptedDispatch {
    fn serve<'call>(
        &'call self,
        _engine: &'call engine::InMemoryEngine,
        _ctx: &'call smithy_server_runtime::OperationContext<'_>,
        invocation: DestinationInvocation<'call>,
    ) -> DestinationAnswer<'call> {
        self.seen
            .lock()
            .expect("the recorder is not poisoned")
            .push(Seen {
                operation: invocation.operation.to_string(),
                routed_resource_arn: invocation.routed_resource_arn.to_string(),
                body: invocation.body.to_vec(),
                content_type: invocation.content_type.map(str::to_string),
                accept: invocation.accept.map(str::to_string),
                inference_id: invocation.inference_id.map(str::to_string),
            });
        let answered = self
            .answers
            .get(invocation.routed_resource_arn)
            .cloned()
            // A destination the dispatch holds nothing for is one it cannot reach.
            .unwrap_or(Err(DestinationRefusal::Unreachable));
        Box::pin(async move { answered })
    }
}

/// The destination answered `body` as `content_type`, served by the variant `variant`.
fn served(body: &str, content_type: &str, variant: &str) -> Result<DestinationServed, DestinationRefusal> {
    Ok(DestinationServed {
        response: DestinationResponse {
            body: body.as_bytes().to_vec(),
            content_type: Some(content_type.to_string()),
            custom_attributes: None,
        },
        production_variant: Some(variant.to_string()),
    })
}

/// One HTTP exchange with this data plane.
struct Call {
    status: u16,
    headers: http::HeaderMap,
    body: bytes::Bytes,
}

impl Call {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn error_code(&self) -> String {
        let named = match self.headers.get("x-amzn-errortype") {
            Some(value) => value.to_str().unwrap_or_default().to_string(),
            None => self
                .json()
                .get("__type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        };
        named.split(':').next().unwrap_or_default().to_string()
    }

    fn message(&self) -> String {
        let rendered = self.json();
        rendered
            .get("message")
            .or_else(|| rendered.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    fn header(&self, name: &str) -> String {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string()
    }
}

/// This service behind the production router, with one router registered over `destinations` and
/// `dispatch` handed to it as what reaches them.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
    dispatch: Arc<ScriptedDispatch>,
}

impl Emulator {
    fn new(destinations: Vec<Destination>, dispatch: ScriptedDispatch) -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_sagemakerinferencerouterruntime_sagemakerinferencerouterruntime::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        let dispatch = Arc::new(dispatch);
        {
            let state = engine.state::<RouterState>();
            let mut store = state.lock();
            store.put_router(REGION, ROUTER);
            assert!(
                store.put_routing_target(ROUTER, RoutingTarget::new(TARGET, destinations)),
                "the routing target must be registered on the router"
            );
            store.serve_destinations_with(Arc::clone(&dispatch) as Arc<dyn DestinationDispatch>);
        }
        Self {
            router,
            engine,
            dispatch,
        }
    }

    /// `POST /inference-routers/{router}/invocations` carrying `headers` and `body`.
    async fn invoke(&self, headers: &[(&str, &str)], body: &[u8]) -> Call {
        let mut request = http::Request::builder()
            .method("POST")
            .uri(format!("/inference-routers/{ROUTER}/invocations"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sagemaker/\
                     aws4_request, SignedHeaders=host, Signature=not-verified"
                ),
            )
            .header("x-amzn-sagemaker-routing-target-name", TARGET);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let request = request
            .body(bytes::Bytes::copy_from_slice(body))
            .expect("a well-formed test request");
        let (parts, body) = self.router.dispatch(request).await.into_parts();
        Call {
            status: parts.status.as_u16(),
            headers: parts.headers,
            body,
        }
    }

    /// The outcomes this service recorded, oldest first.
    fn outcomes(&self) -> Vec<InvocationOutcome> {
        self.engine
            .state::<RouterState>()
            .lock()
            .invocations()
            .map(|invocation| invocation.outcome)
            .collect()
    }
}

/// One row of the request table: a case label, the payload it carries, the headers it carries
/// it under, and the inference id it names.
type RequestCase = (
    &'static str,
    &'static [u8],
    Vec<(&'static str, &'static str)>,
    Option<&'static str>,
);

/// THE RULE: the router sends the request to the destination and answers with what the
/// destination answered — its body, its content type and the variant of it that served the
/// request — and the request's own payload and media types reach it unchanged.
#[tokio::test]
async fn an_invocation_is_answered_by_what_the_destination_served() {
    let destination = endpoint_arn("served-endpoint");
    let emulator = Emulator::new(
        vec![Destination::new(&destination)],
        ScriptedDispatch::new(vec![(
            destination.clone(),
            served(r#"{"scaled":[7,14,35]}"#, "application/json", "AllTraffic"),
        )]),
    );

    // The rows differ along what the request carries: the payload, the media type it is offered
    // under, the one it asks for, and whether it names an inference id.
    let requests: [RequestCase; 3] = [
        (
            "a JSON payload offered and asked for as JSON",
            br#"{"values":[1,2,5]}"#,
            vec![
                ("content-type", "application/json"),
                ("accept", "application/json"),
            ],
            None,
        ),
        (
            "a CSV payload naming an inference id",
            b"1,2,5\n",
            vec![
                ("content-type", "text/csv"),
                ("x-amzn-sagemaker-inference-id", "probe-7"),
            ],
            Some("probe-7"),
        ),
        (
            "a payload offered under no media type at all",
            b"raw bytes",
            Vec::new(),
            None,
        ),
    ];
    for (case, payload, headers, inference_id) in requests {
        let answered = emulator.invoke(&headers, payload).await;
        assert_eq!(
            (answered.status, answered.text().as_str()),
            (200, r#"{"scaled":[7,14,35]}"#),
            "case {case:?}: the router must answer what the destination served, got {} with {}",
            answered.status,
            answered.text()
        );
        assert_eq!(
            (
                answered.header("content-type").as_str(),
                answered
                    .header("x-amzn-sagemaker-invoked-routed-resource-arn")
                    .as_str(),
                answered.header("x-amzn-invoked-production-variant").as_str(),
            ),
            (
                "application/json",
                destination.as_str(),
                "AllTraffic",
            ),
            "case {case:?}: the answer must report the destination that served it and its \
             variant, got {:?}",
            answered.headers
        );

        // What the destination was HANDED is this request: the payload byte for byte, the media
        // types it offered and asked for, and the inference id it named.
        let seen = emulator.dispatch.seen();
        let last = seen.last().expect("the dispatch was handed the invocation");
        assert_eq!(
            last,
            &Seen {
                operation: "InvokeInferenceRouter".to_string(),
                routed_resource_arn: destination.clone(),
                body: payload.to_vec(),
                content_type: headers
                    .iter()
                    .find(|(name, _)| *name == "content-type")
                    .map(|(_, value)| (*value).to_string()),
                accept: headers
                    .iter()
                    .find(|(name, _)| *name == "accept")
                    .map(|(_, value)| (*value).to_string()),
                inference_id: inference_id.map(str::to_string),
            },
            "case {case:?}: the destination must be handed this request unchanged"
        );
    }
    assert_eq!(
        emulator.outcomes(),
        vec![
            InvocationOutcome::Served,
            InvocationOutcome::Served,
            InvocationOutcome::Served
        ],
        "every invocation the destination served is recorded as served"
    );
}

/// RULE: a destination that did not serve is reported as the condition its own answer names —
/// never as the service-common 503, which says the SERVICE is unavailable.
#[tokio::test]
async fn a_destination_that_did_not_serve_is_reported_as_the_condition_it_named() {
    let not_ready = endpoint_arn("creating-endpoint");
    let model_error = endpoint_arn("erroring-endpoint");
    let faulted = endpoint_arn("faulted-endpoint");
    let registered = endpoint_arn("registered-answer");
    let silent = endpoint_arn("silent-endpoint");
    let detail = "its endpoint creating-endpoint is in status Creating";
    let emulator = Emulator::new(
        vec![
            Destination::new(&not_ready),
            Destination::new(&model_error),
            Destination::new(&faulted),
            // Two destinations the dispatch cannot reach: one the registry holds an answer for,
            // and one it holds none for.
            Destination::new(&registered)
                .answering(b"registered body".to_vec(), Some("text/plain".to_string())),
            Destination::new(&silent),
        ],
        ScriptedDispatch::new(vec![
            (
                not_ready.clone(),
                Err(DestinationRefusal::NotReady(detail.to_string())),
            ),
            (
                model_error.clone(),
                Err(DestinationRefusal::ModelFailed {
                    message: "Received client error (415) from model with message \"nope\"."
                        .to_string(),
                    original_status_code: Some(415),
                    original_message: Some("nope".to_string()),
                }),
            ),
            (
                faulted.clone(),
                Err(DestinationRefusal::Fault("the work could not be run".to_string())),
            ),
        ]),
    );

    // One row per condition, in the order the target lists the destinations — the selection hands
    // successive requests out in turn, so the n-th invocation lands on the n-th destination.
    let expected: [(&str, u16, &str, String); 5] = [
        (
            "a destination that is not ready",
            429,
            "ModelNotReadyException",
            not_ready_because(&not_ready, detail),
        ),
        (
            "a destination whose model returned an error",
            424,
            "ModelError",
            "Received client error (415) from model with message \"nope\".".to_string(),
        ),
        (
            "a destination the reaching could not be performed for",
            500,
            "InternalFailure",
            "the work could not be run".to_string(),
        ),
        (
            "a destination nothing here reaches, holding a registered answer",
            200,
            "",
            "registered body".to_string(),
        ),
        (
            "a destination nothing here reaches and nothing answers for",
            503,
            "ServiceUnavailableException",
            format!("Destination {silent} didn't respond to the request."),
        ),
    ];
    for (case, status, code, message) in expected {
        let answered = emulator
            .invoke(&[("content-type", "application/json")], br#"{"values":[1]}"#)
            .await;
        assert_eq!(
            answered.status, status,
            "case {case:?}: expected HTTP {status}, got {} with {}",
            answered.status,
            answered.text()
        );
        assert_eq!(
            answered.error_code(),
            code,
            "case {case:?}: expected the error shape {code:?}, got {}",
            answered.text()
        );
        let reported = if status == 200 {
            answered.text()
        } else {
            answered.message()
        };
        assert_eq!(
            reported, message,
            "case {case:?}: the answer must state the condition the destination named"
        );
    }
    assert_eq!(
        emulator.outcomes(),
        vec![
            InvocationOutcome::DestinationNotReady,
            InvocationOutcome::DestinationModelError,
            // A fault of this process is no outcome of the destination, so nothing is recorded
            // for it.
            InvocationOutcome::Served,
            InvocationOutcome::DestinationDidNotRespond,
        ],
        "each invocation is recorded under the outcome it reached"
    );
}

/// RULE: the 424 carries the CONTAINER's own status and sentence unwrapped, beside the service's
/// own wording of them — that is what `ModelError`'s `OriginalStatusCode` and `OriginalMessage`
/// are, and a condition no container answered for carries neither.
#[tokio::test]
async fn a_model_error_carries_the_containers_own_status_and_sentence() {
    let container = endpoint_arn("container-refused");
    let nothing = endpoint_arn("nothing-answered");
    let emulator = Emulator::new(
        vec![Destination::new(&container), Destination::new(&nothing)],
        ScriptedDispatch::new(vec![
            (
                container.clone(),
                Err(DestinationRefusal::ModelFailed {
                    message: "Received client error (415) from model with message \"no\".".to_string(),
                    original_status_code: Some(415),
                    original_message: Some("no".to_string()),
                }),
            ),
            (
                nothing.clone(),
                Err(DestinationRefusal::ModelFailed {
                    message: "Model m carries no ModelDataUrl, so there are no model artifacts \
                              to compute an inference from."
                        .to_string(),
                    original_status_code: None,
                    original_message: None,
                }),
            ),
        ]),
    );

    let rows: [(&str, Option<i64>, Option<&str>); 2] = [
        ("a container that refused the request", Some(415), Some("no")),
        ("a condition no container answered for", None, None),
    ];
    for (case, status_code, original) in rows {
        let answered = emulator
            .invoke(&[("content-type", "application/json")], br#"{"values":[1]}"#)
            .await;
        assert_eq!(
            (answered.status, answered.error_code().as_str()),
            (424, "ModelError"),
            "case {case:?}: expected the modelled 424, got {} with {}",
            answered.status,
            answered.text()
        );
        let rendered = answered.json();
        assert_eq!(
            (
                rendered.get("OriginalStatusCode").and_then(Value::as_i64),
                rendered.get("OriginalMessage").and_then(Value::as_str),
            ),
            (status_code, original),
            "case {case:?}: the container's own answer travels unwrapped, got {}",
            answered.text()
        );
    }
}
