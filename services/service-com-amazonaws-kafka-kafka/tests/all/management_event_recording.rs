// SPDX-License-Identifier: CC0-1.0

//! What this service RECORDS of the calls it serves: the management events CloudTrail's
//! `LookupEvents` reports for Amazon MSK.
//!
//! RULE: every control-plane call an account's API serves is a management event of that
//! service's own event source, recorded in the account's event history whether or not a trail
//! exists — a call the service served and a call its handler refused alike — each carrying the
//! operation's modelled name, the Region the call was signed for, the account it was served
//! for, the operation's own `readOnly`, the parameters it was dispatched with, what a mutating
//! call answered, and, for a refusal, the error code and the sentence the caller was answered
//! with.
//!
//! The rows span what the rule generalises over: which operation was called (a create, two
//! listings, a read of one resource, a read of one revision of it, a change naming a resource
//! in its body, a delete), the two outcomes a call can have, and the two kinds of call — one
//! that only REPORTS what the account holds and one that CHANGES it.
//!
//! A record reports a call's parameters in the form the REQUEST carried them: a member this
//! service's wire binds to a non-greedy URI path label travels percent-encoded over RFC 3986's
//! unreserved set, so that is the form its record carries, while a member carried in the body
//! is recorded as the caller wrote it.
//!
//! Every call goes over the wire through the shared router harness exactly as a client's
//! would, and the records are read back out of the SHARED log in the engine the service was
//! mounted on: the one store CloudTrail's `LookupEvents` reports.

use serde_json::{json, Value};
use service_common::management_events::{ManagementEvent, ManagementEventLog};

use super::kafka_harness::{http_label, pct, Emulator, ACCOUNT, REGION};

/// The `eventSource` CloudTrail stamps on a management event of this service, spelled here
/// independently of the crate under test.
const EVENT_SOURCE: &str = "kafka.amazonaws.com";

/// The configuration every row below addresses.
const NAME: &str = "audited-configuration";

/// A `server.properties` body this service stores as submitted.
const PROPERTIES: &[u8] = b"auto.create.topics.enable=true\n";

/// A well-formed configuration ARN of this Region that was never minted, for the rows whose
/// call the handler refuses.
fn never_minted() -> String {
    format!(
        "arn:aws:kafka:{REGION}:{ACCOUNT}:configuration/never-minted/\
         11111111-2222-3333-4444-555555555555-1"
    )
}

/// Every record the shared log holds, oldest first.
fn recorded(aws: &Emulator) -> Vec<ManagementEvent> {
    let log = aws.engine.state::<ManagementEventLog>();
    let guard = log.lock();
    guard.iter().cloned().collect()
}

/// One call under test and what its record must carry.
struct Audited {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    /// The operation's modelled name, which is the record's `eventName`.
    operation: &'static str,
    /// The HTTP status the caller must see.
    status: u16,
    /// The event's `readOnly`: the operation's own property, whatever the call answered.
    read_only: bool,
    /// The `errorCode` the record must carry, and `None` for a call that was served.
    error_code: Option<&'static str>,
    /// `(pointer, value)` pairs the record's `requestParameters` must hold.
    parameters: Vec<(&'static str, Value)>,
    /// `(pointer, value)` pairs its `responseElements` must hold; empty for a call whose
    /// record carries none.
    response: Vec<(&'static str, Value)>,
}

/// Drive one row, assert the caller's own answer, and hand back the ONE record the call
/// appended to the account's log together with the body the caller was answered with.
async fn served(aws: &Emulator, row: &Audited) -> (Value, Value) {
    let before = recorded(aws).len();
    let reply = aws
        .call(row.method, &row.uri, row.body.clone())
        .await;
    assert_eq!(
        reply.status, row.status,
        "case {:?}: expected HTTP {}, got {} {}",
        row.case, row.status, reply.status, reply.body
    );
    let after = recorded(aws);
    assert_eq!(
        after.len(),
        before + 1,
        "case {:?}: expected the served call to append exactly one management event, got {} new \
         records",
        row.case,
        after.len() - before
    );
    let record = after
        .last()
        .expect("the log holds the record just appended")
        .to_cloudtrail_event_json();
    (record, reply.body)
}

/// RULE: every control-plane call this service serves — served and refused alike — is a
/// management event of `kafka.amazonaws.com` in the account's event history, carrying the
/// operation's name, the Region and account the call was served for, the operation's own
/// `readOnly`, the parameters it was dispatched with, what a mutating call answered and, for a
/// refusal, the code and sentence the caller was answered with.
#[tokio::test]
async fn every_control_plane_call_is_recorded_as_a_management_event() {
    let aws = Emulator::new();
    let absent = never_minted();
    let create_body = json!({
        "name": NAME,
        "serverProperties": ::aws_smithy_types::base64::encode(PROPERTIES),
    });

    // The rows that need no minted ARN: the create, the create of a name already taken, and the
    // two listings — one over this service's configurations and one over the Apache Kafka
    // versions it publishes, which names no resource at all.
    let first_rows = vec![
        Audited {
            case: "a create the service served",
            method: "POST",
            uri: "/v1/configurations".to_string(),
            body: Some(create_body.clone()),
            operation: "CreateConfiguration",
            status: 200,
            read_only: false,
            error_code: None,
            parameters: vec![("/name", json!(NAME))],
            response: vec![("/name", json!(NAME))],
        },
        Audited {
            case: "a create of a name already taken, which the handler refused",
            method: "POST",
            uri: "/v1/configurations".to_string(),
            body: Some(create_body.clone()),
            operation: "CreateConfiguration",
            status: 409,
            read_only: false,
            error_code: Some("ConflictException"),
            parameters: vec![("/name", json!(NAME))],
            response: Vec::new(),
        },
        Audited {
            case: "a listing of this account's configurations",
            method: "GET",
            uri: "/v1/configurations".to_string(),
            body: None,
            operation: "ListConfigurations",
            status: 200,
            read_only: true,
            error_code: None,
            parameters: Vec::new(),
            response: Vec::new(),
        },
        Audited {
            case: "a listing that names no resource",
            method: "GET",
            uri: "/v1/kafka-versions".to_string(),
            body: None,
            operation: "ListKafkaVersions",
            status: 200,
            read_only: true,
            error_code: None,
            parameters: Vec::new(),
            response: Vec::new(),
        },
    ];

    let mut minted = String::new();
    for row in &first_rows {
        let (record, answered) = served(&aws, row).await;
        assert_record(row, &record, &answered);
        if row.case == first_rows[0].case && minted.is_empty() {
            minted = answered["arn"]
                .as_str()
                .expect("the served create answers the ARN it minted")
                .to_string();
            // The ARN the create ANSWERED is the one its record reports, which is the join a
            // reader of the trail makes from an event back to the resource it created.
            assert_eq!(
                record.pointer("/responseElements/arn"),
                Some(&json!(minted)),
                "case {:?}: expected the record to report the minted ARN, got {record}",
                row.case
            );
        }
    }

    // The rows addressing the configuration the create minted, and the same calls on an ARN
    // this account holds nothing for. A member the model binds to the URI PATH is recorded as
    // the request carried it, percent-encoded over the unreserved set; a member carried in the
    // BODY is recorded as it was written, and a numbered label as the number it is.
    let absent_cluster = format!(
        "arn:aws:kafka:{REGION}:{ACCOUNT}:cluster/never-minted/\
         11111111-2222-3333-4444-555555555555-2"
    );
    let later_rows = vec![
        Audited {
            case: "a read of one configuration",
            method: "GET",
            uri: format!("/v1/configurations/{}", pct(&minted)),
            body: None,
            operation: "DescribeConfiguration",
            status: 200,
            read_only: true,
            error_code: None,
            parameters: vec![("/arn", json!(http_label(&minted)))],
            response: Vec::new(),
        },
        Audited {
            case: "a read of one revision of that configuration",
            method: "GET",
            uri: format!("/v1/configurations/{}/revisions/1", pct(&minted)),
            body: None,
            operation: "DescribeConfigurationRevision",
            status: 200,
            read_only: true,
            error_code: None,
            parameters: vec![
                ("/arn", json!(http_label(&minted))),
                // A numbered label is a number in the record, not an encoded string.
                ("/revision", json!(1)),
            ],
            response: Vec::new(),
        },
        Audited {
            case: "a read of an ARN this account holds nothing for",
            method: "GET",
            uri: format!("/v1/configurations/{}", pct(&absent)),
            body: None,
            operation: "DescribeConfiguration",
            status: 400,
            read_only: true,
            error_code: Some("BadRequestException"),
            parameters: vec![("/arn", json!(http_label(&absent)))],
            response: Vec::new(),
        },
        Audited {
            case: "a change naming one configuration in its body",
            method: "PUT",
            uri: format!("/v1/clusters/{}/configuration", pct(&absent_cluster)),
            body: Some(json!({
                "currentVersion": "K3AEGXETSR30VB",
                "configurationInfo": { "arn": minted, "revision": 1 },
            })),
            operation: "UpdateClusterConfiguration",
            status: 404,
            read_only: false,
            error_code: Some("NotFoundException"),
            parameters: vec![
                ("/clusterArn", json!(http_label(&absent_cluster))),
                // Carried in the body, so recorded exactly as the caller wrote it.
                ("/configurationInfo/arn", json!(minted)),
            ],
            response: Vec::new(),
        },
        Audited {
            case: "a delete of an ARN this account holds nothing for",
            method: "DELETE",
            uri: format!("/v1/configurations/{}", pct(&absent)),
            body: None,
            operation: "DeleteConfiguration",
            status: 400,
            read_only: false,
            error_code: Some("BadRequestException"),
            parameters: vec![("/arn", json!(http_label(&absent)))],
            response: Vec::new(),
        },
        Audited {
            case: "a delete the service accepted",
            method: "DELETE",
            uri: format!("/v1/configurations/{}", pct(&minted)),
            body: None,
            operation: "DeleteConfiguration",
            status: 200,
            read_only: false,
            error_code: None,
            parameters: vec![("/arn", json!(http_label(&minted)))],
            // What the call ANSWERED, which is the resource's own ARN as the API reports it.
            response: vec![("/arn", json!(minted))],
        },
    ];
    for row in &later_rows {
        let (record, answered) = served(&aws, row).await;
        assert_record(row, &record, &answered);
    }
}

/// Assert one row's record carries what the rule says it must.
fn assert_record(row: &Audited, record: &Value, answered: &Value) {
    assert_eq!(
        (
            record.get("eventName"),
            record.get("eventSource"),
            record.get("awsRegion"),
            record.get("readOnly"),
            record.get("recipientAccountId"),
        ),
        (
            Some(&json!(row.operation)),
            Some(&json!(EVENT_SOURCE)),
            Some(&json!(REGION)),
            Some(&json!(row.read_only)),
            Some(&json!(ACCOUNT)),
        ),
        "case {:?}: expected this call's own record, got {record}",
        row.case
    );
    assert_eq!(
        record.get("errorCode"),
        row.error_code.map(|code| json!(code)).as_ref(),
        "case {:?}: expected errorCode {:?}, got {record}",
        row.case,
        row.error_code
    );
    if row.error_code.is_some() {
        // The sentence a record carries is the one the CALLER was answered with, byte for byte.
        let caller_saw = answered
            .get("message")
            .or_else(|| answered.get("Message"))
            .and_then(Value::as_str);
        assert_eq!(
            record.get("errorMessage").and_then(Value::as_str),
            caller_saw,
            "case {:?}: expected the caller's own message {caller_saw:?}, got {record}",
            row.case
        );
    }
    for (pointer, expected) in &row.parameters {
        assert_eq!(
            record.pointer(&format!("/requestParameters{pointer}")),
            Some(expected),
            "case {:?}: expected requestParameters{pointer} to be {expected}, got {record}",
            row.case
        );
    }
    if row.response.is_empty() {
        assert_eq!(
            record.get("responseElements"),
            Some(&Value::Null),
            "case {:?}: expected no responseElements, got {record}",
            row.case
        );
    } else {
        for (pointer, expected) in &row.response {
            assert_eq!(
                record.pointer(&format!("/responseElements{pointer}")),
                Some(expected),
                "case {:?}: expected responseElements{pointer} to be {expected}, got {record}",
                row.case
            );
        }
    }
}
