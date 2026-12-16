// SPDX-License-Identifier: CC0-1.0

//! An API Gateway stage whose method integrates an AWS SERVICE ACTION of AMAZON DATA FIREHOSE:
//! the whole path a client takes from the stage invoke URL to the delivered object in the
//! stream's Amazon S3 destination, with no compute in between, across four services on one
//! engine.
//!
//! RULE: a deployed method whose integration is of type `AWS` and whose `uri` names the
//! `action` form of an AWS JSON-RPC service — `Integration$uri` gives the form
//! `arn:aws:apigateway:{region}:{subdomain}:path|action/{service_api}`, and Amazon Data
//! Firehose is one such service (`awsJson1_1`, `smithy_query(query="service_info")` on its
//! model) — is served by MAKING that operation's call against that service in process, with
//! the rendered `Integration$requestTemplates` as its input document, under the role
//! `Integration$credentials` names; the method response is the answer that service gave,
//! mapped through the integration response whose `selectionPattern` matches its status. The
//! role decides whether the call happens at all: one this service cannot assume is an
//! integration that could not be performed (`API_CONFIGURATION_ERROR`, HTTP 500 and
//! `{"message":"Internal server error"}`), and a call the policies in force on the role do not
//! allow is refused in that api's own error envelope, which the integration responses map like
//! any other backend answer.
//!
//! The second half is the stream's own contract, which is what makes the integration
//! observable beyond its answer: a record the stream accepted joins the destination's buffer
//! and is delivered to the Amazon S3 destination on the next turn of
//! `BufferingHints$IntervalInSeconds`, so the body the client posted through the stage ends up
//! as an object under the destination's own prefix without any further Firehose call.
//!
//! Only a cross-service suite can pin either: the api, the stage and the integration are API
//! Gateway's, the stream and its buffer are Firehose's, the delivered objects are Amazon S3's
//! and the roles are IAM's, so the rules are observable only where all four are mounted on one
//! engine.
//!
//! The rows vary what the rule generalises over: the ACTION the `uri` names (a single-record
//! write, a batch write), what the client's payload carries (plain ASCII, text outside ASCII,
//! which the template's base64 conversion encodes as its UTF-8), and WHICH role the integration
//! names (one that may make the call, one whose policies allow another action of the same api,
//! one this service cannot assume).

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::events_rule_firehose_target_delivery::{given_role, send, REGION};
use super::query_wire::elements;

/// The bucket the stream below delivers into.
const BUCKET: &str = "apigw-firehose-destination";

/// The stream every row writes to.
const STREAM: &str = "apigw-firehose-orders";

/// The stage the api is deployed to.
const STAGE: &str = "live";

/// `BufferingHints$IntervalInSeconds` for the stream: short, so the suite waits for the
/// stream's own cadence rather than for the modelled default of 300.
const INTERVAL_SECONDS: u64 = 1;

/// `BufferingHints$SizeInMBs` for the stream: a threshold no row comes near, so the interval
/// is what decides every flush here.
const SIZE_IN_MBS: u64 = 64;

/// How often a clock-owed condition is polled for, and the generous budget it is given before
/// the suite calls it a failure. Nothing here asserts on how long anything took: the condition
/// is polled for until it holds.
const POLL: Duration = Duration::from_millis(100);

/// See [`POLL`].
const BUDGET: Duration = Duration::from_secs(180);

/// The four services this rule spans, over ONE engine.
fn emulator() -> MultiServiceRouter {
    let engine: std::sync::Arc<engine::InMemoryEngine> =
        std::sync::Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
            std::sync::Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_s3_amazons3::EmulatedService::new(std::sync::Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_firehose_firehose_20150804::EmulatedService::new(
            std::sync::Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_apigateway_backplanecontrolservice::EmulatedService::new(engine),
    );
    router
}

/// What one call answered.
struct Answer {
    status: u16,
    body: Vec<u8>,
}

impl Answer {
    /// The body as text.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// The body as JSON, `Null` when it is neither JSON nor present.
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

/// One `awsJson1_1` operation of the stream api.
async fn firehose(router: &MultiServiceRouter, action: &str, body: Value) -> Answer {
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
    Answer {
        status,
        body: answered,
    }
}

/// One `awsJson1_1` operation of the stream api that has to succeed.
async fn firehose_ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    body: Value,
) -> Value {
    let answered = firehose(router, action, body).await;
    assert_eq!(
        answered.status,
        200,
        "setup {case:?}: expected HTTP 200 from Firehose {action}, got {} with {:?}",
        answered.status,
        answered.text()
    );
    answered.json()
}

/// One API Gateway control-plane call that has to answer `expected`.
async fn apigw_ok(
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
    let answer = Answer {
        status,
        body: answered,
    };
    assert_eq!(
        answer.status,
        expected,
        "setup {case:?}: expected HTTP {expected} from {method} {path}, got {} with {:?}",
        answer.status,
        answer.text()
    );
    answer.json()
}

/// The member `name` of a JSON object, as text.
fn member(case: &str, body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("setup {case:?}: no {name:?} in {body}"))
        .to_string()
}

/// One request to the api's own invoke endpoint — the host
/// `{rest-api-id}.execute-api.{region}.amazonaws.com` — carrying no credential at all, as a
/// client of a public method sends it.
async fn invoke(router: &MultiServiceRouter, api: &str, path: &str, payload: &str) -> Answer {
    let host = format!("{api}.execute-api.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/{STAGE}/{path}"))
        .header("host", host)
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload.to_string().into_bytes()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        body: response.body().to_vec(),
    }
}

/// Everything the destination bucket holds, concatenated in key order — read through Amazon
/// S3's OWN api, so it says what that service holds rather than what the stage answered.
async fn delivered(router: &MultiServiceRouter) -> String {
    let (status, body) = send(
        router,
        "s3",
        "GET",
        &format!("/{BUCKET}?list-type=2"),
        &[],
        Vec::new(),
    )
    .await;
    let listing = String::from_utf8_lossy(&body).to_string();
    assert_eq!(
        status, 200,
        "listing the destination must succeed, got {status} {listing}"
    );
    let mut keys = elements(&listing, "Key");
    keys.sort();
    let mut whole = String::new();
    for key in keys {
        let (status, body) =
            send(router, "s3", "GET", &format!("/{BUCKET}/{key}"), &[], Vec::new()).await;
        assert_eq!(
            status,
            200,
            "reading {key:?} must succeed, got {status} {}",
            String::from_utf8_lossy(&body)
        );
        whole.push_str(&String::from_utf8_lossy(&body));
    }
    whole
}

/// One row: the method it declares, the call it makes and what the client is answered.
struct Row {
    /// What the row is about, quoted by every assertion it makes.
    case: &'static str,
    /// The path part of the resource the method is declared on.
    path_part: &'static str,
    /// The operation the integration `uri`'s `action` form names.
    action: &'static str,
    /// Which of the three roles the integration names.
    role: Role,
    /// The marker the posted payload carries, which is what the destination is searched for.
    marker: &'static str,
    /// The status the client reads.
    status: u16,
    /// Whether the record reaches the stream's destination.
    delivered: bool,
}

/// Which role an integration names, over what each of them decides.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    /// A role this api may assume whose policies allow the write.
    Allowed,
    /// A role this api may assume whose policies allow ANOTHER action of the same api.
    OtherAction,
    /// A role this api cannot assume at all.
    Unassumable,
}

/// The payload the client posts: a JSON document carrying the row's marker.
fn payload(row: &Row) -> String {
    json!({ "marker": row.marker }).to_string()
}

/// The request template the row's integration renders as the operation's input document: the
/// stream by name and the client's payload as the record's `Data`, which that member carries
/// base64-encoded.
fn request_template(row: &Row) -> String {
    match row.action {
        "PutRecordBatch" => format!(
            r#"{{"DeliveryStreamName":"{STREAM}","Records":[{{"Data":"$util.base64Encode($input.body)"}}]}}"#
        ),
        _ => format!(
            r#"{{"DeliveryStreamName":"{STREAM}","Record":{{"Data":"$util.base64Encode($input.body)"}}}}"#
        ),
    }
}

/// The statuses every method here declares an integration response for: the default (no
/// pattern) for a success, and one per class of backend refusal, so what a client sees is the
/// status the call was answered with rather than one status for every outcome.
const MAPPED_STATUSES: &[(&str, Option<&str>)] = &[
    ("200", None),
    ("400", Some(r"4\d{2}")),
    ("500", Some(r"5\d{2}")),
];

/// Declare `row`'s method on `api`, integrated to the Firehose action it names under the role
/// `credentials`.
async fn given_method(router: &MultiServiceRouter, api: &str, root: &str, row: &Row, credentials: &str) {
    let created = apigw_ok(
        router,
        row.case,
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": row.path_part })),
        201,
    )
    .await;
    let resource = member(row.case, &created, "id");
    apigw_ok(
        router,
        row.case,
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/POST"),
        Some(json!({ "authorizationType": "NONE" })),
        201,
    )
    .await;
    apigw_ok(
        router,
        row.case,
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/POST/integration"),
        Some(json!({
            "type": "AWS",
            "httpMethod": "POST",
            "uri": format!("arn:aws:apigateway:{REGION}:firehose:action/{}", row.action),
            "credentials": credentials,
            "passthroughBehavior": "NEVER",
            "requestTemplates": { "application/json": request_template(row) },
        })),
        201,
    )
    .await;
    for (status, pattern) in MAPPED_STATUSES {
        apigw_ok(
            router,
            row.case,
            "PUT",
            &format!("/restapis/{api}/resources/{resource}/methods/POST/responses/{status}"),
            Some(json!({})),
            201,
        )
        .await;
        let mut response = json!({ "statusCode": status });
        if let Some(pattern) = pattern {
            response["selectionPattern"] = json!(pattern);
        }
        apigw_ok(
            router,
            row.case,
            "PUT",
            &format!(
                "/restapis/{api}/resources/{resource}/methods/POST/integration/responses/{status}"
            ),
            Some(response),
            201,
        )
        .await;
    }
}

#[tokio::test]
async fn a_deployed_method_integrating_a_firehose_action_delivers_its_body_to_the_destination() {
    let router = emulator();
    let case = "an AWS integration naming a Firehose action";

    // The destination bucket, and the stream that delivers into it under a role Firehose may
    // assume and whose policy allows the object write.
    let (status, body) = send(
        &router,
        "s3",
        "PUT",
        &format!("/{BUCKET}"),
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
    let delivery_role = given_role(
        &router,
        case,
        "apigw-firehose-delivery",
        "firehose.amazonaws.com",
        Some("s3:PutObject"),
    )
    .await;
    firehose_ok(
        &router,
        case,
        "CreateDeliveryStream",
        json!({
            "DeliveryStreamName": STREAM,
            "DeliveryStreamType": "DirectPut",
            "ExtendedS3DestinationConfiguration": {
                "RoleARN": delivery_role,
                "BucketARN": format!("arn:aws:s3:::{BUCKET}"),
                "BufferingHints": {
                    "SizeInMBs": SIZE_IN_MBS,
                    "IntervalInSeconds": INTERVAL_SECONDS,
                },
            },
        }),
    )
    .await;
    let settled = Instant::now() + BUDGET;
    loop {
        let described = firehose_ok(
            &router,
            case,
            "DescribeDeliveryStream",
            json!({ "DeliveryStreamName": STREAM }),
        )
        .await;
        let reported = described["DeliveryStreamDescription"]["DeliveryStreamStatus"].clone();
        if reported == json!("ACTIVE") {
            break;
        }
        assert!(
            Instant::now() < settled,
            "setup {case:?}: the stream must reach ACTIVE, got {reported}"
        );
        tokio::time::sleep(POLL).await;
    }

    // The three roles the rows name, each written through IAM's own api.
    let allowed = given_role(
        &router,
        case,
        "apigw-firehose-allowed",
        "apigateway.amazonaws.com",
        Some("firehose:PutRecord"),
    )
    .await;
    let batch_allowed = given_role(
        &router,
        case,
        "apigw-firehose-batch-allowed",
        "apigateway.amazonaws.com",
        Some("firehose:PutRecordBatch"),
    )
    .await;
    let other_action = given_role(
        &router,
        case,
        "apigw-firehose-other-action",
        "apigateway.amazonaws.com",
        Some("firehose:DescribeDeliveryStream"),
    )
    .await;
    let unassumable = given_role(
        &router,
        case,
        "apigw-firehose-unassumable",
        "lambda.amazonaws.com",
        Some("firehose:PutRecord"),
    )
    .await;

    let rows: &[Row] = &[
        Row {
            case: "a single-record write of plain ASCII text",
            path_part: "ascii",
            action: "PutRecord",
            role: Role::Allowed,
            marker: "apigw-firehose-ascii-end",
            status: 200,
            delivered: true,
        },
        Row {
            case: "a single-record write of text outside ASCII",
            path_part: "unicode",
            action: "PutRecord",
            role: Role::Allowed,
            marker: "apigw-firehose-caffè-日本-end",
            status: 200,
            delivered: true,
        },
        Row {
            case: "a batch write, the other ingestion action of the same api",
            path_part: "batch",
            action: "PutRecordBatch",
            role: Role::Allowed,
            marker: "apigw-firehose-batch-end",
            status: 200,
            delivered: true,
        },
        Row {
            case: "a role whose policies allow another action of the same api",
            path_part: "other-action",
            action: "PutRecord",
            role: Role::OtherAction,
            marker: "apigw-firehose-other-action-end",
            status: 400,
            delivered: false,
        },
        Row {
            case: "a role this api cannot assume",
            path_part: "unassumable",
            action: "PutRecord",
            role: Role::Unassumable,
            marker: "apigw-firehose-unassumable-end",
            status: 500,
            delivered: false,
        },
    ];

    let created = apigw_ok(
        &router,
        case,
        "POST",
        "/restapis",
        Some(json!({ "name": "firehose-integration" })),
        201,
    )
    .await;
    let api = member(case, &created, "id");
    let root = member(case, &created, "rootResourceId");
    for row in rows {
        let credentials = match (row.role, row.action) {
            (Role::Allowed, "PutRecordBatch") => &batch_allowed,
            (Role::Allowed, _) => &allowed,
            (Role::OtherAction, _) => &other_action,
            (Role::Unassumable, _) => &unassumable,
        };
        given_method(&router, &api, &root, row, credentials).await;
    }
    apigw_ok(
        &router,
        case,
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;

    // Each row's own request through the stage.
    for row in rows {
        let answered = invoke(&router, &api, row.path_part, &payload(row)).await;
        assert_eq!(
            answered.status, row.status,
            "case {:?}: expected HTTP {} from the stage, got {} with {:?}",
            row.case,
            row.status,
            answered.status,
            answered.text()
        );
        let document = answered.json();
        match (row.status, row.action) {
            (200, "PutRecordBatch") => {
                assert_eq!(
                    document["FailedPutCount"],
                    json!(0),
                    "case {:?}: expected the batch to report no failed put, got {:?}",
                    row.case,
                    answered.text()
                );
                assert!(
                    document["RequestResponses"][0]["RecordId"]
                        .as_str()
                        .is_some_and(|id| !id.is_empty()),
                    "case {:?}: expected the batch's entry to carry the id the stream stored \
                     it under, got {:?}",
                    row.case,
                    answered.text()
                );
            }
            (200, _) => {
                assert!(
                    document["RecordId"]
                        .as_str()
                        .is_some_and(|id| !id.is_empty()),
                    "case {:?}: expected the id the stream stored the record under, got {:?}",
                    row.case,
                    answered.text()
                );
            }
            (400, _) => {
                // The refusal the stream api words an unauthorized call in, relayed through the
                // integration response that selects the 4xx class.
                assert_eq!(
                    document["__type"],
                    json!("AccessDeniedException"),
                    "case {:?}: expected the class that api names an authorization refusal \
                     by, got {:?}",
                    row.case,
                    answered.text()
                );
                let message = document["Message"].as_str().unwrap_or_default();
                for expected in [
                    "firehose:PutRecord",
                    &format!(
                        "arn:aws:firehose:{REGION}:{}:deliverystream/{STREAM}",
                        engine::emulator_account_id()
                    ),
                ] {
                    assert!(
                        message.contains(expected),
                        "case {:?}: expected the refusal to name {expected:?}, got {message:?}",
                        row.case
                    );
                }
            }
            _ => {
                // An integration that could not be performed at all: the api's own
                // `API_CONFIGURATION_ERROR` gateway response, which carries no backend body.
                assert_eq!(
                    document,
                    json!({ "message": "Internal server error" }),
                    "case {:?}: expected the api's configuration-error response, got {:?}",
                    row.case,
                    answered.text()
                );
            }
        }
    }

    // What the stream accepted reaches its Amazon S3 destination on the next turn of the
    // buffer's own interval, with no further Firehose call: the body each answered row posted
    // is in the bucket, and nothing a refused row posted is.
    let deadline = Instant::now() + BUDGET;
    loop {
        let whole = delivered(&router).await;
        let missing: Vec<&str> = rows
            .iter()
            .filter(|row| row.delivered && !whole.contains(row.marker))
            .map(|row| row.marker)
            .collect();
        if missing.is_empty() {
            for row in rows.iter().filter(|row| !row.delivered) {
                assert!(
                    !whole.contains(row.marker),
                    "case {:?}: a call that was refused stores no record, yet {:?} is in the \
                     destination: {whole:?}",
                    row.case,
                    row.marker
                );
            }
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: every answered row's body reaches the stream's destination; \
             {missing:?} never arrived, the destination holds {whole:?}"
        );
        tokio::time::sleep(POLL).await;
    }

    // `Record$Data` is a required member, so a record carrying none is refused outright and
    // nothing is stored for it.
    let refused = firehose(
        &router,
        "PutRecord",
        json!({ "DeliveryStreamName": STREAM, "Record": {} }),
    )
    .await;
    assert_eq!(
        refused.status,
        400,
        "case {case:?}: a record carrying no Data is refused, got {} with {:?}",
        refused.status,
        refused.text()
    );
    assert!(
        refused.json().get("RecordId").is_none(),
        "case {case:?}: a refused record is stored under no id, got {:?}",
        refused.text()
    );
}
