// SPDX-License-Identifier: CC0-1.0

//! What a deployed REST stage DELIVERS into the Kinesis Data Firehose delivery stream its
//! `accessLogSettings` name, on the assembled emulator.
//!
//! The rule this suite pins, one level above the recorded case:
//!
//! > `accessLogSettings.destinationArn` is "the Amazon Resource Name (ARN) of the CloudWatch
//! > Logs log group or Kinesis Data Firehose delivery stream to receive access logs"
//! > (`AccessLogSettings$destinationArn`), so a stage whose destination names a DELIVERY
//! > STREAM has every request it answers written as exactly one RECORD of that stream — that
//! > stage's `$context` format rendered against that request — from the next request on and
//! > with no redeploy, from where the stream's own destination receives it. Each stage
//! > delivers into the destination IT names, so a sibling stage of the same api pointed at
//! > another stream receives only its own records.
//!
//! Only a cross-service suite can pin it: the api, its stages and their logging configuration
//! are API Gateway's, the delivery stream and its buffer are Firehose's, the delivered objects
//! are Amazon S3's and the stream's own delivery role is IAM's, so the chain is observable
//! only where all four are mounted on one engine. Every assertion reads the outcome back
//! through Amazon S3's own api, so a record that never reached the stream cannot pass, and
//! every call is made exactly as a client makes it.
//!
//! The prefix a stream a stage is pointed at has to be named inside, and the refusal of one
//! outside it, are the api's own control-plane rule and are pinned in the api's own crate
//! (`stage_access_log_firehose_destination`); what this suite adds is the DELIVERY.
//!
//! The rows differ along what the rule generalises over: the FORMAT a stage renders its
//! records by (a plain line of variables, a JSON object), HOW MANY requests are served under
//! the configuration, and which stream of the two each stage is pointed at. Nothing here
//! asserts on how long a delivery took: the delivered objects are polled for until they are
//! there or a generous deadline passes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::events_rule_firehose_target_delivery::{given_role, send, REGION};
use super::query_wire::elements;

/// The api's one resource, the verb its `MOCK` method takes and the status it answers.
const PATH_PART: &str = "ping";
const RESOURCE_PATH: &str = "/ping";
const STATUS: &str = "200";

/// `BufferingHints$IntervalInSeconds` for every stream here: short, so the suite waits for the
/// stream's own cadence rather than for the modelled default of 300.
const INTERVAL_SECONDS: u64 = 1;

/// `BufferingHints$SizeInMBs` for every stream here: a threshold no row comes near, so the
/// interval is what decides every flush.
const SIZE_IN_MBS: u64 = 64;

/// How often a clock-owed condition is polled for, and the generous budget it is given before
/// the suite calls it a failure.
const POLL: Duration = Duration::from_millis(100);

/// See [`POLL`].
const BUDGET: Duration = Duration::from_secs(180);

/// The header a client states the id of its own request in, which is what
/// `$context.requestId` then reports — so each row's records are identified by the id its
/// requests carried rather than by one the suite has to read back.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// The four services this rule spans, over ONE engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_firehose_firehose_20150804::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_apigateway_backplanecontrolservice::EmulatedService::new(engine),
    );
    router
}

/// One `awsJson1_1` Firehose operation that has to succeed.
async fn firehose(router: &MultiServiceRouter, case: &str, action: &str, body: Value) -> Value {
    let (status, answered) = send(
        router,
        "firehose",
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("x-amz-target", &format!("Firehose_20150804.{action}")),
        ],
        body.to_string().into_bytes(),
    )
    .await;
    let text = String::from_utf8_lossy(&answered).to_string();
    assert_eq!(
        status, 200,
        "setup {case:?}: expected HTTP 200 from Firehose {action}, got {status} {text}"
    );
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// One API Gateway control-plane call that has to answer `expected`.
async fn apigw(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
    expected: u16,
) -> Value {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let (status, answered) = send(
        router,
        "apigateway",
        method,
        path,
        &[("content-type", "application/json")],
        payload.into_bytes(),
    )
    .await;
    let text = String::from_utf8_lossy(&answered).to_string();
    assert_eq!(
        status, expected,
        "setup {case:?}: expected HTTP {expected} from {method} {path}, got {status} {text}"
    );
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// The member `name` of a JSON object, as text.
fn member(case: &str, body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("setup {case:?}: no {name:?} in {body}"))
        .to_string()
}

/// One request to the api's own invoke endpoint, naming itself by `request_id`.
async fn invoke(
    router: &MultiServiceRouter,
    api: &str,
    stage: &str,
    request_id: &str,
) -> (u16, String) {
    let host = format!("{api}.execute-api.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("https://{host}/{stage}{RESOURCE_PATH}"))
        .header("host", host)
        .header(REQUEST_ID_HEADER, request_id)
        .body(bytes::Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// Create the bucket `bucket` through Amazon S3's own api.
async fn given_bucket(router: &MultiServiceRouter, case: &str, bucket: &str) {
    let (status, body) = send(
        router,
        "s3",
        "PUT",
        &format!("/{bucket}"),
        &[],
        format!(
            "<CreateBucketConfiguration><LocationConstraint>{REGION}\
             </LocationConstraint></CreateBucketConfiguration>"
        )
        .into_bytes(),
    )
    .await;
    assert_eq!(
        status,
        200,
        "setup {case:?}: the destination bucket must be created, got {status} {}",
        String::from_utf8_lossy(&body)
    );
}

/// Everything `bucket` holds, concatenated in key order — read through Amazon S3's OWN api, so
/// it says what that service holds rather than what the stage answered.
async fn delivered(router: &MultiServiceRouter, case: &str, bucket: &str) -> String {
    let (status, body) = send(
        router,
        "s3",
        "GET",
        &format!("/{bucket}?list-type=2"),
        &[],
        Vec::new(),
    )
    .await;
    let listing = String::from_utf8_lossy(&body).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: listing {bucket:?} must succeed, got {status} {listing}"
    );
    let mut keys = elements(&listing, "Key");
    keys.sort();
    let mut whole = String::new();
    for key in keys {
        let (status, body) = send(
            router,
            "s3",
            "GET",
            &format!("/{bucket}/{key}"),
            &[],
            Vec::new(),
        )
        .await;
        assert_eq!(
            status,
            200,
            "case {case:?}: reading {key:?} must succeed, got {status} {}",
            String::from_utf8_lossy(&body)
        );
        whole.push_str(&String::from_utf8_lossy(&body));
    }
    whole
}

/// One row: a stage of the api, the stream it delivers into and the format it renders by.
struct Row {
    case: &'static str,
    /// The stage, which is also the suffix of its stream and bucket.
    stage: &'static str,
    /// The format the stage is configured with, in the `$context` language.
    format: &'static str,
    /// How many requests are served under that configuration.
    requests: usize,
}

impl Row {
    /// The delivery stream this row's stage is pointed at, named inside the prefix a stage's
    /// Firehose destination has to be named inside.
    fn stream(&self) -> String {
        format!("amazon-apigateway-{}", self.stage)
    }

    /// The bucket that stream delivers into.
    fn bucket(&self) -> String {
        format!("apigw-access-logs-{}", self.stage)
    }

    /// The id the `index`th request of this row names itself by.
    fn request_id(&self, index: usize) -> String {
        format!("{}-request-{index}", self.stage)
    }

    /// The record the stage's format renders for the request `request_id`: the row's own
    /// restatement of what each `$context` reference resolves to, so the assertion holds the
    /// rendering to the request rather than to itself.
    fn record(&self, request_id: &str) -> String {
        self.format
            .replace("$context.requestId", request_id)
            .replace("$context.httpMethod", "GET")
            .replace("$context.resourcePath", RESOURCE_PATH)
            .replace("$context.stage", self.stage)
            .replace("$context.status", STATUS)
    }
}

#[tokio::test]
async fn a_stage_pointed_at_a_delivery_stream_writes_one_record_per_request_it_answers() {
    let router = emulator();
    let case = "a stage whose access-log destination names a delivery stream";

    let rows: &[Row] = &[
        Row {
            case: "a line of variables, one request",
            stage: "alpha",
            format: "$context.requestId $context.httpMethod $context.resourcePath \
                     $context.status",
            requests: 1,
        },
        Row {
            case: "a JSON object, three requests",
            stage: "beta",
            format: r#"{"rid":"$context.requestId","stage":"$context.stage","status":"$context.status"}"#,
            requests: 3,
        },
    ];

    // The role Firehose delivers to Amazon S3 under, written through IAM's own api.
    let delivery_role = given_role(
        &router,
        case,
        "apigw-access-log-delivery",
        "firehose.amazonaws.com",
        Some("s3:PutObject"),
    )
    .await;

    // Each row's destination: its own bucket and its own stream delivering into it.
    for row in rows {
        given_bucket(&router, row.case, &row.bucket()).await;
        firehose(
            &router,
            row.case,
            "CreateDeliveryStream",
            json!({
                "DeliveryStreamName": row.stream(),
                "DeliveryStreamType": "DirectPut",
                "ExtendedS3DestinationConfiguration": {
                    "RoleARN": delivery_role,
                    "BucketARN": format!("arn:aws:s3:::{}", row.bucket()),
                    "BufferingHints": {
                        "SizeInMBs": SIZE_IN_MBS,
                        "IntervalInSeconds": INTERVAL_SECONDS,
                    },
                },
            }),
        )
        .await;
    }
    // A stream takes records once it is ACTIVE, which is a transition its own clock owes:
    // polled for until it holds.
    let settled = Instant::now() + BUDGET;
    for row in rows {
        loop {
            let described = firehose(
                &router,
                row.case,
                "DescribeDeliveryStream",
                json!({ "DeliveryStreamName": row.stream() }),
            )
            .await;
            let reported = described["DeliveryStreamDescription"]["DeliveryStreamStatus"].clone();
            if reported == json!("ACTIVE") {
                break;
            }
            assert!(
                Instant::now() < settled,
                "setup {:?}: the stream must reach ACTIVE, got {reported}",
                row.case
            );
            tokio::time::sleep(POLL).await;
        }
    }

    // The api: one resource carrying a `MOCK` method, so every request is answered by the
    // stage itself and what is under test is the record it logs.
    let created = apigw(
        &router,
        case,
        "POST",
        "/restapis",
        Some(json!({ "name": "stage-access-log-firehose" })),
        201,
    )
    .await;
    let api = member(case, &created, "id");
    let root = member(case, &created, "rootResourceId");
    let resource = apigw(
        &router,
        case,
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": PATH_PART })),
        201,
    )
    .await;
    let resource_id = member(case, &resource, "id");
    let method = format!("/restapis/{api}/resources/{resource_id}/methods/GET");
    apigw(
        &router,
        case,
        "PUT",
        &method,
        Some(json!({ "authorizationType": "NONE" })),
        201,
    )
    .await;
    apigw(
        &router,
        case,
        "PUT",
        &format!("{method}/integration"),
        Some(json!({
            "type": "MOCK",
            "requestTemplates": { "application/json": "{\"statusCode\": 200}" },
        })),
        201,
    )
    .await;
    apigw(
        &router,
        case,
        "PUT",
        &format!("{method}/responses/{STATUS}"),
        Some(json!({})),
        201,
    )
    .await;
    apigw(
        &router,
        case,
        "PUT",
        &format!("{method}/integration/responses/{STATUS}"),
        Some(json!({ "responseTemplates": { "application/json": "{\"ok\":true}" } })),
        201,
    )
    .await;

    // Each row's stage, created from one deployment of that api and pointed at its own
    // stream — with no redeploy after the logging configuration is applied.
    let deployment = apigw(
        &router,
        case,
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": rows[0].stage })),
        201,
    )
    .await;
    let deployment_id = member(case, &deployment, "id");
    for row in rows.iter().skip(1) {
        apigw(
            &router,
            row.case,
            "POST",
            &format!("/restapis/{api}/stages"),
            Some(json!({ "stageName": row.stage, "deploymentId": deployment_id })),
            201,
        )
        .await;
    }
    for row in rows {
        let destination = format!(
            "arn:aws:firehose:{REGION}:{}:deliverystream/{}",
            engine::emulator_account_id(),
            row.stream()
        );
        let patched = apigw(
            &router,
            row.case,
            "PATCH",
            &format!("/restapis/{api}/stages/{}", row.stage),
            Some(json!({ "patchOperations": [
                { "op": "replace", "path": "/accessLogSettings/destinationArn", "value": destination },
                { "op": "replace", "path": "/accessLogSettings/format", "value": row.format },
            ]})),
            200,
        )
        .await;
        assert_eq!(
            patched["accessLogSettings"],
            json!({ "destinationArn": destination, "format": row.format }),
            "case {:?}: expected the stage to report the destination it was pointed at, got {:?}",
            row.case,
            patched["accessLogSettings"]
        );
    }

    // The requests each row serves, each naming itself.
    for row in rows {
        for index in 0..row.requests {
            let request_id = row.request_id(index);
            let (status, body) = invoke(&router, &api, row.stage, &request_id).await;
            assert_eq!(
                status, 200,
                "case {:?}: expected HTTP 200 from the stage for {request_id:?}, got {status} \
                 {body}",
                row.case
            );
        }
    }

    // What the stage wrote reaches the stream's Amazon S3 destination on the next turn of the
    // buffer's own interval, with no further call: one record per request it answered, and
    // nothing of the sibling stage's.
    let deadline = Instant::now() + BUDGET;
    for row in rows {
        let expected: Vec<String> = (0..row.requests)
            .map(|index| row.record(&row.request_id(index)))
            .collect();
        loop {
            let whole = delivered(&router, row.case, &row.bucket()).await;
            let missing: Vec<&String> = expected
                .iter()
                .filter(|record| !whole.contains(record.as_str()))
                .collect();
            if missing.is_empty() {
                for other in rows.iter().filter(|other| other.stage != row.stage) {
                    for index in 0..other.requests {
                        let foreign = other.request_id(index);
                        assert!(
                            !whole.contains(&foreign),
                            "case {:?}: each stage delivers into the destination it names, yet \
                             {foreign:?} is in {:?}: {whole:?}",
                            row.case,
                            row.bucket()
                        );
                    }
                }
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {:?}: every request the stage answered is one record in its stream's \
                 destination; {missing:?} never arrived, {:?} holds {whole:?}",
                row.case,
                row.bucket()
            );
            tokio::time::sleep(POLL).await;
        }
    }
}
