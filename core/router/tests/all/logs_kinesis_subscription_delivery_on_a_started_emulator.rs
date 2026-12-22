// SPDX-License-Identifier: CC0-1.0

//! A CloudWatch Logs subscription filter with a Kinesis data stream destination, driven against
//! the emulator a client STARTS — the built binary, on its own port, with request authentication
//! on, over TLS with SigV4-signed calls.
//!
//! RULE: a `PutSubscriptionFilter` the service serves on a Standard-class log group makes that
//! group's ingestion REACH the filter's destination under the role the filter names — so a client
//! that creates the stream, the delivery role and the group over the wire, configures the filter
//! and then ingests a batch, finds the stream holding what the wiring carried, with nothing of it
//! left to a later call.
//!
//! What is asserted HERE is that the whole wiring SETTLES for a client that drives it: the stream
//! reaching the status it takes records in, the put being served, and the delivery arriving at the
//! destination — each waited for as a CONDITION, on the binary's own multi-thread runtime, where
//! the delivery is handed to a task of its own and nothing of the test process is inside it. That
//! is the claim no in-process suite reaches. Which records the destination holds, what each gzip
//! frame carries, the group classes that refuse the put and the credentials the delivery is made
//! under are spanned row for row by the CloudWatch Logs crate's own suites
//! (`subscription_filter_log_class_delivery`, `subscription_delivery_signed_requests`,
//! `subscription_destination_health_check`), which is why this suite drives ONE scenario rather
//! than a table: the frame's own contents cannot be read here at all, since `core/router` links no
//! decompressor.
//!
//! ONE start is paid for, since starting the binary costs what starting the emulator costs.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::{Started, REGION};

/// The `X-Amz-Target` prefixes of the two JSON wires this suite drives, and the content type they
/// are carried under.
const LOGS_PREFIX: &str = "Logs_20140328";
const KINESIS_PREFIX: &str = "Kinesis_20131202";
const JSON_1_1: &str = "application/x-amz-json-1.1";

/// The IAM query wire's own version.
const IAM_VERSION: &str = "2010-05-08";

/// The estate one start drives: a one-shard stream, the delivery role, and the Standard-class
/// group whose ingestion reaches it.
const STREAM: &str = "started-subscription-destination";
const ROLE: &str = "CWLtoKinesis-started";
const GROUP: &str = "/aws/emulator/started-subscription";
const LOG_STREAM: &str = "started-stream";
const FILTER: &str = "started-filter";

/// The principal a delivery role trusts, and the action a delivery is made under. Source:
/// `PutSubscriptionFilter$roleArn` — "grants CloudWatch Logs permissions to deliver ingested log
/// events to the destination stream".
const SERVICE_PRINCIPAL: &str = "logs.amazonaws.com";
const DELIVERY_ACTION: &str = "kinesis:PutRecord";

/// The status a Kinesis stream takes records in, and the iterator type that reads a shard from its
/// oldest retained record.
const STREAM_ACTIVE: &str = "ACTIVE";
const TRIM_HORIZON: &str = "TRIM_HORIZON";

/// How long a poll loop waits for a state the wiring owes, and how often it looks again.
/// Generous: what is under test is whether the wiring settles at all, never how fast the host is.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// One JSON-wire call that must be served, as its parsed body.
fn served(started: &Started, signing_name: &str, target: &str, body: &Value) -> Value {
    let (status, text) = started.rpc(signing_name, target, JSON_1_1, body);
    assert_eq!(
        status, 200,
        "{target} must be served, got {status} {text}; emulator log: {}",
        started.log()
    );
    serde_json::from_str(&text).unwrap_or_else(|error| {
        if text.trim().is_empty() {
            // An operation that answers no body at all (a Kinesis control call) is served all
            // the same: there is nothing to read, not a document that failed to parse.
            return Value::Null;
        }
        panic!("{target} answers JSON, got {error} for {text}")
    })
}

/// One Kinesis call, looked at again while the shard's own transaction rate refuses it: that
/// refusal is a condition that refills rather than a failure of the case.
fn kinesis(started: &Started, operation: &str, body: &Value) -> Value {
    let target = format!("{KINESIS_PREFIX}.{operation}");
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, text) = started.rpc("kinesis", &target, JSON_1_1, body);
        if status == 200 {
            if text.trim().is_empty() {
                return Value::Null;
            }
            return serde_json::from_str(&text)
                .unwrap_or_else(|error| panic!("{operation} answers JSON, got {error} for {text}"));
        }
        let throttled = text.contains("ProvisionedThroughputExceededException");
        assert!(
            throttled && Instant::now() < deadline,
            "kinesis {operation} {body} must be served, got {status} {text}"
        );
        std::thread::sleep(LOOK_AGAIN);
    }
}

/// One CloudWatch Logs call that must be served.
fn logs(started: &Started, operation: &str, body: &Value) -> Value {
    served(started, "logs", &format!("{LOGS_PREFIX}.{operation}"), body)
}

/// One IAM action over its own query wire, which must be served.
fn iam(started: &Started, action: &str, params: &[(&str, &str)]) {
    let (status, text) = started.form_call("iam", IAM_VERSION, action, params);
    assert_eq!(
        status, 200,
        "IAM {action} must be served, got {status} {text}"
    );
}

/// The ARN of this start's Kinesis stream, and of its delivery role (an IAM ARN carries no
/// Region).
fn stream_arn() -> String {
    engine::emulator_arn("kinesis", REGION, &format!("stream/{STREAM}"))
}

fn role_arn() -> String {
    engine::emulator_arn("iam", "", &format!("role/{ROLE}"))
}

/// The instant an ingested event is stamped with, in epoch milliseconds, which is what a client
/// writing a log event now sends.
fn ingestion_stamp() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the host clock is past the epoch")
            .as_millis(),
    )
    .expect("an epoch millisecond fits")
}

/// The records the one-shard stream holds, read from its oldest retained one.
fn held(started: &Started) -> Vec<Value> {
    let iterator = kinesis(
        started,
        "GetShardIterator",
        &json!({
            "StreamName": STREAM,
            "ShardId": "shardId-000000000000",
            "ShardIteratorType": TRIM_HORIZON,
        }),
    )["ShardIterator"]
        .as_str()
        .expect("GetShardIterator reports an iterator")
        .to_string();
    kinesis(
        started,
        "GetRecords",
        &json!({"ShardIterator": iterator, "Limit": 100}),
    )["Records"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[test]
fn an_ingested_batch_reaches_its_subscription_destination_on_a_started_emulator() {
    let started = Started::start();

    // The destination first, waited for until it reports the status it takes records in.
    kinesis(
        &started,
        "CreateStream",
        &json!({"StreamName": STREAM, "ShardCount": 1}),
    );
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let summary = kinesis(
            &started,
            "DescribeStreamSummary",
            &json!({"StreamName": STREAM}),
        );
        if summary["StreamDescriptionSummary"]["StreamStatus"] == json!(STREAM_ACTIVE) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "expected the stream to report {STREAM_ACTIVE}, got {summary}"
        );
        std::thread::sleep(LOOK_AGAIN);
    }

    // The delivery role: a trust document naming this service, and an inline policy allowing the
    // stream write a delivery is made under.
    iam(
        &started,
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
    iam(
        &started,
        "PutRolePolicy",
        &[
            ("RoleName", ROLE),
            ("PolicyName", "delivery"),
            (
                "PolicyDocument",
                &json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Action": DELIVERY_ACTION,
                        "Resource": stream_arn(),
                    }],
                })
                .to_string(),
            ),
        ],
    );

    // The Standard-class group and the filter that subscribes it to the stream.
    logs(&started, "CreateLogGroup", &json!({"logGroupName": GROUP}));
    logs(
        &started,
        "CreateLogStream",
        &json!({"logGroupName": GROUP, "logStreamName": LOG_STREAM}),
    );
    logs(
        &started,
        "PutSubscriptionFilter",
        &json!({
            "logGroupName": GROUP,
            "filterName": FILTER,
            "filterPattern": "",
            "destinationArn": stream_arn(),
            "roleArn": role_arn(),
        }),
    );
    let stored = logs(
        &started,
        "DescribeSubscriptionFilters",
        &json!({"logGroupName": GROUP}),
    );
    assert_eq!(
        stored["subscriptionFilters"][0]["destinationArn"].as_str(),
        Some(stream_arn().as_str()),
        "the served put must store the destination it named, got {stored}"
    );

    // What the destination held before the ingest is what the put itself wrote to it, so the
    // delivery is judged against that count rather than against an empty stream.
    let before = held(&started).len();

    let ingested = logs(
        &started,
        "PutLogEvents",
        &json!({
            "logGroupName": GROUP,
            "logStreamName": LOG_STREAM,
            "logEvents": [{
                // The ingestion window is not this suite's subject, so the event is stamped at
                // the instant it is sent: an event outside the window the service accepts would
                // be rejected rather than ingested, and nothing would be owed to the
                // destination.
                "timestamp": ingestion_stamp(),
                "message": "a started-binary subscription delivery",
            }],
        }),
    );
    assert_eq!(
        ingested["rejectedLogEventsInfo"],
        Value::Null,
        "the batch must be ingested whole, got {ingested}"
    );

    // The delivery is made on the binary's own runtime, so it is waited for as a CONDITION.
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let delivered = loop {
        let records = held(&started);
        if records.len() > before {
            break records;
        }
        assert!(
            Instant::now() < deadline,
            "expected the ingested batch to reach the stream, which held {} record(s) before the \
             ingest and {} now; emulator log: {}",
            before,
            records.len(),
            started.log()
        );
        std::thread::sleep(LOOK_AGAIN);
    };
    for (at, record) in delivered.iter().enumerate() {
        assert!(
            record["Data"].as_str().is_some_and(|data| !data.is_empty()),
            "the record at {at} carries the framed payload a consumer reads, got {record}"
        );
    }
}
