// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a delivery's CONFIGURATION and its PAIRING admit.
//!
//! Two rules, each judged through every delivery write that applies it:
//!
//! * a delivery's field delimiter is one the service OFFERS, or none at all:
//!   `allowedFieldDelimiters` is "the valid values that a caller can use as field delimiters
//!   [...] on a delivery that delivers in Plain, W3C, or Raw format", and the offered set is a
//!   tab, a space and a comma — published on every configuration template, whatever receives the
//!   delivery. So a value outside that set names no delimiter a record of this service is
//!   written with, whatever the member's own `@length(0, 5)` admits, and it is refused rather
//!   than stored. The empty value names NO delimiter and is the default a template publishes, so
//!   it is accepted;
//! * a delivery pairs a source with the X-RAY destination only when that source's log type is
//!   vended as traces: that destination "will receive [...] traces" rather than a record this
//!   service renders, and a configuration template carries "the valid and default values that
//!   are used when creating [...] deliveries" of one log type to one kind of destination — so
//!   the log types published for the trace destination are the ones it may be paired with, and a
//!   create pointing any other log type at it asks for a delivery of records to a destination
//!   that receives none.
//!
//! Each table spans what the rule generalises over rather than one request: every delimiter the
//! service offers and values outside that set differing in length and in character, at and past
//! the member's own bound, through the create AND the configuration update; and the pairing over
//! two senders, the log types each sends and the kinds of destination each is published for,
//! with the accepted pairings as rows so a service that refused everything could not pass.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it.

use serde_json::{json, Value};

use crate::harness::{Logs, REGION};

/// The operations under test.
const CREATE: &str = "CreateDelivery";
const UPDATE: &str = "UpdateDeliveryConfiguration";
const GET: &str = "GetDelivery";

/// The code the delivery family answers a request it will not take with: these operations model
/// `ValidationException` and no `InvalidParameterException`
/// (`smithy_query(query="operation",operation="CreateDelivery")`).
const VALIDATION: &str = "ValidationException";

/// The whole message a delimiter the service does not offer is refused with: fixed text for the
/// class, written out here rather than read from the crate.
const INVALID_DELIMITER: &str = "Provided field delimiter is invalid for delivery destination's \
                                type";

/// The whole message a pairing the service publishes no delivery of is refused with: fixed text
/// for the class as well — neither the log type nor the kind of destination appears in it — and
/// written out here rather than read from the crate.
const INVALID_DESTINATION_TYPE: &str =
    "Invalid destination type provided for this resource and log type.";

/// A delivery source over one log group of this account.
async fn log_group_source(logs: &Logs, name: &str, group: &str) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
        .await;
    let (_, group_arn) = logs.group_arns(group).await;
    logs.ok(
        "PutDeliverySource",
        &json!({"name": name, "resourceArn": group_arn, "logType": "INSIGHTS_QUERY_LOGS"}),
    )
    .await;
}

/// A delivery destination over `resource_arn`, answering the destination's own ARN.
async fn delivery_destination(logs: &Logs, name: &str, resource_arn: &str) -> String {
    let answer = logs
        .ok(
            "PutDeliveryDestination",
            &json!({
                "name": name,
                "deliveryDestinationConfiguration": {"destinationResourceArn": resource_arn},
            }),
        )
        .await;
    answer["deliveryDestination"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("a put answers the destination's ARN, got {answer}"))
        .to_string()
}

/// The X-Ray trace destination, which carries no destination resource at all:
/// "deliveryDestinationType is needed for X-Ray trace delivery destinations but not required for
/// other logs delivery destinations" (`PutDeliveryDestination`).
async fn trace_destination(logs: &Logs, name: &str) -> String {
    let answer = logs
        .ok(
            "PutDeliveryDestination",
            &json!({"name": name, "deliveryDestinationType": "XRAY"}),
        )
        .await;
    answer["deliveryDestination"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("a put answers the destination's ARN, got {answer}"))
        .to_string()
}

/// What the service must answer for one field delimiter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Delimiter {
    /// The delivery carries it, and both readers report it.
    Taken,
    /// The write is refused with [`INVALID_DELIMITER`] and the delivery keeps what it had.
    Refused,
    /// The write is refused by the member's own modelled `@length(0, 5)`, which this rule sits
    /// inside: the refusal is the constraint clause rather than this class's sentence.
    RefusedByLength,
}

/// The delimiters, spanning the whole offered set and values outside it differing in length and
/// in character — including one at the member's own `@length` maximum and one past it, so the
/// rule is shown to be the offered SET rather than that bound.
fn delimiters() -> Vec<(&'static str, String, Delimiter)> {
    vec![
        ("the empty delimiter, which names none", String::new(), Delimiter::Taken),
        ("a comma, one of the offered set", ",".to_string(), Delimiter::Taken),
        ("a tab, one of the offered set", "\t".to_string(), Delimiter::Taken),
        ("a space, one of the offered set", " ".to_string(), Delimiter::Taken),
        (
            "a single character outside the offered set",
            "|".to_string(),
            Delimiter::Refused,
        ),
        (
            "a single MULTI-BYTE character outside the offered set",
            "§".to_string(),
            Delimiter::Refused,
        ),
        (
            "two of an offered character, which is not one of them",
            ",,".to_string(),
            Delimiter::Refused,
        ),
        (
            "five characters, the member's own maximum",
            ";;;;;".to_string(),
            Delimiter::Refused,
        ),
        (
            "five characters of a word",
            "comma".to_string(),
            Delimiter::Refused,
        ),
        (
            "six characters, one past the member's maximum",
            ";;;;;;".to_string(),
            Delimiter::RefusedByLength,
        ),
    ]
}

/// The `fieldDelimiter` `GetDelivery` reports for `id`, or `None` when it reports none.
async fn reported_delimiter(logs: &Logs, id: &str) -> Option<String> {
    logs.ok(GET, &json!({"id": id}))
        .await
        .get("delivery")
        .and_then(|delivery| delivery.get("fieldDelimiter"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// `CreateDelivery` stores only a delimiter the service offers, and the delivery it reports is
/// the one `GetDelivery` reports afterwards.
#[tokio::test]
async fn a_create_takes_only_an_offered_field_delimiter() {
    let logs = Logs::new();
    log_group_source(&logs, "delimiters-source", "/delimiters/source").await;
    let destination =
        delivery_destination(&logs, "delimiters-bucket", "arn:aws:s3:::delimiters-bucket").await;

    for (position, (case, delimiter, expected)) in delimiters().into_iter().enumerate() {
        // One create per case, each under its own source so the pair is new every time: the
        // create is idempotent on the (source, destination) pair, which would otherwise answer
        // the delivery an earlier case stored.
        let source = format!("delimiters_{position}");
        log_group_source(&logs, &source, &format!("/delimiters/{source}")).await;
        let body = json!({
            "deliverySourceName": source,
            "deliveryDestinationArn": &destination,
            "fieldDelimiter": delimiter,
        });
        match expected {
            Delimiter::Taken => {
                let answer = logs.ok(CREATE, &body).await;
                let id = answer["delivery"]["id"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: a create answers an id, got {answer}"))
                    .to_string();
                assert_eq!(
                    answer["delivery"]["fieldDelimiter"].as_str(),
                    Some(delimiter.as_str()),
                    "case {case:?}: expected the delimiter the create named, got {answer}"
                );
                assert_eq!(
                    reported_delimiter(&logs, &id).await.as_deref(),
                    Some(delimiter.as_str()),
                    "case {case:?}: the read reports the delimiter the create stored"
                );
            }
            Delimiter::Refused | Delimiter::RefusedByLength => {
                let (code, message) = logs.refusal(CREATE, &body).await;
                assert_eq!(
                    code, VALIDATION,
                    "case {case:?}: expected {VALIDATION}, got {code} {message:?}"
                );
                if expected == Delimiter::Refused {
                    assert_eq!(
                        message, INVALID_DELIMITER,
                        "case {case:?}: expected {INVALID_DELIMITER:?}, got {message:?}"
                    );
                }
                // A refused create stores nothing: the account holds no delivery of the pair.
                let deliveries = logs.ok("DescribeDeliveries", &json!({})).await;
                let stored = deliveries["deliveries"]
                    .as_array()
                    .unwrap_or_else(|| panic!("case {case:?}: a page lists deliveries"))
                    .iter()
                    .any(|delivery| delivery["deliverySourceName"].as_str() == Some(&source));
                assert!(
                    !stored,
                    "case {case:?}: a refused create stores no delivery, got {deliveries}"
                );
            }
        }
    }
}

/// `UpdateDeliveryConfiguration` is held to the same rule, so a delimiter the create refuses
/// cannot reach a delivery through the update either — and the delivery keeps the delimiter it
/// had.
#[tokio::test]
async fn an_update_takes_only_an_offered_field_delimiter() {
    let logs = Logs::new();
    log_group_source(&logs, "update-delimiters", "/delimiters/update").await;
    let destination =
        delivery_destination(&logs, "update-bucket", "arn:aws:s3:::update-bucket").await;
    let created = logs
        .ok(
            CREATE,
            &json!({
                "deliverySourceName": "update-delimiters",
                "deliveryDestinationArn": &destination,
                "fieldDelimiter": ",",
            }),
        )
        .await;
    let id = created["delivery"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("a create answers an id, got {created}"))
        .to_string();

    for (case, delimiter, expected) in delimiters() {
        let held = reported_delimiter(&logs, &id)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the delivery reports a delimiter"));
        let body = json!({"id": &id, "fieldDelimiter": delimiter});
        match expected {
            Delimiter::Taken => {
                logs.ok(UPDATE, &body).await;
                assert_eq!(
                    reported_delimiter(&logs, &id).await.as_deref(),
                    Some(delimiter.as_str()),
                    "case {case:?}: the update stores the delimiter it named"
                );
            }
            Delimiter::Refused | Delimiter::RefusedByLength => {
                let (code, message) = logs.refusal(UPDATE, &body).await;
                assert_eq!(
                    code, VALIDATION,
                    "case {case:?}: expected {VALIDATION}, got {code} {message:?}"
                );
                if expected == Delimiter::Refused {
                    assert_eq!(
                        message, INVALID_DELIMITER,
                        "case {case:?}: expected {INVALID_DELIMITER:?}, got {message:?}"
                    );
                }
                assert_eq!(
                    reported_delimiter(&logs, &id).await,
                    Some(held.clone()),
                    "case {case:?}: a refused update leaves the delimiter the delivery had \
                     ({held:?})"
                );
            }
        }
    }
}

/// One pairing: a sender's resource and log type, and the kind of destination it is pointed at.
struct Pairing {
    /// What the row varies, named in every assertion.
    case: &'static str,
    /// The ARN of the resource the logs come from, of the form its own service writes one in.
    resource_arn: String,
    /// `PutDeliverySource$logType`, one the sending service sends.
    log_type: &'static str,
    /// Whether the destination is the X-Ray trace destination; otherwise a log group of this
    /// account receives the records.
    traces: bool,
    /// Whether the catalogue publishes a delivery of that log type to that kind of destination.
    published: bool,
}

/// The pairings: three senders — one publishing a log type delivered to the destinations that
/// receive RECORDS, one whose traces its sender delivers to the X-RAY trace destination, and one
/// whose traces its sender delivers to the destinations that receive records instead, so the
/// trace destination is not offered for them.
/// Source for every log type: the `logType` member of `PutDeliverySourceRequest`
/// (`smithy_query(query="doc",shape="PutDeliverySourceRequest",member="logType")`).
fn pairings() -> Vec<Pairing> {
    vec![
        Pairing {
            case: "application logs of an AgentCore workload identity to the trace destination",
            resource_arn: format!(
                "arn:aws:bedrock-agentcore:{REGION}:123456789012:workload-identity/wi-1"
            ),
            log_type: "APPLICATION_LOGS",
            traces: true,
            published: false,
        },
        Pairing {
            case: "traces of an EventBridge event bus to the trace destination",
            resource_arn: format!("arn:aws:events:{REGION}:123456789012:event-bus/pairing-bus"),
            log_type: "TRACES",
            traces: true,
            published: true,
        },
        Pairing {
            case: "traces of an AgentCore workload identity to the trace destination",
            resource_arn: format!(
                "arn:aws:bedrock-agentcore:{REGION}:123456789012:workload-identity/wi-2"
            ),
            log_type: "TRACES",
            traces: true,
            // This sender delivers the records of its traces to the destinations that receive
            // records and publishes no X-Ray template, so the pairing is not offered.
            published: false,
        },
        Pairing {
            case: "application logs of an AgentCore workload identity to a log group",
            resource_arn: format!(
                "arn:aws:bedrock-agentcore:{REGION}:123456789012:workload-identity/wi-3"
            ),
            log_type: "APPLICATION_LOGS",
            traces: false,
            published: true,
        },
        Pairing {
            case: "Insights query logs of a log group to the trace destination",
            resource_arn: String::new(),
            log_type: "INSIGHTS_QUERY_LOGS",
            traces: true,
            published: false,
        },
        Pairing {
            case: "Insights query logs of a log group to a log group",
            resource_arn: String::new(),
            log_type: "INSIGHTS_QUERY_LOGS",
            traces: false,
            published: true,
        },
    ]
}

/// A create pairs a source with the trace destination only when that source's log type is
/// vended as traces; a pairing it refuses stores no delivery.
#[tokio::test]
async fn a_create_pairs_a_source_only_with_a_published_kind_of_destination() {
    let logs = Logs::new();
    let traces_destination = trace_destination(&logs, "pairing-traces").await;
    let records_destination = {
        logs.ok("CreateLogGroup", &json!({"logGroupName": "/pairing/destination"}))
            .await;
        let (_, group_arn) = logs.group_arns("/pairing/destination").await;
        delivery_destination(&logs, "pairing-records", &group_arn).await
    };

    for (position, pairing) in pairings().into_iter().enumerate() {
        let source = format!("pairing_source_{position}");
        let resource_arn = if pairing.resource_arn.is_empty() {
            let group = format!("/pairing/source-{position}");
            logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
                .await;
            let (_, group_arn) = logs.group_arns(&group).await;
            group_arn
        } else {
            pairing.resource_arn.clone()
        };
        logs.ok(
            "PutDeliverySource",
            &json!({
                "name": &source,
                "resourceArn": resource_arn,
                "logType": pairing.log_type,
            }),
        )
        .await;

        let destination = if pairing.traces {
            &traces_destination
        } else {
            &records_destination
        };
        let body = json!({
            "deliverySourceName": &source,
            "deliveryDestinationArn": destination,
        });
        let case = pairing.case;
        if pairing.published {
            let answer = logs.ok(CREATE, &body).await;
            let reported = answer["delivery"]["deliveryDestinationType"].as_str();
            let expected = if pairing.traces { "XRAY" } else { "CWL" };
            assert_eq!(
                reported,
                Some(expected),
                "case {case:?}: expected deliveryDestinationType {expected:?}, got {answer}"
            );
        } else {
            let (code, message) = logs.refusal(CREATE, &body).await;
            assert_eq!(
                code, VALIDATION,
                "case {case:?}: expected {VALIDATION}, got {code} {message:?}"
            );
            assert_eq!(
                message, INVALID_DESTINATION_TYPE,
                "case {case:?}: expected {INVALID_DESTINATION_TYPE:?}, got {message:?}"
            );
            let deliveries = logs.ok("DescribeDeliveries", &json!({})).await;
            let stored = deliveries["deliveries"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: a page lists deliveries"))
                .iter()
                .any(|delivery| delivery["deliverySourceName"].as_str() == Some(source.as_str()));
            assert!(
                !stored,
                "case {case:?}: a refused create stores no delivery, got {deliveries}"
            );
        }
    }
}
