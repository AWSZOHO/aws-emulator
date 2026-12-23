// SPDX-License-Identifier: CC0-1.0

//! What the NETWORK-PATH condition keys say about a delivery EventBridge makes to a
//! rule's Amazon SQS target, end to end over the wire (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: AWSEvents.<Operation>`) through the real `MultiServiceRouter` with
//! Amazon SQS beside EventBridge on one engine, so each row is read where a consumer
//! reads it: on the queue the rule targets.
//!
//! The RULE asserted here: **a target invocation is a call this service makes on
//! behalf of a rule, not a call a client made over a network path of its own, so AWS
//! fills none of the global keys that name where a request came FROM — `aws:SourceIp`,
//! `aws:VpcSourceIp`, `aws:SourceVpc`, `aws:SourceVpce` (IAM User Guide, "AWS global
//! condition context keys"). The invocation carries NO VALUE for them, and that
//! absence is known rather than unmodelled, so a clause written over one of them is
//! DECIDED by IAM's own absence rule: a positive comparison over a key the request
//! carries no value for does not hold, its negated spelling does, an `…IfExists`
//! spelling does, and `Null` answers the key's absence. A `Deny` scoped to a
//! caller's own address therefore does not apply to the delivery at all — the queue
//! still receives it — while the same document refuses the direct send a client makes
//! from that address.**
//!
//! Why that is the axis worth its own suite: `tests/all/queue_target_policy_authorization.rs`
//! pins which principals, actions, resources and `aws:SourceArn`/`aws:SourceAccount`
//! scopes decide a delivery — every key an invocation DOES carry a value for. None of
//! its rows can see what happens to a clause over a key the invocation carries no value
//! for, which is read fail-closed if the emulator does not model the key: a `Deny` the
//! clause should have switched off then withholds every delivery to that queue.
//!
//! The rows differ along what the rule generalises over: WHICH network-path key the
//! clause reads, which comparison it is written under (the address operators, their
//! negated and `IfExists` spellings, a string comparison, and `Null` either way), and
//! whether the clause sits on the `Deny` or on the grant itself.
//!
//! The harness (the router with EventBridge, Amazon SQS and the services a target lives
//! in on one engine) is `tests/all/target_dispatch.rs`'s.

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::SERVICE_PRINCIPAL;

use crate::target_dispatch::{
    drain, emulator, given_queue_with_policy, given_rule, publish, sqs, DETAIL_TYPE, SOURCE,
};

/// The IAM action a delivery to a queue target performs on that queue.
const SEND_MESSAGE: &str = "sqs:SendMessage";

/// The rule every row publishes through.
const RULE: &str = "network-path-rule";

/// An address range a clause names, from the documentation range reserved for
/// examples, and the VPC route spellings a clause names.
const EXAMPLE_RANGE: &str = "203.0.113.0/24";
const EVERY_ADDRESS: &str = "0.0.0.0/0";
const EXAMPLE_ENDPOINT: &str = "vpce-1a2b3c4d";
const EXAMPLE_VPC: &str = "vpc-11223344556677889";

/// What Amazon SQS answers a caller whose own send a document in force over the queue
/// explicitly denies, where that caller addressed the queue by a url it already holds:
/// its authorization failure, which discloses nothing the caller does not have. Stated
/// here rather than read from an implementation constant, so a wrong answer there
/// cannot make this row pass.
const CALLER_DENIED_STATUS: u16 = 403;
const CALLER_DENIED_CODE: &str = "AccessDeniedException";

/// A statement list wrapped as a policy document.
fn document(statements: Value) -> String {
    json!({ "Version": "2012-10-17", "Statement": statements }).to_string()
}

/// An `Allow` of [`SEND_MESSAGE`] to the EventBridge service principal on `queue_arn`,
/// scoped by `condition` when the row states one.
fn grant(queue_arn: &str, condition: Option<Value>) -> Value {
    let mut statement = json!({
        "Sid": "AllowEventBridge",
        "Effect": "Allow",
        "Principal": {"Service": SERVICE_PRINCIPAL},
        "Action": SEND_MESSAGE,
        "Resource": queue_arn,
    });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    statement
}

/// A `Deny` of [`SEND_MESSAGE`] to every principal on `queue_arn`, scoped by
/// `condition` — the shape a client writes to keep a queue off a network path.
fn deny(queue_arn: &str, condition: Value) -> Value {
    json!({
        "Sid": "DenyOffPath",
        "Effect": "Deny",
        "Principal": "*",
        "Action": SEND_MESSAGE,
        "Resource": queue_arn,
        "Condition": condition,
    })
}

/// One row: the case, the document the queue carries, and whether the delivery
/// arrives.
struct Row {
    case: &'static str,
    policy: Box<dyn Fn(&str) -> String>,
    delivered: bool,
}

/// RULE: a clause over a network-path key is decided against the value the
/// invocation carries for it, which is none.
#[tokio::test]
async fn a_network_path_clause_is_decided_against_the_delivery_carrying_no_such_value() {
    let rows: Vec<Row> = vec![
        Row {
            case: "a deny scoped to one address range",
            policy: Box::new(|arn: &str| {
                document(json!([
                    grant(arn, None),
                    deny(arn, json!({"IpAddress": {"aws:SourceIp": EXAMPLE_RANGE}})),
                ]))
            }),
            delivered: true,
        },
        Row {
            case: "a deny scoped to every address",
            policy: Box::new(|arn: &str| {
                document(json!([
                    grant(arn, None),
                    deny(arn, json!({"IpAddress": {"aws:SourceIp": EVERY_ADDRESS}})),
                ]))
            }),
            delivered: true,
        },
        Row {
            case: "a deny of everything OUTSIDE an address range",
            policy: Box::new(|arn: &str| {
                document(json!([
                    grant(arn, None),
                    deny(arn, json!({"NotIpAddress": {"aws:SourceIp": EXAMPLE_RANGE}})),
                ]))
            }),
            delivered: false,
        },
        Row {
            case: "a deny scoped to an address range where one is carried at all",
            policy: Box::new(|arn: &str| {
                document(json!([
                    grant(arn, None),
                    deny(arn, json!({"IpAddressIfExists": {"aws:SourceIp": EXAMPLE_RANGE}})),
                ]))
            }),
            delivered: false,
        },
        Row {
            case: "a deny conditioned on the address key being absent",
            policy: Box::new(|arn: &str| {
                document(json!([
                    grant(arn, None),
                    deny(arn, json!({"Null": {"aws:SourceIp": "true"}})),
                ]))
            }),
            delivered: false,
        },
        Row {
            case: "a deny conditioned on the address key being present",
            policy: Box::new(|arn: &str| {
                document(json!([
                    grant(arn, None),
                    deny(arn, json!({"Null": {"aws:SourceIp": "false"}})),
                ]))
            }),
            delivered: true,
        },
        Row {
            case: "a deny scoped to an address range inside a VPC",
            policy: Box::new(|arn: &str| {
                document(json!([
                    grant(arn, None),
                    deny(arn, json!({"IpAddress": {"aws:VpcSourceIp": EXAMPLE_RANGE}})),
                ]))
            }),
            delivered: true,
        },
        Row {
            case: "a deny scoped to one VPC endpoint",
            policy: Box::new(|arn: &str| {
                document(json!([
                    grant(arn, None),
                    deny(arn, json!({"StringEquals": {"aws:SourceVpce": EXAMPLE_ENDPOINT}})),
                ]))
            }),
            delivered: true,
        },
        Row {
            case: "a deny of everything outside one VPC",
            policy: Box::new(|arn: &str| {
                document(json!([
                    grant(arn, None),
                    deny(arn, json!({"StringNotEquals": {"aws:SourceVpc": EXAMPLE_VPC}})),
                ]))
            }),
            delivered: false,
        },
        Row {
            case: "a grant scoped to one address range",
            policy: Box::new(|arn: &str| {
                document(json!([grant(
                    arn,
                    Some(json!({"IpAddress": {"aws:SourceIp": EXAMPLE_RANGE}}))
                )]))
            }),
            delivered: false,
        },
        Row {
            case: "a grant scoped to everything outside one address range",
            policy: Box::new(|arn: &str| {
                document(json!([grant(
                    arn,
                    Some(json!({"NotIpAddress": {"aws:SourceIp": EXAMPLE_RANGE}}))
                )]))
            }),
            delivered: true,
        },
        Row {
            case: "a grant scoped to one address range where one is carried at all",
            policy: Box::new(|arn: &str| {
                document(json!([grant(
                    arn,
                    Some(json!({"IpAddressIfExists": {"aws:SourceIp": EXAMPLE_RANGE}}))
                )]))
            }),
            delivered: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let emulator = emulator();
        let case = row.case;
        let policy = row.policy.as_ref() as &dyn Fn(&str) -> String;
        let (url, arn) =
            given_queue_with_policy(&emulator, &format!("network-path-{index}"), Some(policy)).await;
        given_rule(&emulator, RULE, json!([{ "Id": "queue", "Arn": arn }])).await;
        publish(&emulator).await;
        let received = drain(&emulator, &url).await;
        let expected = usize::from(row.delivered);
        assert_eq!(
            received.len(),
            expected,
            "case {case:?}: expected {expected} message(s) on the queue, got {received:?}"
        );
    }
}

/// RULE, as the differential a client observes: ONE document refuses the send that
/// client makes itself and admits the delivery the rule's target is made by this
/// service.
#[tokio::test]
async fn an_address_deny_refuses_the_callers_own_send_and_admits_the_rules_delivery() {
    let emulator = emulator();
    let case = "a deny over every address beside the grant to this service";
    let policy = |arn: &str| {
        document(json!([
            grant(arn, None),
            deny(arn, json!({"IpAddress": {"aws:SourceIp": EVERY_ADDRESS}})),
        ]))
    };
    let (url, arn) =
        given_queue_with_policy(&emulator, "network-path-differential", Some(&policy)).await;
    given_rule(&emulator, RULE, json!([{ "Id": "queue", "Arn": arn }])).await;

    // The client's OWN send, made over the network path the document denies.
    let (status, body) = sqs(
        &emulator,
        "SendMessage",
        &json!({ "QueueUrl": &url, "MessageBody": "sent by the caller" }),
    )
    .await;
    assert_eq!(
        status, CALLER_DENIED_STATUS,
        "case {case:?}: expected the caller's own send to be refused, got {status} {body}"
    );
    assert!(
        body["__type"]
            .as_str()
            .is_some_and(|code| code.ends_with(CALLER_DENIED_CODE)),
        "case {case:?}: expected the refusal {CALLER_DENIED_CODE}, got {body}"
    );

    // The delivery the same document admits, read where the consumer reads it.
    publish(&emulator).await;
    let received = drain(&emulator, &url).await;
    assert_eq!(
        received.len(),
        1,
        "case {case:?}: expected the rule's delivery on the queue, got {received:?}"
    );
    let delivered = received
        .first()
        .and_then(|message| message["Body"].as_str())
        .unwrap_or_default();
    // The one message is the published EVENT, not the send the document refused.
    let envelope: Value = serde_json::from_str(delivered).unwrap_or_else(|error| {
        panic!("case {case:?}: the delivered body is not an envelope ({error}): {delivered:?}")
    });
    assert_eq!(
        envelope["detail-type"],
        json!(DETAIL_TYPE),
        "case {case:?}: expected the delivered envelope to carry the published detail type, got \
         {envelope}"
    );
    assert_eq!(
        envelope["source"],
        json!(SOURCE),
        "case {case:?}: expected the delivered envelope to carry the published source, got \
         {envelope}"
    );
}
