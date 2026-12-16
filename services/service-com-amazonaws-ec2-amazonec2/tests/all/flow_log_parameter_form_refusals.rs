// SPDX-License-Identifier: CC0-1.0

//! What a `CreateFlowLogs` parameter whose VALUE is outside the form that parameter takes is
//! answered, driven over the wire the service speaks: `ec2Query`, an
//! `application/x-www-form-urlencoded` POST whose body carries `Action=<Operation>`, answered
//! with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! ONE rule is under test, over every member of this operation whose value has a documented
//! FORM: a value outside that form is refused by EC2's request-parameter layer — HTTP 400
//! `InvalidParameterValue` with `1 validation error detected: Value '<value>' at '<parameter>'
//! has an invalid format`, the parameter pathed by its wire name with a lower-case initial and
//! a list parameter rendered as its entries in brackets — BEFORE the value is read against the
//! resource, destination or vocabulary it names, and with nothing stored. The members:
//!
//! * `ResourceIds`, whose entries are EC2 resource ids ("The IDs of the resources to monitor",
//!   `CreateFlowLogsRequest$ResourceIds`);
//! * `LogDestination`, which every destination type names by ARN ("If the destination type is
//!   `cloud-watch-logs`, specify the ARN of a CloudWatch Logs log group … if the destination
//!   type is `s3`, specify the ARN of an S3 bucket … if the destination type is
//!   `kinesis-data-firehose`, specify the ARN of a Kinesis Data Firehose delivery stream",
//!   `$LogDestination`);
//! * `LogFormat`, laid out as `${field-id}` markers separated by spaces ("Specify the fields
//!   using the `${field-id}` format, separated by spaces", `$LogFormat`).
//!
//! The other side of the rule is asserted beside it: a value that IS in its parameter's form
//! and wrong for something else — an id of another resource kind, an ARN of another service,
//! a marker naming a field the service does not publish — is refused in the words of the rule
//! it actually broke (`InvalidParameter`), not as a malformed parameter. A member the
//! destination type in force REQUIRES and the request left out is a third class again: the
//! value is not malformed, it is missing.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The IAM role a CloudWatch Logs flow log publishes under: "This parameter is required if the
/// destination type is cloud-watch-logs" (`CreateFlowLogsRequest$DeliverLogsPermissionArn`).
const DELIVER_LOGS_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/flow-logs-delivery";

/// An Amazon S3 destination as `CreateFlowLogsRequest$LogDestination` documents one.
const BUCKET_ARN: &str = "arn:aws:s3:::flow-log-form-bucket/vpc/";

/// One VPC of the account, created over the wire, by id.
async fn create_vpc(router: &MultiServiceRouter, cidr_block: &str) -> String {
    let (status, body) = call(router, REGION, "CreateVpc", &[param("CidrBlock", cidr_block)]).await;
    assert_eq!(
        status, 200,
        "CreateVpc {cidr_block}: expected HTTP 200, got {status} with body {body}"
    );
    element(&body, "vpcId").unwrap_or_else(|| panic!("CreateVpc answered no vpcId: {body}"))
}

/// The clause the request-parameter layer refuses a value outside its parameter's form with.
/// Written out here rather than read from the crate, so a crate that re-worded it still fails.
fn invalid_format_message(value: &str, path: &str) -> String {
    format!("1 validation error detected: Value '{value}' at '{path}' has an invalid format")
}

/// How many flow logs the store holds.
fn stored_flow_logs(engine: &engine::InMemoryEngine) -> usize {
    engine
        .state::<ec2::state::ComAmazonawsEc2Amazonec2State>()
        .lock()
        .flow_logs
        .len()
}

/// RULE: a value outside the form its parameter takes is refused as a malformed PARAMETER,
/// naming the parameter and the value — whichever member carried it — and stores nothing.
///
/// The rows span the three members and the ways a value leaves each form: an id with no hex
/// suffix, a value that is no id at all, a destination given as a bucket name, a log group
/// name or a URL, and a format whose tokens are glued, unmarked or unclosed.
#[tokio::test]
async fn a_value_outside_its_parameter_s_form_is_refused_as_a_malformed_parameter() {
    let (router, engine) = super::ec2_query::emulator();
    let vpc_id = create_vpc(&router, "10.229.0.0/16").await;

    // Each row: the case, the members the create carries, the value the clause must name and
    // the parameter path it must name.
    let rows: Vec<(&str, Vec<Param>, String, &str)> = vec![
        (
            "a monitored resource id with no hexadecimal suffix",
            vec![
                param("ResourceType", "VPC"),
                param("ResourceId.1", "vpc-bogus"),
                param("TrafficType", "ALL"),
                param("LogDestinationType", "s3"),
                param("LogDestination", BUCKET_ARN),
            ],
            "[vpc-bogus]".to_string(),
            "resourceId",
        ),
        (
            "a monitored resource id that is no id at all",
            vec![
                param("ResourceType", "VPC"),
                param("ResourceId.1", "the-default-vpc"),
                param("TrafficType", "ALL"),
                param("LogDestinationType", "s3"),
                param("LogDestination", BUCKET_ARN),
            ],
            "[the-default-vpc]".to_string(),
            "resourceId",
        ),
        (
            "one unreadable id behind a readable one, the whole list named",
            vec![
                param("ResourceType", "VPC"),
                param("ResourceId.1", &vpc_id),
                param("ResourceId.2", "vpc-nothex"),
                param("TrafficType", "ALL"),
                param("LogDestinationType", "s3"),
                param("LogDestination", BUCKET_ARN),
            ],
            format!("[{vpc_id}, vpc-nothex]"),
            "resourceId",
        ),
        (
            "an Amazon S3 destination given as a bucket name",
            vec![
                param("ResourceType", "VPC"),
                param("ResourceId.1", &vpc_id),
                param("TrafficType", "ALL"),
                param("LogDestinationType", "s3"),
                param("LogDestination", "flow-log-form-bucket"),
            ],
            "flow-log-form-bucket".to_string(),
            "logDestination",
        ),
        (
            "a CloudWatch Logs destination given as a log group name",
            vec![
                param("ResourceType", "VPC"),
                param("ResourceId.1", &vpc_id),
                param("TrafficType", "ALL"),
                param("LogDestinationType", "cloud-watch-logs"),
                param("LogDestination", "/aws/vpc/flow-logs"),
                param("DeliverLogsPermissionArn", DELIVER_LOGS_ROLE_ARN),
            ],
            "/aws/vpc/flow-logs".to_string(),
            "logDestination",
        ),
        (
            "a Firehose destination given as a URL",
            vec![
                param("ResourceType", "VPC"),
                param("ResourceId.1", &vpc_id),
                param("TrafficType", "ALL"),
                param("LogDestinationType", "kinesis-data-firehose"),
                param("LogDestination", "https://firehose.us-east-1.amazonaws.com/flow"),
            ],
            "https://firehose.us-east-1.amazonaws.com/flow".to_string(),
            "logDestination",
        ),
        (
            "a record format whose markers are comma-separated",
            vec![
                param("ResourceType", "VPC"),
                param("ResourceId.1", &vpc_id),
                param("TrafficType", "ALL"),
                param("LogDestinationType", "s3"),
                param("LogDestination", BUCKET_ARN),
                param("LogFormat", "${srcaddr},${dstaddr}"),
            ],
            "${srcaddr},${dstaddr}".to_string(),
            "logFormat",
        ),
        (
            "a record format naming a field without its marker",
            vec![
                param("ResourceType", "VPC"),
                param("ResourceId.1", &vpc_id),
                param("TrafficType", "ALL"),
                param("LogDestinationType", "s3"),
                param("LogDestination", BUCKET_ARN),
                param("LogFormat", "${srcaddr} dstaddr"),
            ],
            "${srcaddr} dstaddr".to_string(),
            "logFormat",
        ),
        (
            "a record format whose marker is never closed",
            vec![
                param("ResourceType", "VPC"),
                param("ResourceId.1", &vpc_id),
                param("TrafficType", "ALL"),
                param("LogDestinationType", "s3"),
                param("LogDestination", BUCKET_ARN),
                param("LogFormat", "${srcaddr"),
            ],
            "${srcaddr".to_string(),
            "logFormat",
        ),
    ];

    for (case, params, value, path) in &rows {
        let (status, body) = call(&router, REGION, "CreateFlowLogs", params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameterValue",
            "case {case:?}: expected InvalidParameterValue, got {body}"
        );
        let expected = invalid_format_message(value, path);
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected the message {expected:?}, got {body}"
        );
        assert_eq!(
            stored_flow_logs(&engine),
            0,
            "case {case:?}: a refused create must store nothing"
        );
    }
}

/// RULE, the other side: a value that IS in its parameter's form is handed on, and the rule it
/// then breaks words the refusal — the resource type it disagrees with, the destination type it
/// is no destination of, or the field vocabulary it draws from — under `InvalidParameter`.
#[tokio::test]
async fn a_value_inside_its_parameter_s_form_is_refused_by_the_rule_it_actually_breaks() {
    let (router, engine) = super::ec2_query::emulator();
    let vpc_id = create_vpc(&router, "10.230.0.0/16").await;

    // Each row: the case, the members the create carries, and the sentence it is refused with.
    let rows: Vec<(&str, Vec<Param>, String)> = vec![
        (
            "a well-formed id of another resource kind",
            vec![
                param("ResourceType", "VPC"),
                param("ResourceId.1", "subnet-0123456789abcdef0"),
                param("TrafficType", "ALL"),
                param("LogDestinationType", "s3"),
                param("LogDestination", BUCKET_ARN),
            ],
            "Invalid Resource id subnet-0123456789abcdef0 for resource-type VPC".to_string(),
        ),
        (
            "an ARN of another service under the Amazon S3 destination type",
            vec![
                param("ResourceType", "VPC"),
                param("ResourceId.1", &vpc_id),
                param("TrafficType", "ALL"),
                param("LogDestinationType", "s3"),
                param(
                    "LogDestination",
                    "arn:aws:logs:us-east-1:000000000000:log-group:/aws/vpc/flow-logs",
                ),
            ],
            "Invalid s3 destination: arn:aws:logs:us-east-1:000000000000:log-group:\
             /aws/vpc/flow-logs"
                .to_string(),
        ),
        (
            "a marker naming a field the service does not publish",
            vec![
                param("ResourceType", "VPC"),
                param("ResourceId.1", &vpc_id),
                param("TrafficType", "ALL"),
                param("LogDestinationType", "s3"),
                param("LogDestination", BUCKET_ARN),
                param("LogFormat", "${srcaddr} ${not-a-field}"),
            ],
            "Unknown fields provided: 'not-a-field'".to_string(),
        ),
    ];

    for (case, params, expected) in &rows {
        let (status, body) = call(&router, REGION, "CreateFlowLogs", params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameter",
            "case {case:?}: expected InvalidParameter, got {body}"
        );
        assert_eq!(
            error_message(&body),
            expected.as_str(),
            "case {case:?}: expected the message {expected:?}, got {body}"
        );
        assert_eq!(
            stored_flow_logs(&engine),
            0,
            "case {case:?}: a refused create must store nothing"
        );
    }
}

/// RULE, the third class: a member the `LogDestinationType` in force REQUIRES and the request
/// left out is refused as the missing member it is — `InvalidParameter`, naming the member and
/// the destination type that required it — rather than as a malformed value.
///
/// The rows differ in the member (the destination itself, the delivery role) and in the
/// destination type that requires it.
#[tokio::test]
async fn a_member_the_destination_type_requires_is_refused_naming_that_type() {
    let (router, engine) = super::ec2_query::emulator();
    let vpc_id = create_vpc(&router, "10.228.0.0/16").await;

    // Each row: the case, the members the create carries, and the sentence it is refused with.
    let rows: Vec<(&str, Vec<Param>, &str)> = vec![
        (
            "no destination at all for an Amazon S3 flow log",
            vec![
                param("ResourceType", "VPC"),
                param("ResourceId.1", &vpc_id),
                param("TrafficType", "ALL"),
                param("LogDestinationType", "s3"),
            ],
            "LogDestination can't be empty if LogDestinationType is s3.",
        ),
        (
            "no destination at all for a Firehose flow log",
            vec![
                param("ResourceType", "VPC"),
                param("ResourceId.1", &vpc_id),
                param("TrafficType", "ALL"),
                param("LogDestinationType", "kinesis-data-firehose"),
            ],
            "LogDestination can't be empty if LogDestinationType is kinesis-data-firehose.",
        ),
        (
            "no delivery role for a CloudWatch Logs flow log",
            vec![
                param("ResourceType", "VPC"),
                param("ResourceId.1", &vpc_id),
                param("TrafficType", "ALL"),
                param("LogDestinationType", "cloud-watch-logs"),
                param("LogGroupName", "/aws/vpc/flow-logs"),
            ],
            "DeliverLogsPermissionArn can't be empty if LogDestinationType is cloud-watch-logs.",
        ),
    ];

    for (case, params, expected) in &rows {
        let (status, body) = call(&router, REGION, "CreateFlowLogs", params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameter",
            "case {case:?}: expected InvalidParameter, got {body}"
        );
        assert_eq!(
            error_message(&body),
            *expected,
            "case {case:?}: expected the message {expected:?}, got {body}"
        );
        assert_eq!(
            stored_flow_logs(&engine),
            0,
            "case {case:?}: a refused create must store nothing"
        );
    }
}
