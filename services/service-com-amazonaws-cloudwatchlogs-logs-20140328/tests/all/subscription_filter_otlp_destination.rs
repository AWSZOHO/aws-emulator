// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the destination a subscription filter names: an `otlpDestination`
//! endpoint configuration, or a `destinationArn`.
//!
//! RULE: a subscription filter names exactly one destination — "you must specify exactly one
//! of `destinationArn` and `otlpDestination`" — so a put naming both is refused as the
//! exclusive pair it is and a put naming neither as the pair one of which is required, each in
//! this service's own sentence for that class (`src/state/parameter_pairs.rs`), and stores
//! nothing; a filter configured with an OTLP endpoint carries no caller role and no system
//! fields of its own ("when you specify `otlpDestination`, don't specify `roleArn` or
//! `emitSystemFields`. The request fails if you do"), so naming either is refused as the
//! member that endpoint disables; and such a filter is read back with the endpoint
//! configuration exactly as it was stated and with `destinationArn`, `roleArn` and
//! `distribution` absent ("for these filters, `destinationArn`, `roleArn`, and `distribution`
//! are absent"), while a filter configured with a destination ARN is read back with the ARN
//! and the grouping it is configured with.
//!
//! Source: the model's `PutSubscriptionFilter$destinationArn`,
//! `PutSubscriptionFilter$otlpDestination`, `SubscriptionFilter$otlpDestination` and the
//! `OtlpDestinationConfiguration` structure
//! (`smithy_query(query="shape",shape="OtlpDestinationConfiguration")`), whose members are
//! `endpoint`, `logsEndpoint`, `tracesEndpoint`, `maxPayloadSizeInBytes`, `headers` and the
//! required `authentication` — a union of `apiKey`, `bearerToken` and `httpBasic`, each
//! naming its credential by the ARN of a Secrets Manager secret and never by its value.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a
//! response that is not computed from the shared store cannot pass.
//!
//! The tables span what the rules generalise over: each authentication kind, the endpoint
//! members named singly and together, `maxPayloadSizeInBytes` at each published bound, and
//! each way a request can name the wrong number of destinations or a member an OTLP filter
//! may not carry.

use serde_json::{json, Value};

use crate::harness::{now_ms, Logs, REGION};

/// The code CloudWatch Logs answers for a parameter it will not accept.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The account the ARNs in these tables name.
const ACCOUNT: &str = "123456789012";

/// The published bounds of `OtlpDestinationConfiguration$maxPayloadSizeInBytes`. Source: the
/// `HttpMaxPayloadSizeInBytes` shape, `range 65536..4194304`.
const MAX_PAYLOAD_MIN: i64 = 65_536;
const MAX_PAYLOAD_MAX: i64 = 4_194_304;

/// A Secrets Manager secret ARN, which is the only form an OTLP credential is named by.
fn secret_arn(name: &str) -> String {
    format!("arn:aws:secretsmanager:{REGION}:{ACCOUNT}:secret:{name}")
}

/// A Kinesis stream ARN, one of the destinations `PutSubscriptionFilter` documents for
/// `destinationArn`.
fn stream_arn(name: &str) -> String {
    format!("arn:aws:kinesis:{REGION}:{ACCOUNT}:stream/{name}")
}

/// An IAM role ARN, which a stream destination is written to under.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// One OTLP round-trip row: the endpoint configuration a put names, which is also the one the
/// read must report.
struct OtlpRow {
    /// What this row varies, named in every assertion.
    case: &'static str,
    group: &'static str,
    filter: &'static str,
    /// The `otlpDestination` the put names.
    destination: Value,
}

/// The rows: every authentication kind, the endpoint members named singly and together, and
/// `maxPayloadSizeInBytes` at each of its published bounds.
fn otlp_rows() -> Vec<OtlpRow> {
    vec![
        OtlpRow {
            case: "an api-key credential, one base endpoint, headers and a payload bound",
            group: "otlp-api-key",
            filter: "api-key",
            destination: json!({
                "endpoint": "https://otlp.example.com",
                "maxPayloadSizeInBytes": MAX_PAYLOAD_MIN,
                "headers": {"x-tenant": "team-a", "x-env": "prod"},
                "authentication": {"apiKey": {
                    "headerName": "x-api-key",
                    "secretArn": secret_arn("otlp-api-key"),
                }},
            }),
        },
        OtlpRow {
            case: "a bearer-token credential and one URL per signal",
            group: "otlp-bearer",
            filter: "bearer",
            destination: json!({
                "logsEndpoint": "https://otlp.example.com/custom/logs",
                "tracesEndpoint": "https://otlp.example.com/custom/traces",
                "authentication": {"bearerToken": {
                    "secretArn": secret_arn("otlp-bearer"),
                }},
            }),
        },
        OtlpRow {
            case: "a basic credential, a base endpoint overridden for one signal",
            group: "otlp-basic",
            filter: "basic",
            destination: json!({
                "endpoint": "https://otlp.example.com",
                "tracesEndpoint": "https://spans.example.com:4318/v1/traces",
                "maxPayloadSizeInBytes": MAX_PAYLOAD_MAX,
                "authentication": {"httpBasic": {
                    "username": "collector",
                    "secretArn": secret_arn("otlp-basic"),
                }},
            }),
        },
    ]
}

/// Create a log group, which is what a subscription filter is associated with.
async fn create_group(logs: &Logs, group: &str) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
        .await;
}

/// The one filter a group holds under `name`, read back through the describe.
async fn one_filter(logs: &Logs, group: &str, name: &str) -> Value {
    let page = logs
        .ok(
            "DescribeSubscriptionFilters",
            &json!({"logGroupName": group}),
        )
        .await;
    let filters = page
        .get("subscriptionFilters")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {group}/{name}: a describe returns a list, got {page}"))
        .clone();
    filters
        .iter()
        .find(|entry| entry.get("filterName").and_then(Value::as_str) == Some(name))
        .unwrap_or_else(|| {
            panic!("case {group}/{name}: the filter must be readable back, got {filters:?}")
        })
        .clone()
}

/// A filter configured with an OTLP endpoint reports that configuration back, exactly as the
/// put stated it, and reports no destination ARN, no role and no distribution.
#[tokio::test]
async fn an_otlp_filter_reports_its_endpoint_configuration_and_no_arn_destination() {
    let logs = Logs::new();
    let before = now_ms();

    for row in otlp_rows() {
        let case = row.case;
        create_group(&logs, row.group).await;
        logs.ok(
            "PutSubscriptionFilter",
            &json!({
                "logGroupName": row.group,
                "filterName": row.filter,
                "filterPattern": "",
                "otlpDestination": row.destination,
            }),
        )
        .await;

        let found = one_filter(&logs, row.group, row.filter).await;
        assert_eq!(
            found.get("otlpDestination"),
            Some(&row.destination),
            "case {case}: the endpoint configuration is reported as stated, got {found}"
        );
        for absent in ["destinationArn", "roleArn", "distribution"] {
            assert_eq!(
                found.get(absent),
                None,
                "case {case}: {absent} is absent for an OTLP filter, got {found}"
            );
        }
        assert_eq!(
            found.get("filterName").and_then(Value::as_str),
            Some(row.filter),
            "case {case}: filterName must be echoed, got {found}"
        );
        assert_eq!(
            found.get("logGroupName").and_then(Value::as_str),
            Some(row.group),
            "case {case}: the filter belongs to the log group it was put on, got {found}"
        );
        let creation_time = found
            .get("creationTime")
            .and_then(Value::as_i64)
            .unwrap_or_else(|| panic!("case {case}: a filter carries a creationTime, got {found}"));
        assert!(
            (before..=now_ms()).contains(&creation_time),
            "case {case}: creationTime must be the wall clock of the put, got {creation_time}"
        );
    }
}

/// A filter configured with a destination ARN keeps reporting the ARN and the grouping it is
/// configured with: the members an OTLP filter leaves absent are absent because of the
/// destination it names, not because the read stopped reporting them.
#[tokio::test]
async fn an_arn_filter_still_reports_its_destination_and_grouping() {
    let logs = Logs::new();
    let group = "otlp-and-arn";
    create_group(&logs, group).await;

    let destination = stream_arn("subscribed");
    let role = role_arn("delivery");
    logs.ok(
        "PutSubscriptionFilter",
        &json!({
            "logGroupName": group,
            "filterName": "by-arn",
            "filterPattern": "",
            "destinationArn": destination,
            "roleArn": role,
        }),
    )
    .await;

    let found = one_filter(&logs, group, "by-arn").await;
    assert_eq!(
        found.get("destinationArn").and_then(Value::as_str),
        Some(destination.as_str()),
        "case by-arn: destinationArn must be echoed, got {found}"
    );
    assert_eq!(
        found.get("roleArn").and_then(Value::as_str),
        Some(role.as_str()),
        "case by-arn: roleArn must be echoed, got {found}"
    );
    assert_eq!(
        found.get("distribution").and_then(Value::as_str),
        // "By default, log data is grouped by log stream" — the documented default of the
        // model's `Distribution` enum.
        Some("ByLogStream"),
        "case by-arn: distribution is the documented default, got {found}"
    );
    assert_eq!(
        found.get("otlpDestination"),
        None,
        "case by-arn: otlpDestination is absent for a filter with a destination ARN, got {found}"
    );
}

/// One refusal row: a request body that names the wrong number of destinations, or a member
/// an OTLP filter may not carry, and the message the service answers it with. The sentences
/// are this service's own forms for a refusal about a PAIR of parameters
/// (`src/state/parameter_pairs.rs`): the exclusive pair, the pair one of which is required,
/// and one member disabled by another the request provided.
struct RefusalRow {
    case: &'static str,
    /// The members added to a well-formed put, beside `logGroupName`, `filterName` and
    /// `filterPattern`.
    members: Value,
    /// The message the refusal carries.
    message: &'static str,
}

/// The one endpoint configuration the refusal rows reuse, the smallest one the model admits.
fn minimal_otlp_destination() -> Value {
    json!({
        "endpoint": "https://otlp.example.com",
        "authentication": {"bearerToken": {"secretArn": secret_arn("otlp")}},
    })
}

/// The rows: both destinations, neither destination, and each member that may not be named
/// beside an OTLP endpoint.
fn refusal_rows() -> Vec<RefusalRow> {
    vec![
        RefusalRow {
            case: "both destinations named",
            members: json!({
                "destinationArn": stream_arn("subscribed"),
                "roleArn": role_arn("delivery"),
                "otlpDestination": minimal_otlp_destination(),
            }),
            message: "destinationArn and otlpDestination are mutually exclusive parameters.",
        },
        RefusalRow {
            case: "neither destination named",
            members: json!({}),
            message: "Either destinationArn or otlpDestination must be provided.",
        },
        RefusalRow {
            case: "a role named beside an OTLP endpoint",
            members: json!({
                "otlpDestination": minimal_otlp_destination(),
                "roleArn": role_arn("delivery"),
            }),
            message: "otlpDestination provided with roleArn. roleArn is disabled if \
                      otlpDestination is provided.",
        },
        RefusalRow {
            case: "system fields named beside an OTLP endpoint",
            members: json!({
                "otlpDestination": minimal_otlp_destination(),
                "emitSystemFields": ["@aws.account"],
            }),
            message: "otlpDestination provided with emitSystemFields. emitSystemFields is \
                      disabled if otlpDestination is provided.",
        },
    ]
}

/// A put that does not name exactly one destination, or names a member an OTLP filter may not
/// carry, is refused as a bad parameter and the log group holds no filter afterwards.
#[tokio::test]
async fn a_put_that_names_the_wrong_destination_members_is_refused() {
    let logs = Logs::new();
    let group = "otlp-refusals";
    create_group(&logs, group).await;

    for row in refusal_rows() {
        let case = row.case;
        let mut body = json!({
            "logGroupName": group,
            "filterName": "refused",
            "filterPattern": "",
        });
        for (member, value) in row
            .members
            .as_object()
            .expect("the row's members are an object")
        {
            body[member] = value.clone();
        }

        let (code, message) = logs.refusal("PutSubscriptionFilter", &body).await;
        assert_eq!(
            code, INVALID_PARAMETER,
            "case {case}: expected {INVALID_PARAMETER}, got {code}: {message}"
        );
        assert_eq!(
            message, row.message,
            "case {case}: expected the service's sentence for the class, got {message}"
        );

        let page = logs
            .ok(
                "DescribeSubscriptionFilters",
                &json!({"logGroupName": group}),
            )
            .await;
        let stored = page
            .get("subscriptionFilters")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default();
        assert_eq!(
            stored, 0,
            "case {case}: a refused put stores nothing, got {page}"
        );
    }
}
