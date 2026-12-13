// SPDX-License-Identifier: CC0-1.0

//! What a declared VPC FLOW LOG Amazon EC2 refused reports, end to end: the stack rolls back,
//! and the failed resource's `ResourceStatusReason` carries that service's own sentence inside
//! the diagnostic the flow log provider's SDK words.
//!
//! RULE under test: **a resource provider reports a refused call as the exception its own SDK
//! client raised — the owning service's sentence followed by that client's diagnostic of the
//! call — and the SHAPE of that diagnostic belongs to the provider rather than to the service
//! it called, so where a service's providers disagree the provider that made the call decides
//! it. The flow log provider's client words the attempt-counting shape, `(Service: Ec2, Status
//! Code: <status>, Request ID: <id>) (SDK Attempt Count: <n>)`, whichever call of the type was
//! refused and whatever that service answered it with — while the launch template's and the
//! VPC's providers word the semicolon-separated one `ec2_refused_resource_sdk_diagnostic.rs`
//! pins and the subnet's the bare envelope `ec2_subnet_refused_resource_envelope.rs` pins. A
//! resource no provider created fails the deployment, so the stack ends `ROLLBACK_COMPLETE`
//! and the service that owns the type holds no flow log at all.**
//!
//! Why it matters: a client classifies a failed deployment by parsing the relayed service
//! error, and a guardrail that asserts a template which cannot possibly deliver logs is
//! rejected reads exactly that reason. A reason in another shape — or a deployment that
//! reports `CREATE_COMPLETE` for a flow log nothing turned on — passes against the emulator
//! and fails against AWS.
//!
//! The rows differ along what the rule generalises over: WHICH refusal of the type Amazon EC2
//! answered (a CloudWatch Logs destination declared without the delivery role its publication
//! requires, an aggregation interval outside the pair a flow log may capture over, a monitored
//! resource that service holds nothing for), the error CODE it answered and the
//! `HandlerErrorCode` class that code falls in, and the destination the declaration names
//! (`cloud-watch-logs`, `s3`).

use crate::harness::{
    assert_sdk_diagnostic_with_attempts, failed_resource_reason, quoted_and_class,
    settled_stack_status, REGION,
};
use crate::stack_lifecycle::{create_stack, ec2, router};

/// The SDK's own name for Amazon EC2, as the exception its SDK raises states it.
const EC2_SERVICE: &str = "Ec2";

/// The HTTP status Amazon EC2 answers a refused request with: `ec2Query` carries every
/// client-side refusal at 400.
const REFUSED_STATUS: u16 = 400;

/// The status a resource its provider could not create records, and the one a stack whose
/// deployment was undone settles on.
const CREATE_FAILED: &str = "CREATE_FAILED";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The `HandlerErrorCode` classes the rows' codes fall in — values of the model's own
/// `HandlerErrorCode` enum.
const INVALID_REQUEST: &str = "InvalidRequest";
const NOT_FOUND: &str = "NotFound";

/// One row: the stack to deploy, the flow log Amazon EC2 refuses, and what its reason must
/// report.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: &'static str,
    /// The logical id of the `AWS::EC2::FlowLog` the deployment fails on.
    logical_id: &'static str,
    /// The `HandlerErrorCode` class the code that service answered falls in.
    class: &'static str,
    /// A fragment of the owning service's own sentence the quoted message must carry: the
    /// member or the value the refusal is about, never a whole recorded reason.
    sentence: &'static str,
}

/// A `cloud-watch-logs` flow log declared without the delivery role publishing to a log group
/// requires: that service refuses the create, so nothing turns the logging on.
const NO_DELIVERY_ROLE_TEMPLATE: &str = r#"{"Resources":{
    "Vpc":{"Type":"AWS::EC2::VPC","Properties":{"CidrBlock":"10.30.0.0/16"}},
    "Group":{"Type":"AWS::Logs::LogGroup","Properties":{
      "LogGroupName":"flow-log-no-role-destination"}},
    "FlowLog":{"Type":"AWS::EC2::FlowLog","Properties":{
      "ResourceId":{"Ref":"Vpc"},"ResourceType":"VPC","TrafficType":"ALL",
      "LogDestinationType":"cloud-watch-logs",
      "LogGroupName":{"Ref":"Group"}}}}}"#;

/// A flow log declared to capture over an interval outside the pair a flow log may be created
/// with — a different refusal of the same type, on another member.
const UNREADABLE_INTERVAL_TEMPLATE: &str = r#"{"Resources":{
    "Vpc":{"Type":"AWS::EC2::VPC","Properties":{"CidrBlock":"10.31.0.0/16"}},
    "Archive":{"Type":"AWS::S3::Bucket","Properties":{
      "BucketName":"flow-log-bad-interval-archive"}},
    "FlowLog":{"Type":"AWS::EC2::FlowLog","Properties":{
      "ResourceId":{"Ref":"Vpc"},"ResourceType":"VPC","TrafficType":"ALL",
      "LogDestinationType":"s3",
      "LogDestination":{"Fn::GetAtt":["Archive","Arn"]},
      "MaxAggregationInterval":300}}}}"#;

/// A flow log declared against a monitored resource that service holds nothing for: the id is
/// of the form Amazon EC2 issues VPC ids in and no VPC of the account carries it.
const UNKNOWN_RESOURCE_TEMPLATE: &str = r#"{"Resources":{
    "Archive":{"Type":"AWS::S3::Bucket","Properties":{
      "BucketName":"flow-log-unknown-resource-archive"}},
    "FlowLog":{"Type":"AWS::EC2::FlowLog","Properties":{
      "ResourceId":"vpc-0123456789abcdef0","ResourceType":"VPC","TrafficType":"ALL",
      "LogDestinationType":"s3",
      "LogDestination":{"Fn::GetAtt":["Archive","Arn"]}}}}}"#;

const ROWS: &[Row] = &[
    Row {
        case: "a CloudWatch Logs flow log declared without the delivery role",
        stack: "flow-log-no-role",
        template: NO_DELIVERY_ROLE_TEMPLATE,
        logical_id: "FlowLog",
        class: INVALID_REQUEST,
        // That service's sentence names the member another member made mandatory.
        sentence: "DeliverLogsPermissionArn",
    },
    Row {
        case: "a flow log declared over an interval it may not capture at",
        stack: "flow-log-bad-interval",
        template: UNREADABLE_INTERVAL_TEMPLATE,
        logical_id: "FlowLog",
        class: INVALID_REQUEST,
        sentence: "Aggregation Interval",
    },
    Row {
        case: "a flow log declared against a resource the service holds nothing for",
        stack: "flow-log-unknown-resource",
        template: UNKNOWN_RESOURCE_TEMPLATE,
        logical_id: "FlowLog",
        // `InvalidVpcId.NotFound` — a lookup miss, not a malformed request.
        class: NOT_FOUND,
        sentence: "vpc-0123456789abcdef0",
    },
];

/// The flow log ids Amazon EC2 holds for the account, read over that service's own wire.
async fn flow_log_ids(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
) -> Vec<String> {
    let (status, body) = ec2(router, "DescribeFlowLogs", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeFlowLogs must answer 200, got {status} {body}"
    );
    crate::harness::xml_texts(&body, "flowLogId")
}

#[tokio::test]
async fn a_flow_log_ec2_refused_rolls_the_stack_back_with_that_service_s_exception() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let (status, created) = create_stack(&router, row.stack, row.template, &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must answer 200, got {status} {created}"
        );

        // A declared resource no provider created fails the deployment, which is undone.
        let settled = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            settled, ROLLBACK_COMPLETE,
            "case {case:?}: expected the stack to settle {ROLLBACK_COMPLETE}, got {settled:?}"
        );

        // ...and the flow log's own event reports the exception that service's SDK raised, in
        // the shape this type's provider words.
        let reason =
            failed_resource_reason(case, &router, REGION, row.stack, row.logical_id, CREATE_FAILED)
                .await;
        let (quoted, class) = quoted_and_class(case, &reason);
        assert!(
            quoted.contains(row.sentence),
            "case {case:?}: expected the owning service's own sentence carrying {:?}, got \
             {quoted:?}",
            row.sentence
        );
        assert_sdk_diagnostic_with_attempts(case, &quoted, EC2_SERVICE, REFUSED_STATUS);
        assert_eq!(
            class, row.class,
            "case {case:?}: expected the {} class, got {class:?}",
            row.class
        );

        // The refusal means no logging was turned on: that service holds no flow log at all.
        let held = flow_log_ids(&router, case).await;
        assert!(
            held.is_empty(),
            "case {case:?}: expected Amazon EC2 to hold no flow log after the refused create, \
             got {held:?}"
        );
    }
}
