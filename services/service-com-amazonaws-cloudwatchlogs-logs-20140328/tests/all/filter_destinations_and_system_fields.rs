// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a filter may be configured with: which destination a subscription
//! may deliver to, which role that delivery takes, and which system fields either kind of
//! filter may emit.
//!
//! RULES:
//!
//! * A `destinationArn` is judged by its VENDOR first: a service a subscription delivers to
//!   nothing in is refused naming the operation that cannot work with it and the vendor read
//!   off the ARN, while an ARN of a supported service naming the wrong kind of resource is
//!   refused for the resource it names.
//! * The role a delivery is made under follows from the vendor too, and the pairing runs both
//!   ways: a destination CloudWatch Logs reaches by assuming a role cannot be configured
//!   without one, and a destination it writes to DIRECTLY — a Lambda function, invoked by this
//!   service itself — cannot be configured with one.
//! * The system fields a filter may emit beside the event's own are ONE set, through either
//!   member that takes them, and a list naming anything outside it is refused with the sentence
//!   that lists the supported set.
//! * Every refusal stores nothing: the group holds no filter afterwards.
//!
//! The tables span what the rules generalise over: which vendor the destination ARN names
//! (supported and unsupported), whether the put names a role, which member carries the system
//! fields, and which field of the set — or outside it — the list names.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a response
//! that is not computed from the shared store cannot pass.

use serde_json::{json, Value};

use crate::harness::{Logs, REGION};

/// The code a parameter specified incorrectly is refused with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The system fields a filter may emit. Source: `PutSubscriptionFilter$emitSystemFields` —
/// "Valid values are @aws.account, @aws.region, and @source.log" — spelled in the order the
/// refusal of an unknown one lists them.
const SYSTEM_FIELDS: [&str; 3] = ["@aws.region", "@aws.account", "@source.log"];

/// The sentence a list naming a system field outside that set is refused with: written out
/// here, not read from the crate, so a change of its wording fails this suite.
const INVALID_SYSTEM_FIELDS: &str = "The provided system fields are invalid. \
     The supported system fields are - [@aws.region, @aws.account, @source.log]";

/// The filter every put here configures.
const FILTER: &str = "destination-rules";

/// An ARN of `vendor` naming `resource` in this account and Region.
fn arn(vendor: &str, resource: &str) -> String {
    format!(
        "arn:aws:{vendor}:{REGION}:{}:{resource}",
        engine::emulator_account_id()
    )
}

/// The ARN of the delivery role `role` of this account. An IAM ARN carries no Region.
fn role_arn(role: &str) -> String {
    format!("arn:aws:iam::{}:role/{role}", engine::emulator_account_id())
}

/// The `PutSubscriptionFilter` body for one group, destination and optional role.
fn put_body(group: &str, destination: &str, role: Option<&str>) -> Value {
    let mut body = json!({
        "logGroupName": group,
        "filterName": FILTER,
        "filterPattern": "",
        "destinationArn": destination,
    });
    if let Some(role) = role {
        body["roleArn"] = json!(role);
    }
    body
}

/// The subscription filters `DescribeSubscriptionFilters` reports for `group`.
async fn subscription_filters(logs: &Logs, group: &str) -> Vec<Value> {
    let page = logs
        .ok("DescribeSubscriptionFilters", &json!({"logGroupName": group}))
        .await;
    page.get("subscriptionFilters")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("DescribeSubscriptionFilters reports subscriptionFilters, got {page}"))
        .clone()
}

/// The metric filters `DescribeMetricFilters` reports for `group`.
async fn metric_filters(logs: &Logs, group: &str) -> Vec<Value> {
    let page = logs
        .ok("DescribeMetricFilters", &json!({"logGroupName": group}))
        .await;
    page.get("metricFilters")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("DescribeMetricFilters reports metricFilters, got {page}"))
        .clone()
}

/// RULE: a `destinationArn` naming a service a subscription delivers to nothing in is refused
/// for its VENDOR, naming the operation and that vendor; an ARN of a supported service naming
/// the wrong resource is refused for the resource instead.
#[tokio::test]
async fn an_unsupported_destination_is_refused_for_its_vendor() {
    let logs = Logs::new();
    let group = "unsupported-destinations";
    logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
        .await;
    let role = role_arn("CWLtoTargetRole");

    // (case, the destination ARN, the sentence the refusal states). The vendors a
    // subscription cannot write to at all, then the boundary: a service it CAN write to,
    // named with a resource it delivers to nothing in.
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a topic of the notification service",
            arn("sns", "log-topic"),
            "PutSubscriptionFilter operation cannot work with destinationArn for vendor sns"
                .to_string(),
        ),
        (
            "a queue",
            arn("sqs", "log-queue"),
            "PutSubscriptionFilter operation cannot work with destinationArn for vendor sqs"
                .to_string(),
        ),
        (
            "a bucket, whose ARN names neither Region nor account",
            "arn:aws:s3:::my-bucket".to_string(),
            "PutSubscriptionFilter operation cannot work with destinationArn for vendor s3"
                .to_string(),
        ),
        (
            "a table",
            arn("dynamodb", "table/log-table"),
            "PutSubscriptionFilter operation cannot work with destinationArn for vendor dynamodb"
                .to_string(),
        ),
        (
            "this service's own log group, which is no logical destination",
            arn("logs", &format!("log-group:{group}")),
            "destinationArn must be the ARN of a kinesis, firehose, lambda, logs resource"
                .to_string(),
        ),
    ];

    for (case, destination, says) in rows {
        let (code, said) = logs
            .refusal(
                "PutSubscriptionFilter",
                &put_body(group, &destination, Some(&role)),
            )
            .await;
        assert_eq!(
            code, INVALID_PARAMETER,
            "case {case}: expected {INVALID_PARAMETER}, got {code} ({said})"
        );
        assert_eq!(said, says, "case {case}: expected {says:?}, got {said:?}");
        assert_eq!(
            subscription_filters(&logs, group).await,
            Vec::<Value>::new(),
            "case {case}: a refused put stores nothing"
        );
    }
}

/// RULE: the role pairing runs both ways — a destination reached under an assumed role needs
/// one, and a destination written to directly takes none.
#[tokio::test]
async fn the_role_a_destination_takes_follows_from_its_vendor() {
    let role = role_arn("CWLtoTargetRole");

    // (case, the destination ARN, whether the delivery is made under a role). The two
    // streaming vendors a delivery assumes a role for, and the vendor this service invokes
    // directly.
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "a data stream",
            arn("kinesis", "stream/role-target"),
            true,
        ),
        (
            "a delivery stream",
            arn("firehose", "deliverystream/role-target"),
            true,
        ),
        (
            "a function, which this service invokes itself",
            arn("lambda", "function:log-consumer"),
            false,
        ),
    ];

    for (case, destination, under_a_role) in rows {
        let logs = Logs::new();
        let group = "destination-roles";
        logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
            .await;
        let vendor = destination
            .split(':')
            .nth(2)
            .unwrap_or_else(|| panic!("case {case}: the ARN names its vendor"));

        // The pairing the vendor does NOT take is refused, naming the vendor.
        let (refused_body, says) = if under_a_role {
            (
                put_body(group, &destination, None),
                format!("destinationArn for vendor {vendor} cannot be used without roleArn"),
            )
        } else {
            (
                put_body(group, &destination, Some(&role)),
                format!("destinationArn for vendor {vendor} cannot be used with roleArn"),
            )
        };
        let (code, said) = logs.refusal("PutSubscriptionFilter", &refused_body).await;
        assert_eq!(
            code, INVALID_PARAMETER,
            "case {case}: expected {INVALID_PARAMETER}, got {code} ({said})"
        );
        assert_eq!(said, says, "case {case}: expected {says:?}, got {said:?}");
        assert_eq!(
            subscription_filters(&logs, group).await,
            Vec::<Value>::new(),
            "case {case}: a refused put stores nothing"
        );

        // The pairing it does take is served, and the stored filter reports exactly the
        // destination and role it was configured with.
        let accepted = put_body(group, &destination, under_a_role.then_some(role.as_str()));
        logs.ok("PutSubscriptionFilter", &accepted).await;
        let stored = subscription_filters(&logs, group).await;
        let filter = stored
            .first()
            .unwrap_or_else(|| panic!("case {case}: the put stored a filter, got {stored:?}"));
        assert_eq!(
            filter.get("destinationArn").and_then(Value::as_str),
            Some(destination.as_str()),
            "case {case}: the configured destination is reported, got {filter}"
        );
        assert_eq!(
            filter.get("roleArn").and_then(Value::as_str),
            under_a_role.then_some(role.as_str()),
            "case {case}: the configured role is reported, got {filter}"
        );
    }
}

/// RULE: both members that take system fields are held to one set — every field of it is
/// accepted and read back, and anything outside it is refused with the sentence listing the
/// set.
#[tokio::test]
async fn both_filters_emit_the_same_set_of_system_fields() {
    // (the operation, the member it carries the fields at, the reader's member). One row per
    // member that takes system fields.
    let members: [(&str, &str, &str); 2] = [
        (
            "PutMetricFilter",
            "emitSystemFieldDimensions",
            "emitSystemFieldDimensions",
        ),
        ("PutSubscriptionFilter", "emitSystemFields", "emitSystemFields"),
    ];

    for (operation, member, reported_member) in members {
        let logs = Logs::new();
        let group = "system-fields";
        logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
            .await;
        let base = |fields: &[&str]| -> Value {
            let mut body = if operation == "PutMetricFilter" {
                json!({
                    "logGroupName": group,
                    "filterName": FILTER,
                    "filterPattern": "ERROR",
                    "metricTransformations": [{
                        "metricName": "Errors",
                        "metricNamespace": "SystemFields",
                        "metricValue": "1",
                    }],
                })
            } else {
                put_body(
                    group,
                    &arn("lambda", "function:log-consumer"),
                    None,
                )
            };
            body[member] = json!(fields);
            body
        };

        // Every field of the set on its own, and the whole set at once.
        let mut accepted: Vec<Vec<&str>> = SYSTEM_FIELDS.iter().map(|field| vec![*field]).collect();
        accepted.push(SYSTEM_FIELDS.to_vec());
        for fields in accepted {
            logs.ok(operation, &base(&fields)).await;
            let stored = if operation == "PutMetricFilter" {
                metric_filters(&logs, group).await
            } else {
                subscription_filters(&logs, group).await
            };
            let filter = stored.first().unwrap_or_else(|| {
                panic!("case {operation} {fields:?}: the put stored a filter, got {stored:?}")
            });
            assert_eq!(
                filter.get(reported_member),
                Some(&json!(fields)),
                "case {operation} {fields:?}: the emitted fields are reported, got {filter}"
            );
        }

        // A field nobody publishes, one that only looks like a published one, one published
        // field beside an unpublished one, and the empty name.
        for fields in [
            vec!["@source.host"],
            vec!["@aws.Account"],
            vec![SYSTEM_FIELDS[0], "@aws.principal"],
            vec![""],
        ] {
            let (code, said) = logs.refusal(operation, &base(&fields)).await;
            assert_eq!(
                code, INVALID_PARAMETER,
                "case {operation} {fields:?}: expected {INVALID_PARAMETER}, got {code} ({said})"
            );
            assert_eq!(
                said, INVALID_SYSTEM_FIELDS,
                "case {operation} {fields:?}: expected {INVALID_SYSTEM_FIELDS:?}, got {said:?}"
            );
        }
    }
}
