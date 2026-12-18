// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS and CLASSIFIES the refusals of its paged reports and of the
//! replication instance a request names — the three rules a client branching on an error
//! code or matching its text depends on.
//!
//! The rules under test:
//!
//! 1. A `MaxRecords` outside the range the report's own member doc publishes is refused
//!    with HTTP 400 under the error code DMS answers a parameter VALUE with
//!    (`InvalidParameterValueException`), carrying one fixed sentence that names the two
//!    published bounds and NOTHING the request sent. The bounds are the report's own, so a
//!    report that publishes a larger page refuses a different range.
//! 2. A `DescribeConnections` `Filters` entry selects by the ARN of a RESOURCE: one naming
//!    no resource of the account is the absent resource the report models
//!    (`ResourceNotFoundFault`), while one naming a resource that has no connection — and
//!    the unfiltered report of an account that holds none — is served with an empty list.
//! 3. A replication-instance ARN that is written as one but names no replication instance
//!    of the account is refused with one fixed sentence, whichever operation resolved it
//!    and whichever ARN was sent.
//!
//! The rows span what the rules generalise over: which report is paged and which range it
//! publishes, which side of the range the value falls, which documented filter name selects
//! nothing, and which operation resolves the replication instance.

use serde_json::{json, Value};
use service_com_amazonaws_databasemigrationservice_amazondmsv20160101::state::{
    MAX_RECORDS_MAX, MAX_RECORDS_MIN, REPLICATION_INSTANCE_NOT_FOUND_MESSAGE,
};

use crate::migration_task_slice::{error_code, table_mappings, text, Emulator, ACCOUNT};

/// The error code DMS answers a parameter whose value it does not accept with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The error code every absent resource of this service is reported under.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundFault";

/// What DMS answers a `DescribeConnections` `Filters` entry naming an endpoint the account
/// does not hold: fixed text, naming neither the filter nor what the account holds.
const NO_ENDPOINT_FILTER_MATCH: &str = "No Endpoints found using provided filter.";

/// The same verdict about the other resource a connection is between.
const NO_INSTANCE_FILTER_MATCH: &str = "No Replication Instances found using provided filter.";

/// The largest page `DescribeTableStatistics` publishes: "Constraints: Minimum 20, maximum
/// 500" (`DescribeTableStatisticsMessage$MaxRecords` doc) — a different ceiling from the
/// 100 every other paged report of this service publishes.
const TABLE_STATISTICS_MAX_RECORDS: i32 = 500;

/// An ARN of this service that names no resource of the account, built the way this
/// emulator builds one so the value is refused for what it NAMES rather than for its form.
fn absent_arn(resource_type: &str, resource_id: &str) -> String {
    format!("arn:aws:dms:us-east-1:{ACCOUNT}:{resource_type}:{resource_id}")
}

/// One paged report, and the `MaxRecords` range its own member doc publishes.
struct PagedReport {
    operation: &'static str,
    /// The other members the request has to carry for the read to reach its paging at all.
    /// Each names a resource the account does not hold, which the report only looks for
    /// AFTER it has read `MaxRecords`.
    extra: fn() -> Value,
    minimum: i32,
    maximum: i32,
}

/// The reports rule 1 is asserted over: five that publish "Minimum 20, maximum 100" —
/// including one whose answer is a catalog rather than the account's own resources — and
/// one that publishes a larger page of its own.
const PAGED_REPORTS: &[PagedReport] = &[
    PagedReport {
        operation: "DescribeConnections",
        extra: || json!({}),
        minimum: MAX_RECORDS_MIN,
        maximum: MAX_RECORDS_MAX,
    },
    PagedReport {
        operation: "DescribeEndpoints",
        extra: || json!({}),
        minimum: MAX_RECORDS_MIN,
        maximum: MAX_RECORDS_MAX,
    },
    PagedReport {
        operation: "DescribeReplicationInstances",
        extra: || json!({}),
        minimum: MAX_RECORDS_MIN,
        maximum: MAX_RECORDS_MAX,
    },
    PagedReport {
        operation: "DescribeEventSubscriptions",
        extra: || json!({}),
        minimum: MAX_RECORDS_MIN,
        maximum: MAX_RECORDS_MAX,
    },
    PagedReport {
        operation: "DescribeEndpointTypes",
        extra: || json!({}),
        minimum: MAX_RECORDS_MIN,
        maximum: MAX_RECORDS_MAX,
    },
    PagedReport {
        operation: "DescribeTableStatistics",
        extra: || json!({ "ReplicationTaskArn": absent_arn("task", "NOSUCHTASK0000000000000") }),
        minimum: MAX_RECORDS_MIN,
        maximum: TABLE_STATISTICS_MAX_RECORDS,
    },
];

/// Rule 1: every paged report refuses a `MaxRecords` outside its published range with the
/// one parameter-value sentence that names that range and nothing of the request.
#[tokio::test]
async fn max_records_outside_a_report_s_published_range_is_refused_with_its_bounds() {
    let emulator = Emulator::new();

    for report in PAGED_REPORTS {
        let expected = format!(
            "Invalid value for max records. Must be between {} and {}",
            report.minimum, report.maximum
        );
        // Each published bound and one past it, plus the two values no page could ever be.
        for (case, requested) in [
            ("one below the published minimum", report.minimum - 1),
            ("one above the published maximum", report.maximum + 1),
            ("far above the published maximum", report.maximum * 10),
            ("a page that holds nothing", 0),
            ("a negative page", -1),
        ] {
            let mut body = (report.extra)();
            body["MaxRecords"] = json!(requested);
            let (status, response) = emulator.call(report.operation, &body).await;
            assert_eq!(
                (
                    status,
                    error_code(&response),
                    text(&response, "/message")
                ),
                (
                    400,
                    INVALID_PARAMETER_VALUE.to_string(),
                    expected.clone()
                ),
                "case {case:?} on {}: expected 400 {INVALID_PARAMETER_VALUE} {expected:?} for \
                 MaxRecords {requested}, got {status} {response}",
                report.operation
            );
        }

        // Each published bound itself is read as a page size, so the refusals above are
        // about the range and not about naming `MaxRecords` at all. A report whose own
        // ceiling is higher accepts the value its neighbours refuse: it gets past the
        // paging and answers for what the request named instead.
        for (case, requested) in [
            ("the published minimum", report.minimum),
            ("the published maximum", report.maximum),
        ] {
            let mut body = (report.extra)();
            body["MaxRecords"] = json!(requested);
            let (status, response) = emulator.call(report.operation, &body).await;
            assert_ne!(
                text(&response, "/message"),
                expected,
                "case {case:?} on {}: expected MaxRecords {requested} to be inside the \
                 published range, got {status} {response}",
                report.operation
            );
        }
    }
}

/// Rule 2: a `DescribeConnections` `Filters` entry that names no resource of the account
/// raises the one error the report models, while one that names a resource with no
/// connection is served.
#[tokio::test]
async fn connection_filters_naming_no_resource_raise_the_absent_resource_fault() {
    let emulator = Emulator::new();

    // An account that has tested nothing: the UNFILTERED report is served with an empty
    // list, so the refusals below are about the FILTERS and not about an empty account.
    let empty = emulator
        .ok("an account that has tested nothing", "DescribeConnections", &json!({}))
        .await;
    let listed = empty
        .pointer("/Connections")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        listed,
        Vec::<Value>::new(),
        "case \"an account that has tested nothing\": expected an empty list, got {empty}"
    );

    let instance = emulator.available_instance("refusal-surface-instance").await;
    let tested = emulator
        .endpoint("refusal-surface-tested", "source", "mysql")
        .await;
    let untested = emulator
        .endpoint("refusal-surface-untested", "target", "postgres")
        .await;
    emulator
        .ok(
            "a tested pair",
            "TestConnection",
            &json!({ "EndpointArn": tested, "ReplicationInstanceArn": instance }),
        )
        .await;

    // Both published names, each naming a resource the account does not hold. The rows span
    // which name carried it and which resource the sentence then names.
    for (case, filters, message) in [
        (
            "an endpoint the account does not hold",
            json!({
                "Filters": [{
                    "Name": "endpoint-arn",
                    "Values": [absent_arn("endpoint", "NOSUCHENDPOINT0000000000")],
                }],
            }),
            NO_ENDPOINT_FILTER_MATCH,
        ),
        (
            "a replication instance the account does not hold",
            json!({
                "Filters": [{
                    "Name": "replication-instance-arn",
                    "Values": [absent_arn("rep", "NOSUCHINSTANCE0000000000")],
                }],
            }),
            NO_INSTANCE_FILTER_MATCH,
        ),
        (
            "an absent endpoint beside a resource that is there",
            json!({
                "Filters": [
                    { "Name": "replication-instance-arn", "Values": [instance] },
                    {
                        "Name": "endpoint-arn",
                        "Values": [absent_arn("endpoint", "ANOTHERABSENTENDPOINT000")],
                    },
                ],
            }),
            NO_ENDPOINT_FILTER_MATCH,
        ),
    ] {
        let (status, response) = emulator.call("DescribeConnections", &filters).await;
        assert_eq!(
            (
                status,
                error_code(&response),
                text(&response, "/message")
            ),
            (400, RESOURCE_NOT_FOUND.to_string(), message.to_string()),
            "case {case:?}: expected 400 {RESOURCE_NOT_FOUND} {message:?}, got {status} \
             {response}"
        );
    }

    // A filter naming a resource the account DOES hold is a narrowing, so "that endpoint has
    // not been tested" is served as an empty list rather than refused.
    for (case, filters) in [
        (
            "an endpoint of the account that was never tested",
            json!({ "Filters": [{ "Name": "endpoint-arn", "Values": [untested] }] }),
        ),
        (
            "both names together, selecting a pair nothing tested",
            json!({
                "Filters": [
                    { "Name": "endpoint-arn", "Values": [untested] },
                    { "Name": "replication-instance-arn", "Values": [instance] },
                ],
            }),
        ),
    ] {
        let served = emulator.ok(case, "DescribeConnections", &filters).await;
        let listed = served
            .pointer("/Connections")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            listed,
            Vec::<Value>::new(),
            "case {case:?}: expected an empty list of connections, got {served}"
        );
    }

    // A filter that DOES select is still served, so the refusal is about the selection
    // being empty rather than about filtering at all.
    let narrowed = emulator
        .ok(
            "a filter that selects the tested pair",
            "DescribeConnections",
            &json!({ "Filters": [{ "Name": "endpoint-arn", "Values": [tested] }] }),
        )
        .await;
    assert_eq!(
        text(&narrowed, "/Connections/0/EndpointArn"),
        tested,
        "case \"a filter that selects the tested pair\": expected the tested connection, got \
         {narrowed}"
    );
}

/// Rule 3: every operation that resolves a replication-instance ARN refuses one that names
/// no instance with the same fixed sentence, whatever ARN the request sent.
#[tokio::test]
async fn an_unresolvable_replication_instance_is_refused_with_one_fixed_sentence() {
    let emulator = Emulator::new();
    let source = emulator
        .endpoint("refusal-surface-source", "source", "mysql")
        .await;
    let target = emulator
        .endpoint("refusal-surface-target", "target", "postgres")
        .await;

    // Two ARNs the account does not hold, differing in resource id and region, so a
    // sentence that interpolated either would differ between the rows.
    let absent = [
        format!("arn:aws:dms:us-east-1:{ACCOUNT}:rep:FIRSTABSENTINSTANCE00000"),
        format!("arn:aws:dms:eu-west-1:{ACCOUNT}:rep:SECOND-ABSENT-INSTANCE-2"),
    ];

    for arn in &absent {
        // `(case, operation, body)`: the three operations that resolve the ARN, each with
        // everything else about the request valid.
        let requests: Vec<(&str, &str, Value)> = vec![
            (
                "the connection test it would run",
                "TestConnection",
                json!({ "EndpointArn": source, "ReplicationInstanceArn": arn }),
            ),
            (
                "the task it would carry",
                "CreateReplicationTask",
                json!({
                    "ReplicationTaskIdentifier": "refusal-surface-task",
                    "SourceEndpointArn": source,
                    "TargetEndpointArn": target,
                    "ReplicationInstanceArn": arn,
                    "MigrationType": "full-load",
                    "TableMappings": table_mappings(),
                }),
            ),
            (
                "the instance itself",
                "DeleteReplicationInstance",
                json!({ "ReplicationInstanceArn": arn }),
            ),
        ];

        for (case, operation, body) in requests {
            let (status, response) = emulator.call(operation, &body).await;
            assert_eq!(
                (
                    status,
                    error_code(&response),
                    text(&response, "/message")
                ),
                (
                    400,
                    RESOURCE_NOT_FOUND.to_string(),
                    REPLICATION_INSTANCE_NOT_FOUND_MESSAGE.to_string()
                ),
                "case {case:?} on {operation} with {arn}: expected 400 {RESOURCE_NOT_FOUND} \
                 {REPLICATION_INSTANCE_NOT_FOUND_MESSAGE:?}, got {status} {response}"
            );
        }
    }
}
