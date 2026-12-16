// SPDX-License-Identifier: CC0-1.0

//! A record the destination's data TRANSFORMATION did not place reaches the error output under
//! the error output type, while the records the function did place are delivered.
//!
//! The rule under test: a failed record is written under "a prefix that Firehose evaluates and
//! adds to failed records before writing them to S3" (`ErrorOutputPrefix`), and what that
//! evaluation adds is the error output type — `processing-failed` for every record the
//! destination's data processing did not place, whichever way it failed to place it. A prefix
//! that names `!{firehose:error-output-type}` carries the type where the prefix puts it; one
//! that does not gets it appended as a further segment. So a consumer reading
//! `<ErrorOutputPrefix>processing-failed/` reads the records the transformation refused and
//! nothing else, and the destination's own `Prefix` holds only what the function returned.
//!
//! Only a cross-service suite can ask this end to end: the flow spans Lambda (which RUNS the
//! transformation), IAM (which holds the two roles and decides the write), Firehose (which
//! buffers, transforms and delivers) and Amazon S3 (which holds both objects), mounted on ONE
//! engine exactly as `core/router/src/lib.rs` mounts them; the functions and the roles are
//! deployed by CloudFormation, which is how a handler written out in a suite comes to be
//! invocable at all. The owning crate's own `error_output_type_segment.rs` tables the prefix
//! rule over every `ErrorOutputPrefix` form; this suite is the round trip through a real
//! invocation.
//!
//! The rows differ along what the rule generalises over: HOW the transformation fails to place
//! the record — the function's own run raises, its answer never mentions the record's id, and
//! its answer mentions one id twice — which are three distinct error codes under one output
//! type.
//!
//! Nothing here sleeps a window out or reads the wall clock: each destination is polled until it
//! holds what it is to hold, under a generous deadline whose only job is that the wait
//! terminates.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_metric_stream_exports_to_s3::{cloudformation, send};
use crate::query_wire::{element, elements, outputs_of};

/// The stack that deploys the functions and the roles.
const STACK: &str = "fh-lambda-routing";

/// The bucket every row delivers into, and the two prefixes its destinations name. Neither
/// carries an expression, so each row's error output is where the SERVICE puts it rather than
/// where the prefix says.
const BUCKET: &str = "fh-lambda-routing";
const PREFIX: &str = "landed/";
const ERROR_PREFIX: &str = "refused/";

/// The record every row's producer puts first, which its function places.
const CONTROL: &str = "control-record";

/// The record every row's function then fails to place.
const POISON: &str = "poison-record";

/// How long a stack, a status or a delivery is waited for before a row fails: far longer than
/// the emulator's own spans, so a loaded host delays a row instead of failing it.
const DEADLINE: Duration = Duration::from_secs(120);

/// How often a destination or a status is read while waiting.
const POLL: Duration = Duration::from_millis(100);

/// The `StackStatus` a deployment the template declares correctly settles in.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// Raises for a poisoned payload, answers `Ok` for everything else.
const RAISING: &str = r#"
import base64


def handler(event, context):
    answered = []
    for record in event["records"]:
        payload = base64.b64decode(record["data"])
        if payload.startswith(b"poison-"):
            raise RuntimeError("poisoned record")
        answered.append({
            "recordId": record["recordId"],
            "result": "Ok",
            "data": base64.b64encode(payload).decode("utf-8"),
        })
    return {"records": answered}
"#;

/// Omits the poisoned record's own id from the answer.
const OMITTING: &str = r#"
import base64


def handler(event, context):
    answered = []
    for record in event["records"]:
        payload = base64.b64decode(record["data"])
        if payload.startswith(b"poison-"):
            continue
        answered.append({
            "recordId": record["recordId"],
            "result": "Ok",
            "data": base64.b64encode(payload).decode("utf-8"),
        })
    return {"records": answered}
"#;

/// Answers the poisoned record's id twice.
const REPEATING: &str = r#"
import base64


def handler(event, context):
    answered = []
    for record in event["records"]:
        payload = base64.b64decode(record["data"])
        entry = {
            "recordId": record["recordId"],
            "result": "Ok",
            "data": base64.b64encode(payload).decode("utf-8"),
        }
        answered.append(entry)
        if payload.startswith(b"poison-"):
            answered.append(dict(entry))
    return {"records": answered}
"#;

/// One transformation: how its function fails to place the poisoned record, and the code the
/// error-output document of that record then names.
struct Row {
    case: &'static str,
    /// The first segment of this row's own prefixes, and the stem of its function and stream
    /// names — so one bucket holds every row without one row reading another's objects.
    slug: &'static str,
    /// The handler this row's function runs.
    source: &'static str,
    /// The `errorCode` the error-output document of the record it did not place carries.
    error_code: &'static str,
}

impl Row {
    fn function(&self) -> String {
        format!("fh-{}-fn", self.slug)
    }

    fn stream(&self) -> String {
        format!("fh-{}-stream", self.slug)
    }

    /// Where this row's delivered objects go.
    fn prefix(&self) -> String {
        format!("{PREFIX}{}/", self.slug)
    }

    /// Where the records its transformation did not place go: its own `ErrorOutputPrefix` with
    /// the error output type as a segment of it.
    fn error_prefix(&self) -> String {
        format!("{ERROR_PREFIX}{}/processing-failed/", self.slug)
    }

    /// The `ErrorOutputPrefix` the destination configures, which names no output type of its
    /// own.
    fn configured_error_prefix(&self) -> String {
        format!("{ERROR_PREFIX}{}/", self.slug)
    }
}

/// The transformations under test. Each places the control record and fails to place the
/// poisoned one, so neither answer can be had by a delivery that writes everything it is given
/// or by one that writes nothing.
const ROWS: &[Row] = &[
    Row {
        case: "a transform whose own run raises",
        slug: "raising",
        source: RAISING,
        error_code: "Lambda.FunctionError",
    },
    Row {
        case: "a transform that omits a record id",
        slug: "omitting",
        source: OMITTING,
        error_code: "Lambda.MissingRecordId",
    },
    Row {
        case: "a transform that repeats a record id",
        slug: "repeating",
        source: REPEATING,
        error_code: "Lambda.DuplicatedRecordId",
    },
];

/// The trust policy of the processor execution role: Lambda assumes it, so the service
/// principal has to be able to.
const LAMBDA_TRUST: &str = concat!(
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":"#,
    r#"{"Service":"lambda.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#
);

/// The trust policy of the delivery role: Firehose assumes the role a destination names.
const FIREHOSE_TRUST: &str = concat!(
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":"#,
    r#"{"Service":"firehose.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#
);

/// The delivery policy the delivery role carries: Amazon S3's own writes of the destination
/// bucket, and the invocation of the processors.
fn delivery_document() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Effect": "Allow",
                "Action": [
                    "s3:AbortMultipartUpload",
                    "s3:GetBucketLocation",
                    "s3:GetObject",
                    "s3:ListBucket",
                    "s3:ListBucketMultipartUploads",
                    "s3:PutObject",
                ],
                "Resource": [
                    format!("arn:aws:s3:::{BUCKET}"),
                    format!("arn:aws:s3:::{BUCKET}/*"),
                ],
            },
            {
                "Effect": "Allow",
                "Action": ["lambda:InvokeFunction", "lambda:GetFunctionConfiguration"],
                "Resource": "*",
            },
        ],
    })
}

/// The template: the destination bucket, the two roles, and one function per row, publishing
/// each function's ARN and the delivery role's.
fn template() -> String {
    let mut resources = json!({
        "Bucket": {
            "Type": "AWS::S3::Bucket",
            "Properties": { "BucketName": BUCKET },
        },
        "ProcessorRole": {
            "Type": "AWS::IAM::Role",
            "Properties": { "AssumeRolePolicyDocument": LAMBDA_TRUST },
        },
        "DeliveryRole": {
            "Type": "AWS::IAM::Role",
            "Properties": {
                "AssumeRolePolicyDocument": FIREHOSE_TRUST,
                "Policies": [{
                    "PolicyName": "delivery",
                    "PolicyDocument": delivery_document(),
                }],
            },
        },
    });
    let mut outputs = json!({
        "DeliveryRoleArn": { "Value": { "Fn::GetAtt": ["DeliveryRole", "Arn"] } },
    });
    for row in ROWS {
        resources[format!("Fn{}", row.slug)] = json!({
            "Type": "AWS::Lambda::Function",
            "Properties": {
                "FunctionName": row.function(),
                "Runtime": "python3.12",
                "Handler": "index.handler",
                "Timeout": 20,
                "Role": { "Fn::GetAtt": ["ProcessorRole", "Arn"] },
                "Code": { "ZipFile": row.source },
            },
        });
        outputs[format!("Arn{}", row.slug)] = json!({
            "Value": { "Fn::GetAtt": [format!("Fn{}", row.slug), "Arn"] },
        });
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "Firehose streams transforming their records with a Lambda processor",
        "Resources": resources,
        "Outputs": outputs,
    })
    .to_string()
}

/// The emulator this suite drives: the five services the flow spans, on ONE engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the emulator's concern, not any of these services'.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_firehose_firehose_20150804::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// One Firehose operation over its `awsJson1_1` wire.
async fn firehose(router: &MultiServiceRouter, operation: &str, request: &Value) -> (u16, Value) {
    let (status, body) = send(
        router,
        "firehose",
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("x-amz-target", &format!("Firehose_20150804.{operation}")),
        ],
        request.to_string().into_bytes(),
    )
    .await;
    let parsed = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Every key the destination bucket holds under `prefix`, read through `ListObjectsV2`.
async fn keys_under(router: &MultiServiceRouter, prefix: &str) -> Vec<String> {
    let (status, body) = send(
        router,
        "s3",
        "GET",
        &format!("/{BUCKET}?list-type=2&prefix={prefix}"),
        &[],
        Vec::new(),
    )
    .await;
    let text = String::from_utf8_lossy(&body).to_string();
    assert_eq!(status, 200, "listing {prefix:?}: got {status} {text}");
    let mut keys = elements(&text, "Key");
    keys.sort();
    keys
}

/// Everything the bucket holds under `prefix`, concatenated in key order.
async fn blob(router: &MultiServiceRouter, prefix: &str) -> String {
    let mut whole = String::new();
    for key in keys_under(router, prefix).await {
        let (status, body) = send(
            router,
            "s3",
            "GET",
            &format!("/{BUCKET}/{key}"),
            &[],
            Vec::new(),
        )
        .await;
        assert_eq!(status, 200, "reading {key:?}: got {status}");
        whole.push_str(&String::from_utf8_lossy(&body));
    }
    whole
}

/// Poll `prefix` until its blob holds `expected`.
async fn await_blob(router: &MultiServiceRouter, case: &str, prefix: &str, expected: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let whole = blob(router, prefix).await;
        if whole.contains(expected) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {expected:?} under {prefix:?}, saw {whole:?}; the bucket \
             holds {:?}",
            keys_under(router, "").await
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Put one record on `stream` through Firehose's own wire.
async fn put(router: &MultiServiceRouter, case: &str, stream: &str, data: &str) {
    let (status, answered) = firehose(
        router,
        "PutRecordBatch",
        &json!({
            "DeliveryStreamName": stream,
            "Records": [{ "Data": ::aws_smithy_types::base64::encode(data) }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRecordBatch of {data:?} must be accepted, got {status} {answered}"
    );
    assert_eq!(
        answered["FailedPutCount"],
        json!(0),
        "case {case:?}: expected no failed put, got {answered}"
    );
}

#[tokio::test]
async fn the_transformation_delivers_what_it_placed_and_routes_what_it_did_not() {
    let case = "the deployed pipeline";
    let router = emulator();

    let (status, body) = cloudformation(
        &router,
        "CreateStack",
        &[
            ("StackName", STACK),
            ("TemplateBody", &template()),
            ("Capabilities.member.1", "CAPABILITY_NAMED_IAM"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {body}"
    );

    let deadline = Instant::now() + DEADLINE;
    let described = loop {
        let (status, described) =
            cloudformation(&router, "DescribeStacks", &[("StackName", STACK)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with {described}"
        );
        let reported = element(&described, "StackStatus");
        if reported.ends_with("_COMPLETE") || reported.ends_with("_FAILED") {
            break described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the stack to settle, last saw {reported:?}"
        );
        tokio::time::sleep(POLL).await;
    };
    assert_eq!(
        element(&described, "StackStatus"),
        CREATE_COMPLETE,
        "case {case:?}: expected the stack to reach {CREATE_COMPLETE}, got {described}"
    );
    let published = outputs_of(&described);
    let delivery_role = published
        .get("DeliveryRoleArn")
        .cloned()
        .unwrap_or_default();
    assert!(
        !delivery_role.is_empty(),
        "case {case:?}: expected the stack to publish the delivery role, got {described}"
    );

    // One stream per row, created through Firehose's own wire: each names the function the
    // stack deployed for it, and an `ErrorOutputPrefix` that reports no output type of its own.
    let mut legs: Vec<(&Row, String)> = Vec::new();
    for row in ROWS {
        let function_arn = published
            .get(&format!("Arn{}", row.slug))
            .cloned()
            .unwrap_or_default();
        assert!(
            !function_arn.is_empty(),
            "case {:?}: expected the stack to publish its function's ARN, got {described}",
            row.case
        );
        let (status, answered) = firehose(
            &router,
            "CreateDeliveryStream",
            &json!({
                "DeliveryStreamName": row.stream(),
                "DeliveryStreamType": "DirectPut",
                "ExtendedS3DestinationConfiguration": {
                    "RoleARN": delivery_role,
                    "BucketARN": format!("arn:aws:s3:::{BUCKET}"),
                    "Prefix": row.prefix(),
                    "ErrorOutputPrefix": row.configured_error_prefix(),
                    "CompressionFormat": "UNCOMPRESSED",
                    "ProcessingConfiguration": {
                        "Enabled": true,
                        "Processors": [{
                            "Type": "Lambda",
                            "Parameters": [
                                { "ParameterName": "LambdaArn", "ParameterValue": function_arn },
                            ],
                        }],
                    },
                },
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: CreateDeliveryStream must be accepted, got {status} {answered}",
            row.case
        );
        legs.push((row, function_arn));
    }

    // Each stream is awaited for the ACTIVE status the clock owes it — the condition a put
    // needs — rather than for a span of time.
    for (row, _) in &legs {
        let deadline = Instant::now() + DEADLINE;
        loop {
            let (_, described) = firehose(
                &router,
                "DescribeDeliveryStream",
                &json!({ "DeliveryStreamName": row.stream() }),
            )
            .await;
            if described["DeliveryStreamDescription"]["DeliveryStreamStatus"] == json!("ACTIVE") {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {:?}: expected the stream to reach ACTIVE, last saw {described}",
                row.case
            );
            tokio::time::sleep(POLL).await;
        }
    }

    // The control record: its function places it, so the destination's own prefix receives it.
    for (row, _) in &legs {
        put(&router, row.case, &row.stream(), CONTROL).await;
    }
    for (row, _) in &legs {
        await_blob(&router, row.case, &row.prefix(), CONTROL).await;
    }

    // The poisoned record: its function does not place it, so the error output receives it
    // instead — under the output type, whatever the configured prefix says.
    for (row, _) in &legs {
        put(&router, row.case, &row.stream(), POISON).await;
    }
    for (row, function_arn) in &legs {
        let prefix = row.error_prefix();
        await_blob(&router, row.case, &prefix, row.error_code).await;

        // One JSON document per record the transformation did not place, naming the failure,
        // the function that judged it and the record's own bytes.
        let written = blob(&router, &prefix).await;
        let document: Value =
            serde_json::from_str(written.trim()).unwrap_or_else(|error| {
                panic!(
                    "case {:?}: the error output is one JSON document per record, got {error} \
                     for {written:?}",
                    row.case
                )
            });
        assert_eq!(
            document["errorCode"].as_str(),
            Some(row.error_code),
            "case {:?}: expected errorCode {:?}, got {document}",
            row.case,
            row.error_code
        );
        let raw = document["rawData"].as_str().unwrap_or_default();
        let decoded = ::aws_smithy_types::base64::decode(raw).unwrap_or_else(|error| {
            panic!(
                "case {:?}: rawData is base64, got {error} for {raw:?}",
                row.case
            )
        });
        assert_eq!(
            String::from_utf8_lossy(&decoded),
            POISON,
            "case {:?}: the document carries the record's own bytes, got {document}",
            row.case
        );
        assert_eq!(
            document["lambdaARN"].as_str(),
            Some(function_arn.as_str()),
            "case {:?}: the document names the function that judged the record, got {document}",
            row.case
        );

        // And that record reached no data prefix: the destination's own `Prefix` holds the
        // record its function placed and nothing else.
        let delivered = blob(&router, &row.prefix()).await;
        assert!(
            !delivered.contains(POISON),
            "case {:?}: a record the transformation did not place is delivered nowhere, the \
             data prefix holds {delivered:?}",
            row.case
        );
    }
}
