// SPDX-License-Identifier: CC0-1.0

//! A CloudWatch Logs subscription filter with a Kinesis data stream destination, driven against
//! the emulator a customer STARTS: the built binary, on its own port, with request authentication
//! on, reached over TLS with SigV4-signed calls.
//!
//! RULE: real-time delivery of ingested events is outside the subset of features a log group class
//! other than Standard supports ("the `Standard` log class supports all CloudWatch Logs features",
//! `CreateLogGroup$logGroupClass`), so `PutSubscriptionFilter` on a Standard-class group is served
//! and every batch `PutLogEvents` then ingests into it is delivered to the filter's destination
//! under the role the filter names — while the identical put on a group of any other class is
//! refused with that class's fixed sentence, stores no filter, and leaves the destination with
//! nothing of that group on it however much is ingested into it.
//!
//! The sibling suites drive a router assembled inside the test process:
//! `all/logs_subscription_delivery_role` over every service with authentication off, and the
//! CloudWatch Logs crate's own `subscription_filter_log_class_delivery` and
//! `subscription_delivery_signed_requests` over the envelope's own members. The emulator a client
//! RUNS is a different configuration of the same code: the credentials are verified, each call
//! arrives over its own TLS connection, the fan-out's own write to Kinesis is signed and verified
//! like any other call, and one process serves every one of them. This suite is the one that pins
//! the delivery THERE, so a fan-out that works in-process and not on the started emulator is a
//! failure a test reports rather than one only a client sees. ONE wiring is driven here, since
//! starting the binary costs what starting the emulator costs.
//!
//! The absence of the refused group's events is read BEHIND A BARRIER the destination did take:
//! that group's batch is ingested FIRST and the served group's after it, so once the served
//! group's envelope is on the shard a delivery the refused group owed would already have been
//! made, and its absence is a fact rather than a read taken too early.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::query_wire::form_encode;
use crate::started_emulator::{Started, LOOK_INTERVAL};

/// The Region every call below is signed for, and the one every ARN names.
const REGION: &str = "us-west-2";

/// How long a wait for a condition the emulator owes is given. Generous on purpose: no assertion
/// here is about how fast the host gets there.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// The stream, the role and the filter this suite wires up.
const STREAM: &str = "started-subscription-sink";
const ROLE: &str = "StartedCWLtoKinesis";
const FILTER: &str = "to-kinesis";

/// The two log groups the rule is read over, and the log stream each is ingested into — named
/// apart, so a record on the destination names which group it came from through its partition key
/// alone ("By default, log data is grouped by log stream",
/// `PutSubscriptionFilter$distribution`).
const STANDARD_GROUP: &str = "/aws/emulator/started-standard";
const INFREQUENT_GROUP: &str = "/aws/emulator/started-infrequent";
const STANDARD_LOG_STREAM: &str = "standard-ingestion";
const INFREQUENT_LOG_STREAM: &str = "infrequent-ingestion";

/// The class a log group that supports only a subset of the features is created in, as
/// `CreateLogGroup$logGroupClass` spells it.
const INFREQUENT_ACCESS: &str = "INFREQUENT_ACCESS";

/// How CloudWatch Logs refuses a call asking for a feature the log group's class does not
/// support: the class's own error code and its fixed sentence, which carries nothing of the
/// request. Stated here independently of the crate under test.
const CLASS_REFUSAL_CODE: &str = "ValidationException";
const CLASS_REFUSAL_MESSAGE: &str = "This operation is only supported on the Standard log class.";

/// The status a Kinesis data stream takes records in.
const STREAM_ACTIVE: &str = "ACTIVE";

/// The action the delivery role allows on the destination stream. Source:
/// `PutDestination$roleArn` — "grants CloudWatch Logs permissions to call the Amazon Kinesis
/// PutRecord operation on the destination stream".
const DELIVERY_ACTION: &str = "kinesis:PutRecord";

/// The principal a delivery role trusts, as a client writing one for this service spells it.
const SERVICE_PRINCIPAL: &str = "logs.amazonaws.com";

/// The line each batch carries, which an empty filter pattern selects.
const STANDARD_LINE: &str = "started-emulator standard marker";
const INFREQUENT_LINE: &str = "started-emulator infrequent marker";

/// This suite's own calls on the emulator the shared harness started
/// ([`crate::started_emulator::Started`], which spawns the binary, reads back the files it
/// publishes and signs each request). It reaches the harness's own reads through `Deref`.
struct Suite(Started);

impl ::std::ops::Deref for Suite {
    type Target = Started;

    fn deref(&self) -> &Started {
        &self.0
    }
}

impl Suite {
    /// One signed call on the emulator's one endpoint, answered with its status and body text.
    fn call(&self, signing_name: &str, headers: &[(&str, &str)], body: Vec<u8>) -> (u16, String) {
        let uri = format!("https://127.0.0.1:{}/", self.port());
        let mut request = http::Request::builder().method("POST").uri(uri);
        request = request.header("host", format!("{signing_name}.{REGION}.amazonaws.com"));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let digest = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&body));
        request = request.header("x-amz-content-sha256", digest);
        let request = request.body(body).expect("a well-formed request");
        let signed = self.signed(request, signing_name, REGION);
        let response = self
            .client()
            .execute(signed.try_into().expect("a request reqwest can send"))
            .expect("the emulator answers");
        let status = response.status().as_u16();
        let body = response.text().unwrap_or_default();
        (status, body)
    }

    /// One `X-Amz-Target` RPC call over the awsJson 1.1 wire, parsed as JSON.
    fn rpc(&self, signing_name: &str, target: &str, body: &Value) -> (u16, Value) {
        let (status, text) = self.call(
            signing_name,
            &[
                ("content-type", "application/x-amz-json-1.1"),
                ("x-amz-target", target),
            ],
            body.to_string().into_bytes(),
        );
        let parsed = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One CloudWatch Logs call, as its status and parsed body.
    fn logs(&self, operation: &str, body: &Value) -> (u16, Value) {
        self.rpc("logs", &format!("Logs_20140328.{operation}"), body)
    }

    /// One CloudWatch Logs call that must answer 200.
    fn logs_ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, answered) = self.logs(operation, body);
        assert_eq!(
            status, 200,
            "case {case:?}: logs {operation} must answer 200, got {status} with {answered}; the \
             log:\n{}",
            self.log()
        );
        answered
    }

    /// One Kinesis call that must answer 200.
    fn kinesis(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, answered) = self.rpc("kinesis", &format!("Kinesis_20131202.{operation}"), body);
        assert_eq!(
            status, 200,
            "case {case:?}: kinesis {operation} must answer 200, got {status} with {answered}; \
             the log:\n{}",
            self.log()
        );
        answered
    }

    /// One IAM action over its awsQuery wire, which must answer 200.
    fn iam(&self, case: &str, action: &str, parameters: &[(&str, &str)]) {
        let mut body = format!("Action={action}&Version=2010-05-08");
        for (key, value) in parameters {
            body.push('&');
            body.push_str(&form_encode(key));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let (status, answered) = self.call(
            "iam",
            &[("content-type", "application/x-www-form-urlencoded")],
            body.into_bytes(),
        );
        assert_eq!(
            status, 200,
            "case {case:?}: IAM {action} must answer 200, got {status} with {answered}; the \
             log:\n{}",
            self.log()
        );
    }
}

/// The error code an answered refusal carries, whichever spelling the envelope uses.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .or_else(|| body.get("code"))
        .and_then(Value::as_str)
        .map(|raw| raw.rsplit(['#', '/']).next().unwrap_or(raw).to_string())
        .unwrap_or_default()
}

/// The ARN of this account's Kinesis data stream `stream`, in the Region every call is signed
/// for.
fn stream_arn(stream: &str) -> String {
    format!(
        "arn:aws:kinesis:{REGION}:{}:stream/{stream}",
        engine::emulator_account_id()
    )
}

/// The ARN of this account's IAM role `role`. An IAM ARN carries no Region.
fn role_arn(role: &str) -> String {
    format!("arn:aws:iam::{}:role/{role}", engine::emulator_account_id())
}

/// One identity policy document granting `action` on `resource`.
fn granting(action: &str, resource: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{"Effect": "Allow", "Action": action, "Resource": resource}],
    })
    .to_string()
}

/// The put that configures the filter on `group` against the destination stream, under the
/// delivery role.
fn put(group: &str) -> Value {
    json!({
        "logGroupName": group,
        "filterName": FILTER,
        "filterPattern": "",
        "destinationArn": stream_arn(STREAM),
        "roleArn": role_arn(ROLE),
    })
}

/// One `PutLogEvents` batch of one in-window event.
fn batch(group: &str, log_stream: &str, message: &str) -> Value {
    let timestamp = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("the clock is after the Unix epoch")
            .as_millis(),
    )
    .expect("the epoch milliseconds fit in an i64");
    json!({
        "logGroupName": group,
        "logStreamName": log_stream,
        "logEvents": [{"timestamp": timestamp, "message": message}],
    })
}

/// Create the data stream and wait until it reports the status it takes records in, answering the
/// id of its one shard as `DescribeStream` reports it. The CONDITION is what is waited for rather
/// than a span of the clock: a create arms a transition the emulator's clock owes, and this looks
/// again until the stream reports it has been made.
fn given_stream(emulator: &Suite, case: &str) -> String {
    emulator.kinesis(
        case,
        "CreateStream",
        &json!({"StreamName": STREAM, "ShardCount": 1}),
    );
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = emulator.kinesis(case, "DescribeStream", &json!({"StreamName": STREAM}));
        let description = &described["StreamDescription"];
        if description["StreamStatus"].as_str() == Some(STREAM_ACTIVE) {
            return description["Shards"][0]["ShardId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: an active stream reports a shard, got {described}")
                })
                .to_string();
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: the stream never reported {STREAM_ACTIVE}, last read {described}; the \
             log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK_INTERVAL);
    }
}

/// The delivery role, as the recorded flow creates one: IAM holds it with a trust document naming
/// this service and an inline policy allowing the stream write a delivery is made under.
fn given_delivery_role(emulator: &Suite, case: &str) {
    emulator.iam(
        case,
        "CreateRole",
        &[
            ("RoleName", ROLE),
            (
                "AssumeRolePolicyDocument",
                &json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": {"Service": SERVICE_PRINCIPAL},
                        "Action": "sts:AssumeRole",
                    }],
                })
                .to_string(),
            ),
        ],
    );
    emulator.iam(
        case,
        "PutRolePolicy",
        &[
            ("RoleName", ROLE),
            ("PolicyName", "delivery"),
            (
                "PolicyDocument",
                &granting(DELIVERY_ACTION, &stream_arn(STREAM)),
            ),
        ],
    );
}

/// The partition key of every record the stream's one shard holds, from its oldest retained one —
/// which is what tells the writes apart without decompressing anything: a put's health check is
/// keyed on the log group it validates the filter for, and an envelope of ingested events on the
/// log stream it came from.
fn delivered_keys(emulator: &Suite, case: &str, shard: &str) -> Vec<String> {
    let iterator = emulator.kinesis(
        case,
        "GetShardIterator",
        &json!({
            "StreamName": STREAM,
            "ShardId": shard,
            "ShardIteratorType": "TRIM_HORIZON",
        }),
    )["ShardIterator"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: GetShardIterator reports an iterator"))
        .to_string();
    let answer = emulator.kinesis(
        case,
        "GetRecords",
        &json!({"ShardIterator": iterator, "Limit": 100}),
    );
    answer["Records"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|record| {
            record["PartitionKey"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// RULE: on the emulator a client starts, a Standard-class group's ingested batch reaches the
/// subscription filter's Kinesis destination, and the identical put on a group of a class the
/// feature is unavailable on is refused with that class's sentence and delivers nothing.
#[test]
fn a_subscription_filter_delivers_to_its_kinesis_destination_on_a_started_emulator() {
    let case = "a Kinesis-destination subscription filter on a started emulator";
    let emulator = Suite(Started::start("emulator-logs-kinesis-subscription"));

    let shard = given_stream(&emulator, case);
    given_delivery_role(&emulator, case);

    emulator.logs_ok(
        case,
        "CreateLogGroup",
        &json!({"logGroupName": STANDARD_GROUP}),
    );
    emulator.logs_ok(
        case,
        "CreateLogGroup",
        &json!({"logGroupName": INFREQUENT_GROUP, "logGroupClass": INFREQUENT_ACCESS}),
    );

    // The served arm: the put is accepted and the group reports the filter it stored.
    emulator.logs_ok(case, "PutSubscriptionFilter", &put(STANDARD_GROUP));
    let described = emulator.logs_ok(
        case,
        "DescribeSubscriptionFilters",
        &json!({"logGroupName": STANDARD_GROUP}),
    );
    assert_eq!(
        described["subscriptionFilters"][0]["filterName"].as_str(),
        Some(FILTER),
        "case {case:?}: the stored filter reads back, got {described}"
    );

    // The refused arm: the identical put on the group of the class the feature is unavailable on
    // carries that class's own code and sentence, and stores no filter.
    let (status, refused) = emulator.logs("PutSubscriptionFilter", &put(INFREQUENT_GROUP));
    assert_eq!(
        status, 400,
        "case {case:?}: the put on the {INFREQUENT_ACCESS} group is refused, got {status} with \
         {refused}; the log:\n{}",
        emulator.log()
    );
    assert_eq!(
        (error_code(&refused).as_str(), refused["message"].as_str()),
        (CLASS_REFUSAL_CODE, Some(CLASS_REFUSAL_MESSAGE)),
        "case {case:?}: expected {CLASS_REFUSAL_CODE} {CLASS_REFUSAL_MESSAGE:?}, got {refused}"
    );
    // That the refused put stored nothing is read where a client reads it: the destination holds
    // no health check for it and no envelope of that group's events, asserted below behind the
    // served group's own envelope. A read of the refused group's filters is not how: a group of
    // that class answers `DescribeSubscriptionFilters` with the same class refusal.

    for (group, log_stream) in [
        (INFREQUENT_GROUP, INFREQUENT_LOG_STREAM),
        (STANDARD_GROUP, STANDARD_LOG_STREAM),
    ] {
        emulator.logs_ok(
            case,
            "CreateLogStream",
            &json!({"logGroupName": group, "logStreamName": log_stream}),
        );
    }
    // The refused group's batch is ingested FIRST, so the served group's envelope is a barrier:
    // once it is on the shard, a delivery the refused group owed would already have been made.
    emulator.logs_ok(
        case,
        "PutLogEvents",
        &batch(INFREQUENT_GROUP, INFREQUENT_LOG_STREAM, INFREQUENT_LINE),
    );
    emulator.logs_ok(
        case,
        "PutLogEvents",
        &batch(STANDARD_GROUP, STANDARD_LOG_STREAM, STANDARD_LINE),
    );

    // The consumer polls for the records the fan-out owes it, which is what a client does: the
    // CONDITION is the delivery itself, never how fast the host gets there.
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    let keys = loop {
        let keys = delivered_keys(&emulator, case, &shard);
        if keys.contains(&STANDARD_LOG_STREAM.to_string()) {
            break keys;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected the batch ingested into the Standard-class group delivered \
             to the destination stream, the shard holds {keys:?}; the log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK_INTERVAL);
    };
    // Exactly the served put's own health check, keyed on the group it validated the filter for,
    // and the served group's one envelope, keyed on the log stream it came from — so nothing of
    // the refused group reached the destination: no health check for its put, and no envelope for
    // what was ingested into it.
    assert_eq!(
        keys,
        vec![STANDARD_GROUP.to_string(), STANDARD_LOG_STREAM.to_string()],
        "case {case:?}: expected the served put's health check and the served group's envelope \
         and nothing else, got {keys:?}; the log:\n{}",
        emulator.log()
    );
}
