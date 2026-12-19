// SPDX-License-Identifier: CC0-1.0

//! The alarm-action notification a deployed estate delivers when the force arrives on the
//! `awsQuery` FORM wire, beside the same force on the `awsJson1_0` RPC wire.
//!
//! RULE under test: **a metric alarm whose `StateValue` changes executes the actions configured
//! for the state it moved to, so an SNS topic ARN among them is published the alarm's
//! notification and every confirmed subscription of that topic receives it — decided by the
//! destination topic's own access policy and by nothing else, and in particular not by the WIRE
//! the request that caused the transition arrived on.** CloudWatch's model binds every operation
//! to both an `awsQuery` form body and an `X-Amz-Target` RPC body, so a client whose SDK speaks
//! the form wire (which is what the published CloudWatch clients send) and one that speaks the
//! RPC wire are owed the same transition, the same publish and the same refusal.
//!
//! The rows differ along what the rule generalises over: the WIRE the force is sent on (form,
//! RPC) crossed with the GRANT the deployed topic policy makes (the policy the topic came up
//! with, which permits the publish; a least-privilege document whose action list omits it). The
//! withholding rows are forced FIRST, so a refusal is in the dispatcher's hands before any row
//! that expects a delivery is forced at all, and a row that expects nothing is read only after a
//! row that expects a delivery has observed one and after the withholding alarm's own history
//! item is there — so an empty queue is an absence rather than a delivery still in flight.
//!
//! [`crate::cloudwatch_cfn_alarm_notification_on_a_started_emulator`] pins the same chain for the
//! RPC wire over the estates CloudFormation names and the ones it generates names for; what this
//! suite adds is the wire axis, on the emulator a client STARTS — the built binary, its own port,
//! request authentication on, every call signed.
//!
//! Nothing here waits out a span: each queue is read with a long-polling receive until the
//! notification the row expects has arrived or a generous deadline passes.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::{deployed, output, Started};

/// The service principal SNS performs its delivery to a subscribed queue as, which the queue's
/// own policy has to allow.
const SNS_PRINCIPAL: &str = "sns.amazonaws.com";

/// How the alarm's history words a publish no document allowed, as the recorded `error` carries
/// it: the action that was refused.
const REFUSED_ACTION: &str = "not authorized to perform: SNS:Publish";

/// The API version a CloudWatch form body carries (`version: 2010-08-01` in this service's
/// model), which an `awsQuery` client sends as `Version`.
const CLOUDWATCH_VERSION: &str = "2010-08-01";

/// CloudWatch's RPC wire: the media type its model's `awsJson1_0` declares and the service shape
/// its `X-Amz-Target` names an operation under.
const CLOUDWATCH_JSON: &str = "application/x-amz-json-1.0";
const CLOUDWATCH_TARGET_PREFIX: &str = "GraniteServiceVersion20100801";

/// How long a wait for a delivery or for a history item lasts. Generous: every wait is on the
/// CONDITION, so a loaded host is given room rather than failed.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(120);

/// How often a wait that is not itself a long poll looks again.
const LOOK_INTERVAL: Duration = Duration::from_millis(200);

/// How long one `ReceiveMessage` long-polls, which is what a consumer of such a queue does.
const WAIT_TIME_SECONDS: u32 = 5;

/// The wire one row's force is sent on.
#[derive(Clone, Copy, Debug)]
enum Wire {
    /// The `awsQuery` form body a published CloudWatch client sends.
    Form,
    /// The `X-Amz-Target` RPC body the same model also binds.
    Rpc,
}

/// Force the alarm `name` into `ALARM` over `wire`, which must be accepted with 200.
fn force(emulator: &Started, case: &str, wire: Wire, name: &str, reason: &str) {
    let (status, body) = match wire {
        Wire::Form => emulator.form_call(
            "monitoring",
            CLOUDWATCH_VERSION,
            "SetAlarmState",
            &[
                ("AlarmName", name),
                ("StateValue", "ALARM"),
                ("StateReason", reason),
            ],
        ),
        Wire::Rpc => emulator.rpc(
            "monitoring",
            &format!("{CLOUDWATCH_TARGET_PREFIX}.SetAlarmState"),
            CLOUDWATCH_JSON,
            &json!({"AlarmName": name, "StateValue": "ALARM", "StateReason": reason}),
        ),
    };
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from SetAlarmState on {wire:?}, got {status} with \
         {body}; the log:\n{}",
        emulator.log()
    );
}

/// One Amazon SQS call that must answer 200.
fn sqs(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    let (status, text) = emulator.rpc(
        "sqs",
        &format!("AmazonSQS.{operation}"),
        "application/x-amz-json-1.0",
        body,
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {operation}, got {status} with {text}; the \
         log:\n{}",
        emulator.log()
    );
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// Every alarm notification waiting on the queue at `url`, as the document SNS enveloped, read
/// the way a consumer reads it: one LONG-POLLING receive.
fn arrived(emulator: &Started, case: &str, url: &str) -> Vec<Value> {
    let received = sqs(
        emulator,
        case,
        "ReceiveMessage",
        &json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            "WaitTimeSeconds": WAIT_TIME_SECONDS,
        }),
    );
    received["Messages"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|message| {
            let body = message["Body"].as_str().unwrap_or_default();
            let envelope: Value = serde_json::from_str(body).unwrap_or_else(|error| {
                panic!("case {case:?}: the body is not the SNS envelope ({error}): {body}")
            });
            let inner = envelope["Message"].as_str().unwrap_or_default();
            serde_json::from_str(inner).unwrap_or_else(|error| {
                panic!("case {case:?}: the message is not an alarm notification ({error}): {inner}")
            })
        })
        .collect()
}

/// Look for the notifications on the queue at `url` until `wanted` have arrived or the deadline
/// passes, reading it at least once — so a row expecting NOTHING has really read the queue rather
/// than asserting about a queue nobody looked at.
fn arrived_until(emulator: &Started, case: &str, url: &str, wanted: usize) -> Vec<Value> {
    let giving_up_at = Instant::now() + DELIVERY_DEADLINE;
    let mut held = arrived(emulator, case, url);
    while held.len() < wanted && Instant::now() < giving_up_at {
        held.extend(arrived(emulator, case, url));
    }
    held
}

/// The `HistoryData` document of the newest `Action` item the alarm `name` recorded, once it has
/// recorded one: the record is written as the action completes, so this reads it the way a client
/// polling the history does.
fn settled_action_record(emulator: &Started, case: &str, name: &str) -> Value {
    let giving_up_at = Instant::now() + DELIVERY_DEADLINE;
    loop {
        let (status, text) = emulator.rpc(
            "monitoring",
            &format!("{CLOUDWATCH_TARGET_PREFIX}.DescribeAlarmHistory"),
            CLOUDWATCH_JSON,
            &json!({"AlarmName": name, "HistoryItemType": "Action"}),
        );
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeAlarmHistory, got {status} with \
             {text}; the log:\n{}",
            emulator.log()
        );
        let history: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let data = history["AlarmHistoryItems"][0]["HistoryData"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if let Ok(record) = serde_json::from_str::<Value>(&data) {
            return record;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: the alarm {name} must record the action it executed, got {history}; \
             the log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK_INTERVAL);
    }
}

/// The policy document a withholding row's `AWS::SNS::TopicPolicy` declares: one least-privilege
/// statement whose action list omits the publish, so the only thing it decides is that the
/// publish is not granted. The action names are Amazon SNS's own as a POLICY spells them.
fn least_privilege_document() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "DeclaredByTheStack",
            "Effect": "Allow",
            "Principal": {"AWS": "*"},
            "Action": ["SNS:Subscribe", "SNS:Receive", "SNS:GetTopicAttributes"],
            "Resource": {"Ref": "Topic"},
        }],
    })
}

/// The template a row deploys: a queue, a topic the queue is subscribed to, the queue policy that
/// lets SNS write to it, an alarm whose `AlarmActions` is that topic, and — for a row that
/// declares one — the topic policy that decides the alarm's publish.
fn template(row: &Row) -> String {
    let mut resources = json!({
        "Queue": {"Type": "AWS::SQS::Queue", "Properties": {"QueueName": row.queue()}},
        "Topic": {"Type": "AWS::SNS::Topic", "Properties": {"TopicName": row.topic()}},
        "Subscription": {
            "Type": "AWS::SNS::Subscription",
            "Properties": {
                "TopicArn": {"Ref": "Topic"},
                "Protocol": "sqs",
                "Endpoint": {"Fn::GetAtt": ["Queue", "Arn"]},
            },
        },
        "QueuePolicy": {
            "Type": "AWS::SQS::QueuePolicy",
            "Properties": {
                "Queues": [{"Ref": "Queue"}],
                "PolicyDocument": {
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Sid": "AllowTheTopicToSend",
                        "Effect": "Allow",
                        "Principal": {"Service": SNS_PRINCIPAL},
                        "Action": "sqs:SendMessage",
                        "Resource": {"Fn::GetAtt": ["Queue", "Arn"]},
                    }],
                },
            },
        },
        "Alarm": {
            "Type": "AWS::CloudWatch::Alarm",
            "Properties": {
                "AlarmName": row.alarm(),
                "Namespace": "Started/BehavioralWires",
                "MetricName": "check",
                "Statistic": "Average",
                "Period": 60,
                "EvaluationPeriods": 1,
                "Threshold": 1,
                "ComparisonOperator": "GreaterThanThreshold",
                "TreatMissingData": "notBreaching",
                "AlarmActions": [{"Ref": "Topic"}],
            },
        },
    });
    if row.withholds {
        resources["TopicPolicy"] = json!({
            "Type": "AWS::SNS::TopicPolicy",
            "Properties": {"Topics": [{"Ref": "Topic"}], "PolicyDocument": least_privilege_document()},
        });
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "an alarm, the topic it notifies and the queue subscribed to it",
        "Resources": resources,
        "Outputs": {
            "QueueUrl": {"Value": {"Ref": "Queue"}},
            "TopicArn": {"Value": {"Ref": "Topic"}},
        },
    })
    .to_string()
}

/// One row: the wire its force is sent on, the grant its deployed topic policy makes, and how
/// many notifications its subscribed queue is then owed.
struct Row {
    case: &'static str,
    /// The row's own suffix, so no two rows share a stack, an alarm or a physical name.
    suffix: &'static str,
    wire: Wire,
    /// Whether the stack declares the least-privilege topic policy that withholds the publish.
    withholds: bool,
    /// How many notifications the queue subscribed to the topic receives.
    delivered: usize,
}

impl Row {
    fn stack(&self) -> String {
        format!("wired-alarm-{}", self.suffix)
    }

    fn alarm(&self) -> String {
        format!("wired-alarm-{}-alarm", self.suffix)
    }

    fn queue(&self) -> String {
        format!("wired-alarm-{}-queue", self.suffix)
    }

    fn topic(&self) -> String {
        format!("wired-alarm-{}-topic", self.suffix)
    }
}

/// The rows: each wire with the publish granted, and each wire with it withheld.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a force on the form wire, the topic keeping the policy it came up with",
            suffix: "form-granted",
            wire: Wire::Form,
            withholds: false,
            delivered: 1,
        },
        Row {
            case: "a force on the form wire, the declared topic policy omitting the publish",
            suffix: "form-withheld",
            wire: Wire::Form,
            withholds: true,
            delivered: 0,
        },
        Row {
            case: "a force on the RPC wire, the topic keeping the policy it came up with",
            suffix: "rpc-granted",
            wire: Wire::Rpc,
            withholds: false,
            delivered: 1,
        },
        Row {
            case: "a force on the RPC wire, the declared topic policy omitting the publish",
            suffix: "rpc-withheld",
            wire: Wire::Rpc,
            withholds: true,
            delivered: 0,
        },
    ]
}

/// What one row's deployment published: the queue a notification would arrive on, and the topic
/// the alarm's action names.
struct Deployed {
    queue_url: String,
    topic_arn: String,
}

/// RULE: a deployed alarm forced into `ALARM` publishes its notification to the topic its
/// `AlarmActions` names, which the subscribed queue receives, whichever wire the force arrived
/// on — and a topic whose declared policy withholds the publish delivers nothing on either wire
/// and says so in the alarm's history.
#[test]
fn a_deployed_alarm_forced_on_either_wire_notifies_its_subscribed_queue() {
    let emulator = Started::start();
    let rows = rows();

    // Every row's estate is deployed first, so each row's alarm is forced with every other row's
    // estate already standing — the position a client that deploys a control stack and a
    // restricted one beside it is in.
    let mut published: Vec<Deployed> = Vec::new();
    for row in &rows {
        let outputs = deployed(&emulator, row.case, &row.stack(), &template(row));
        published.push(Deployed {
            queue_url: output(&outputs, row.case, "QueueUrl"),
            topic_arn: output(&outputs, row.case, "TopicArn"),
        });
    }

    // The withholding rows are forced FIRST, so a refusal taken for one alarm is in the
    // dispatcher's hands before any row that expects a delivery is forced at all.
    let forced_first = rows.iter().filter(|row| row.withholds);
    let forced_after = rows.iter().filter(|row| !row.withholds);
    for row in forced_first.chain(forced_after) {
        force(
            &emulator,
            row.case,
            row.wire,
            &row.alarm(),
            "forced by the wire-axis suite",
        );
    }

    // The rows that expect a delivery are read first: their notification is the barrier that
    // makes a row expecting nothing an absence rather than a delivery still in flight.
    let delivering = rows.iter().zip(&published).filter(|(row, _)| row.delivered > 0);
    let withholding = rows.iter().zip(&published).filter(|(row, _)| row.delivered == 0);
    for (row, estate) in delivering.chain(withholding) {
        let case = row.case;
        // The alarm's own account of the action comes first either way: the dispatcher has
        // executed (or refused) this action by the time the item exists.
        let record = settled_action_record(&emulator, case, &row.alarm());
        let held = arrived_until(&emulator, case, &estate.queue_url, row.delivered);
        assert_eq!(
            held.len(),
            row.delivered,
            "case {case:?}: expected {} notification(s) on the subscribed queue, got {held:?}; \
             the log:\n{}",
            row.delivered,
            emulator.log()
        );
        for notification in &held {
            assert_eq!(
                (
                    notification["AlarmName"].as_str(),
                    notification["NewStateValue"].as_str(),
                ),
                (Some(row.alarm().as_str()), Some("ALARM")),
                "case {case:?}: the notification must name the alarm that produced it and the \
                 state it moved to, got {notification}"
            );
        }
        if row.delivered > 0 {
            assert_eq!(
                record["actionState"].as_str(),
                Some("Succeeded"),
                "case {case:?}: an executed action is recorded as Succeeded, got {record}"
            );
            continue;
        }
        // Nothing arrived, and the alarm's own history says WHY: the publish was refused for this
        // service principal on this topic, so a client can tell a withheld notification from one
        // that was never owed.
        assert_eq!(
            record["actionState"].as_str(),
            Some("Failed"),
            "case {case:?}: a withheld action is recorded as Failed, got {record}"
        );
        let error = record["error"].as_str().unwrap_or_default();
        assert!(
            error.contains(REFUSED_ACTION) && error.contains(&estate.topic_arn),
            "case {case:?}: the recorded error must name the refused publish and the topic {:?}, \
             got {error:?}",
            estate.topic_arn
        );
    }
}
