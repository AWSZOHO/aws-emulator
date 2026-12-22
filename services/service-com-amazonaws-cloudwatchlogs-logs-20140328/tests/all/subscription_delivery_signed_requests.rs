// SPDX-License-Identifier: CC0-1.0

//! A subscription filter's delivery on a router whose REQUEST AUTHENTICATION IS ON — the way a
//! served emulator answers a client that signs, which is the one place the credential a delivery
//! presents is verified at all.
//!
//! RULE: a write this service makes to another service of the same emulator on a resource's
//! behalf is a request like any other, so it carries a credential that service's own verifier
//! resolves and a signature that verifies under it — which is what makes the write land whether
//! or not requests are authenticated. So a subscription filter configured on a Standard-class log
//! group puts its health check and every envelope its pattern selects on the destination stream
//! under authentication exactly as it does without it, and the log-class gate answers the
//! identical put on a group of a class the feature is unavailable on with that class's refusal and
//! stores nothing.
//!
//! Every other suite in this target drives the router with authentication OFF, so none of them
//! exercises the credential the fan-out signs its delivery with, nor the credential a put's own
//! validation reads IAM and the destination's service under. This suite is that half: the same
//! flow, every request signed with the key pair this process publishes
//! ([`::emulator_server::request_authentication::SigV4Authenticator::for_this_process`]) through
//! this tree's one in-process signer ([`::service_common::in_process_sigv4`]), so a signature the
//! emulator's verifier does not accept fails a case here instead of silently dropping a delivery.
//!
//! The cases differ along what the rule generalises over: the log group CLASS the put names (the
//! documented default and `INFREQUENT_ACCESS`), how many events the batch carries, and which
//! records the destination holds afterwards — the control plane's own health check, the delivery,
//! and nothing at all for the refused group. The refused group's absence is read BEHIND A BARRIER
//! the destination did take (the served group's envelope, ingested after it), so it cannot pass by
//! reading the stream too early.

use std::io::Read;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_kinesis_kinesis_20131202::state::{
    shard_id, SHARD_ITERATOR_TYPE_TRIM_HORIZON, STREAM_ACTIVE,
};

use crate::delivery_identity_authorization::{form_encode, statement};
use crate::delivery_role_trust_spellings::trust;
use crate::harness::{base_ms, error_code, REGION};
use crate::log_group_class_features::{
    CLASS_REFUSAL_CODE, CLASS_REFUSAL_MESSAGE, DELIVERY_CLASS_VENDOR_REFUSAL_CODE,
    DELIVERY_CLASS_VENDOR_REFUSAL_MESSAGE, FULL_FEATURE_CLASS, LOG_GROUP_CLASSES,
    VENDED_DELIVERY_CLASS,
};
use crate::subscription_fan_out::{CONTROL_MESSAGE, DATA_MESSAGE};

/// The awsJson wire CloudWatch Logs and Kinesis speak.
const JSON_1_1: &str = "application/x-amz-json-1.1";

/// The `X-Amz-Target` prefixes of the two services this suite drives over that wire.
const LOGS_PREFIX: &str = "Logs_20140328";
const KINESIS_PREFIX: &str = "Kinesis_20131202";

/// The action a delivery role has to allow for a write to a data stream. Source:
/// `PutDestination$roleArn` — "grants CloudWatch Logs permissions to call the Amazon Kinesis
/// PutRecord operation on the destination stream".
const DELIVERY_ACTION: &str = "kinesis:PutRecord";

/// The principal a delivery role trusts, as a client writing one for this service spells it.
const SERVICE_PRINCIPAL: &str = "logs.amazonaws.com";

/// The class the Infrequent Access log class is spelled as by `CreateLogGroup$logGroupClass`,
/// named here because this suite's second group is created in it.
const INFREQUENT_ACCESS_CLASS: &str = "INFREQUENT_ACCESS";

/// How long a wait for a condition the emulator's clock owes — a stream reporting itself usable,
/// the records a delivery owes — is given, and how often it looks again. Generous on purpose: no
/// case here tests how fast the host gets there, only that the condition holds.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The log stream every batch below is ingested into, and the filter every put configures.
const LOG_STREAM: &str = "ingestion";
const FILTER: &str = "to-kinesis";

/// CloudWatch Logs, Kinesis, IAM and CloudWatch on ONE shared engine, with request
/// authentication ON: every request this suite sends is signed with the key pair this process
/// publishes, and so is every in-process call the services make to each other.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // ON, unlike every other suite in this target — stated here rather than inherited from
        // the process, so what this suite drives is the same whichever way the process was
        // started.
        router.set_request_authentication(true);
        router.register_service(
            service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_kinesis_kinesis_20131202::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
                engine,
            ),
        );
        Self { router }
    }

    /// Send one request SIGNED for `signing_name` with the key pair this process publishes —
    /// the credential the router's own verifier resolves — and answer its status and body text.
    async fn signed(
        &self,
        signing_name: &str,
        content_type: &str,
        target: Option<&str>,
        body: Vec<u8>,
    ) -> (u16, String) {
        let held = ::emulator_server::request_authentication::SigV4Authenticator::for_this_process();
        let mut request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{signing_name}.{REGION}.amazonaws.com/"))
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header("content-type", content_type);
        if let Some(target) = target {
            request = request.header("x-amz-target", target);
        }
        let mut request = request.body(body).expect("a well-formed request");
        ::service_common::in_process_sigv4::sign_in_process_request_as(
            &mut request,
            signing_name,
            REGION,
            &held.access_key_id,
            &held.secret_access_key,
        )
        .await
        .expect("the request signs");
        let (parts, body) = request.into_parts();
        let request = http::Request::from_parts(parts, bytes::Bytes::from(body));
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, String::from_utf8_lossy(response.body()).to_string())
    }

    /// One awsJson1_1 operation of the service `signing_name` serves, as `(status, parsed body)`.
    async fn call(
        &self,
        signing_name: &str,
        prefix: &str,
        operation: &str,
        body: &Value,
    ) -> (u16, Value) {
        let (status, text) = self
            .signed(
                signing_name,
                JSON_1_1,
                Some(&format!("{prefix}.{operation}")),
                serde_json::to_vec(body).expect("the request body serializes"),
            )
            .await;
        let parsed = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One CloudWatch Logs operation that must succeed.
    async fn logs(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, parsed) = self.call("logs", LOGS_PREFIX, operation, body).await;
        assert_eq!(
            status, 200,
            "case {case}: signed logs {operation} must succeed, got {status} {parsed}"
        );
        parsed
    }

    /// One Kinesis operation that must succeed. A shard admits five `GetShardIterator`
    /// transactions a second, so the rate's own refusal is a LOOK AGAIN for the condition of
    /// that rate refilling rather than a failure of the case.
    async fn kinesis(&self, case: &str, operation: &str, body: &Value) -> Value {
        let deadline = Instant::now() + SETTLE_DEADLINE;
        loop {
            let (status, parsed) = self.call("kinesis", KINESIS_PREFIX, operation, body).await;
            if status == 200 {
                return parsed;
            }
            let throttled = parsed["__type"]
                .as_str()
                .is_some_and(|code| code.ends_with("ProvisionedThroughputExceededException"));
            assert!(
                throttled && Instant::now() < deadline,
                "case {case}: signed kinesis {operation} {body} must succeed, got {status} \
                 {parsed}"
            );
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }

    /// One awsQuery IAM action that must succeed.
    async fn iam(&self, case: &str, action: &str, parameters: &[(&str, String)]) {
        let mut body = format!("Action={action}&Version=2010-05-08");
        for (name, value) in parameters {
            body.push('&');
            body.push_str(name);
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let (status, text) = self
            .signed(
                "iam",
                "application/x-www-form-urlencoded",
                None,
                body.into_bytes(),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case}: signed IAM {action} must succeed, got {status} {text}"
        );
    }

    /// A one-shard Kinesis data stream, waited for until it reports the status it takes records
    /// in: the CONDITION is what is waited for, never a span of the clock.
    async fn usable_stream(&self, case: &str, stream: &str) {
        self.kinesis(
            case,
            "CreateStream",
            &json!({"StreamName": stream, "ShardCount": 1}),
        )
        .await;
        let deadline = Instant::now() + SETTLE_DEADLINE;
        loop {
            let summary = self
                .kinesis(case, "DescribeStreamSummary", &json!({"StreamName": stream}))
                .await;
            if summary["StreamDescriptionSummary"]["StreamStatus"] == json!(STREAM_ACTIVE) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "case {case}: expected the stream {stream} to report {STREAM_ACTIVE}, got \
                 {summary}"
            );
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }

    /// Every record the one-shard stream holds, from its oldest retained one: each record's
    /// partition key and the document its gzip frame carries — which is how a consumer of a
    /// subscription destination reads one ("they are Base64 encoded and compressed with the GZIP
    /// format").
    async fn every_envelope(&self, case: &str, stream: &str) -> Vec<(String, Value)> {
        let iterator = self
            .kinesis(
                case,
                "GetShardIterator",
                &json!({
                    "StreamName": stream,
                    "ShardId": shard_id(0),
                    "ShardIteratorType": SHARD_ITERATOR_TYPE_TRIM_HORIZON,
                }),
            )
            .await["ShardIterator"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: GetShardIterator reports an iterator"))
            .to_string();
        let answer = self
            .kinesis(
                case,
                "GetRecords",
                &json!({"ShardIterator": iterator, "Limit": 100}),
            )
            .await;
        answer["Records"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|record| {
                let encoded = record["Data"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case}: a record carries Data, got {record}"));
                let framed = ::aws_smithy_types::base64::decode(encoded).unwrap_or_else(|error| {
                    panic!("case {case}: a record's Data is base64, got {error} for {record}")
                });
                let key = record["PartitionKey"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case}: a record carries a PartitionKey, got {record}")
                    })
                    .to_string();
                (key, gunzip_json(case, &framed))
            })
            .collect()
    }

    /// The envelopes of ingested log events the stream holds, waited for until there are
    /// `expected` of them: a consumer polls for the records a producer owes it, and what is under
    /// test is that they arrive at all.
    async fn await_delivered(
        &self,
        case: &str,
        stream: &str,
        expected: usize,
    ) -> Vec<(String, Value)> {
        let deadline = Instant::now() + SETTLE_DEADLINE;
        loop {
            let delivered: Vec<(String, Value)> = self
                .every_envelope(case, stream)
                .await
                .into_iter()
                .filter(|(_key, envelope)| envelope["messageType"] == json!(DATA_MESSAGE))
                .collect();
            if delivered.len() >= expected {
                return delivered;
            }
            assert!(
                Instant::now() < deadline,
                "case {case}: expected {expected} delivered envelope(s) on {stream} before the \
                 {SETTLE_DEADLINE:?} deadline, last read {delivered:?}"
            );
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }
}

/// The JSON a delivered record's gzip frame carries. A frame that is not gzip, or holds no JSON,
/// fails the case here rather than later: the framing IS part of the rule.
fn gunzip_json(case: &str, framed: &[u8]) -> Value {
    let mut body = Vec::new();
    ::flate2::read::GzDecoder::new(framed)
        .read_to_end(&mut body)
        .unwrap_or_else(|error| {
            panic!("case {case}: a delivered record is a gzip frame, got {error}")
        });
    let text = String::from_utf8(body)
        .unwrap_or_else(|error| panic!("case {case}: the frame holds UTF-8, got {error}"));
    serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("case {case}: the frame holds JSON, got {error} for {text}"))
}

/// The ARN of the Kinesis data stream `stream`, in the Region every call here is signed for.
fn stream_arn(stream: &str) -> String {
    engine::emulator_arn("kinesis", REGION, &format!("stream/{stream}"))
}

/// The ARN of this account's IAM role `role`. An IAM ARN carries no Region.
fn role_arn(role: &str) -> String {
    engine::emulator_arn("iam", "", &format!("role/{role}"))
}

/// The put that configures [`FILTER`] on `group` against the Kinesis stream `stream` under the
/// delivery role `role`.
fn put(group: &str, stream: &str, role: &str) -> Value {
    json!({
        "logGroupName": group,
        "filterName": FILTER,
        "filterPattern": "",
        "destinationArn": stream_arn(stream),
        "roleArn": role_arn(role),
    })
}

/// One `PutLogEvents` batch of `messages`, stamped from `base` — in-window instants, the
/// ingestion window not being this suite's subject.
fn batch(group: &str, messages: &[&str], base: i64) -> Value {
    json!({
        "logGroupName": group,
        "logStreamName": LOG_STREAM,
        "logEvents": messages
            .iter()
            .enumerate()
            .map(|(offset, message)| json!({
                "timestamp": base + i64::try_from(offset).expect("a small offset fits"),
                "message": message,
            }))
            .collect::<Vec<Value>>(),
    })
}

/// The `message` of every event an envelope carries.
fn carried(case: &str, envelope: &Value) -> Vec<String> {
    envelope["logEvents"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|event| {
            event["message"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case}: every delivered event carries a message, got {event}")
                })
                .to_string()
        })
        .collect()
}

/// One row of the class table: what the create names, and what the group it creates ingests.
struct Row {
    /// What the row varies, named in every assertion it makes.
    case: &'static str,
    /// The row's own suffix: its stream, role and log group are all named from it, so no row
    /// can observe another's records.
    name: &'static str,
    /// The `logGroupClass` the create names, or `None` for a create that names none.
    class: Option<&'static str>,
    /// The messages the batch ingested into the group carries. Empty for the class reserved for
    /// vended delivery, which takes no customer write at all.
    messages: &'static [&'static str],
}

impl Row {
    /// The class the created group HOLDS: the one the create named, and the documented default
    /// where it named none (`CreateLogGroup$logGroupClass`: "if you omit this parameter, the
    /// default of `STANDARD` is used"). Derived from the row's own request, so the expectation is
    /// the rule's rather than read back off the service.
    fn held(&self) -> &'static str {
        self.class.unwrap_or(FULL_FEATURE_CLASS)
    }
}

/// The table: the documented default and every value of the model's `LogGroupClass`, over
/// batches of different sizes.
fn rows() -> Vec<Row> {
    let mut rows = vec![Row {
        case: "a create naming no class at all",
        name: "default",
        class: None,
        messages: &["signed default marker"],
    }];
    for (index, class) in LOG_GROUP_CLASSES.iter().enumerate() {
        rows.push(Row {
            case: class,
            name: match index {
                0 => "class-zero",
                1 => "class-one",
                2 => "class-two",
                _ => "class-three",
            },
            class: Some(class),
            messages: if *class == FULL_FEATURE_CLASS {
                // Three events for the Standard class, so what a served filter forwards is a
                // batch rather than the single event the default row writes.
                &["signed one", "signed two", "signed three"]
            } else if *class == VENDED_DELIVERY_CLASS {
                &[]
            } else {
                &["signed marker nothing may deliver"]
            },
        });
    }
    rows
}

/// RULE over the whole class list, every request SIGNED: a subscription filter is configured only
/// on a log group of the class that supports every feature, and only such a group's ingested
/// events reach the destination stream — a put on any other class is refused with that class's
/// fixed sentence and leaves the stream it named with no record of any kind on it.
#[tokio::test]
async fn only_a_standard_class_group_subscribes_and_delivers_when_signed() {
    let aws = Emulator::new();

    for row in rows() {
        let case = row.case;
        let stream = format!("signed-sink-{}", row.name);
        let role = format!("CWLtoKinesis-{}", row.name);
        let group = format!("/aws/emulator/signed-{}", row.name);
        let held = row.held();
        let supported = held == FULL_FEATURE_CLASS;

        aws.usable_stream(case, &stream).await;
        aws.iam(
            case,
            "CreateRole",
            &[
                ("RoleName", role.clone()),
                (
                    "AssumeRolePolicyDocument",
                    trust(
                        "Allow",
                        "sts:AssumeRole",
                        &format!("\"{SERVICE_PRINCIPAL}\""),
                        "",
                    ),
                ),
            ],
        )
        .await;
        aws.iam(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", role.clone()),
                ("PolicyName", "delivery".to_string()),
                (
                    "PolicyDocument",
                    statement("Allow", DELIVERY_ACTION, &stream_arn(&stream)),
                ),
            ],
        )
        .await;

        let mut create = json!({"logGroupName": group});
        if let Some(class) = row.class {
            create["logGroupClass"] = json!(class);
        }
        aws.logs(case, "CreateLogGroup", &create).await;

        let (status, answered) = aws
            .call(
                "logs",
                LOGS_PREFIX,
                "PutSubscriptionFilter",
                &put(&group, &stream, &role),
            )
            .await;
        if supported {
            assert_eq!(
                status, 200,
                "case {case}: a signed put on the {held} class is served, got {status} {answered}"
            );
        } else {
            // The class reserved for vended delivery forwards nothing, so its put is refused
            // for the DESTINATION the request named rather than for the operation.
            let (expected_code, expected_message) = if held == VENDED_DELIVERY_CLASS {
                (
                    DELIVERY_CLASS_VENDOR_REFUSAL_CODE,
                    DELIVERY_CLASS_VENDOR_REFUSAL_MESSAGE,
                )
            } else {
                (CLASS_REFUSAL_CODE, CLASS_REFUSAL_MESSAGE)
            };
            assert_eq!(
                (
                    status,
                    error_code(&answered).as_str(),
                    answered["message"].as_str()
                ),
                (400, expected_code, Some(expected_message)),
                "case {case}: expected 400 {expected_code} {expected_message:?}, got \
                 {status} {answered}"
            );
        }

        if row.messages.is_empty() {
            // The class reserved for vended delivery takes no customer write, so the row has no
            // batch: what it states is that the refused put left the destination untouched.
            let records = aws.every_envelope(case, &stream).await;
            assert!(
                records.is_empty(),
                "case {case}: the refused put wrote nothing to the destination, got {records:?}"
            );
            continue;
        }

        aws.logs(
            case,
            "CreateLogStream",
            &json!({"logGroupName": group, "logStreamName": LOG_STREAM}),
        )
        .await;
        aws.logs(
            case,
            "PutLogEvents",
            &batch(&group, row.messages, base_ms()),
        )
        .await;

        if !supported {
            // Nothing of the group reached the stream: the refused put wrote no health check, and
            // a group holding no filter owes no delivery.
            let records = aws.every_envelope(case, &stream).await;
            assert!(
                records.is_empty(),
                "case {case}: the {held} class group's stream holds no record at all, got \
                 {records:?}"
            );
            continue;
        }

        let delivered = aws.await_delivered(case, &stream, 1).await;
        assert_eq!(
            delivered.len(),
            1,
            "case {case}: the served group's one envelope is delivered, got {delivered:?}"
        );
        let (key, envelope) = &delivered[0];
        assert_eq!(
            key, LOG_STREAM,
            "case {case}: an envelope grouped by log stream is keyed on it, got {key}"
        );
        assert_eq!(
            envelope["logGroup"].as_str(),
            Some(group.as_str()),
            "case {case}: the envelope names the group the events were ingested into, got \
             {envelope}"
        );
        assert_eq!(
            carried(case, envelope),
            row.messages
                .iter()
                .map(|message| (*message).to_string())
                .collect::<Vec<_>>(),
            "case {case}: the envelope carries every ingested message as written, got {envelope}"
        );
    }
}

/// RULE: with request authentication ON, the whole recorded flow is served — the put is
/// configured, its health check reaches the destination, and the batch ingested into the
/// Standard-class group reaches it as one gzip `DATA_MESSAGE` envelope naming that group — while
/// the identical put on an `INFREQUENT_ACCESS` group is refused with the class's own sentence and
/// delivers nothing.
#[tokio::test]
async fn a_signed_flow_configures_a_filter_and_delivers_its_events() {
    let case = "every request signed, one stream, one role, two log group classes";
    let aws = Emulator::new();
    let stream = "signed-sink";
    let role = "CWLtoKinesis-signed";
    let served_group = "/aws/emulator/signed-standard";
    let refused_group = "/aws/emulator/signed-infrequent";

    aws.usable_stream(case, stream).await;

    // The delivery role the recorded flow creates: IAM holds it with a trust document naming this
    // service and an inline policy allowing the stream write a delivery is made under.
    aws.iam(
        case,
        "CreateRole",
        &[
            ("RoleName", role.to_string()),
            (
                "AssumeRolePolicyDocument",
                trust(
                    "Allow",
                    "sts:AssumeRole",
                    &format!("\"{SERVICE_PRINCIPAL}\""),
                    "",
                ),
            ),
        ],
    )
    .await;
    aws.iam(
        case,
        "PutRolePolicy",
        &[
            ("RoleName", role.to_string()),
            ("PolicyName", "delivery".to_string()),
            (
                "PolicyDocument",
                statement("Allow", DELIVERY_ACTION, &stream_arn(stream)),
            ),
        ],
    )
    .await;

    for (group, class) in [
        (served_group, None),
        (refused_group, Some(INFREQUENT_ACCESS_CLASS)),
    ] {
        let mut create = json!({"logGroupName": group});
        if let Some(class) = class {
            create["logGroupClass"] = json!(class);
        }
        aws.logs(case, "CreateLogGroup", &create).await;
        aws.logs(
            case,
            "CreateLogStream",
            &json!({"logGroupName": group, "logStreamName": LOG_STREAM}),
        )
        .await;
    }

    // The put on the Standard-class group is served, and the group reports the filter it stored.
    aws.logs(
        case,
        "PutSubscriptionFilter",
        &put(served_group, stream, role),
    )
    .await;
    let reported = aws
        .logs(
            case,
            "DescribeSubscriptionFilters",
            &json!({"logGroupName": served_group}),
        )
        .await;
    assert_eq!(
        reported["subscriptionFilters"][0]["filterName"].as_str(),
        Some(FILTER),
        "case {case}: the stored filter reads back, got {reported}"
    );

    // The identical put on the group of the class the feature is unavailable on is refused with
    // that class's own sentence, and stores no filter.
    let (status, answered) = aws
        .call(
            "logs",
            LOGS_PREFIX,
            "PutSubscriptionFilter",
            &put(refused_group, stream, role),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case}: the put on the {INFREQUENT_ACCESS_CLASS} group is refused, got {status} \
         {answered}"
    );
    assert_eq!(
        (
            error_code(&answered).as_str(),
            answered["message"].as_str()
        ),
        (CLASS_REFUSAL_CODE, Some(CLASS_REFUSAL_MESSAGE)),
        "case {case}: expected {CLASS_REFUSAL_CODE} {CLASS_REFUSAL_MESSAGE:?}, got {answered}"
    );
    // The refused put stored nothing, which the filter enumeration of that group states: the
    // read reports what the group holds, so it answers an empty list rather than refusing for
    // the class ([`crate::log_group_class_features`]).
    let (status, enumerated) = aws
        .call(
            "logs",
            LOGS_PREFIX,
            "DescribeSubscriptionFilters",
            &json!({"logGroupName": refused_group}),
        )
        .await;
    assert_eq!(
        (
            status,
            enumerated["subscriptionFilters"].as_array().map(Vec::len)
        ),
        (200, Some(0)),
        "case {case}: the enumeration of that group's filters reports none, got {status} \
         {enumerated}"
    );

    // The refused group's batch is ingested FIRST, the served group's after it, so the served
    // envelope is a barrier: once it is on the stream, a delivery the refused group owed would
    // already have been made.
    let base = base_ms();
    let refused_message = "signed infrequent marker";
    let served_messages = ["signed standard one", "signed standard two"];
    aws.logs(
        case,
        "PutLogEvents",
        &batch(refused_group, &[refused_message], base),
    )
    .await;
    aws.logs(
        case,
        "PutLogEvents",
        &batch(served_group, &served_messages, base),
    )
    .await;

    let delivered = aws.await_delivered(case, stream, 1).await;
    assert_eq!(
        delivered.len(),
        1,
        "case {case}: exactly the served group's one envelope is delivered, got {delivered:?}"
    );
    let (key, envelope) = &delivered[0];
    assert_eq!(
        key, LOG_STREAM,
        "case {case}: an envelope grouped by log stream is keyed on it, got {key}"
    );
    assert_eq!(
        envelope["logGroup"].as_str(),
        Some(served_group),
        "case {case}: the envelope names the group the events were ingested into, got {envelope}"
    );
    assert_eq!(
        envelope["owner"].as_str(),
        Some(engine::emulator_account_id()),
        "case {case}: the envelope names the owning account, got {envelope}"
    );
    assert_eq!(
        carried(case, envelope),
        served_messages
            .iter()
            .map(|message| (*message).to_string())
            .collect::<Vec<_>>(),
        "case {case}: the envelope carries every ingested message as written, got {envelope}"
    );

    // So the stream holds the served put's own health check and that one delivery, and nothing of
    // the refused group ever reached it.
    let every = aws.every_envelope(case, stream).await;
    for (_key, envelope) in &every {
        assert_ne!(
            envelope["logGroup"].as_str(),
            Some(refused_group),
            "case {case}: no record names the group whose put was refused, got {envelope}"
        );
        assert!(
            !envelope.to_string().contains(refused_message),
            "case {case}: no record carries what was ingested into the refused group, got \
             {envelope}"
        );
    }
    let control = every
        .iter()
        .filter(|(_key, envelope)| envelope["messageType"] == json!(CONTROL_MESSAGE))
        .count();
    assert_eq!(
        control, 1,
        "case {case}: only the served put's own health check is written to the destination, got \
         {every:?}"
    );
    assert_eq!(
        every.len(),
        2,
        "case {case}: the stream holds that health check and the one delivery, got {every:?}"
    );
}
