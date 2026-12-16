// SPDX-License-Identifier: CC0-1.0

//! The execution-role policies AWS publishes for a Lambda function's EVENT SOURCES, one per
//! kind of source, read and attached end to end over the awsQuery wire.
//!
//! RULE: AWS publishes, in its own managed-policy namespace under `/service-role/`, one
//! execution-role policy per Lambda event-source type, and each of them grants exactly the
//! reads Lambda's poller makes on that kind of source beside the log writes every execution
//! role carries — so for each of those ARNs this account can read the policy, attach it to a
//! role, and have the simulation of that role allow its own source's read while allowing no
//! other source type's. A member of that family the catalog does not carry resolves to no
//! policy at all, so the role AWS's own documentation prescribes for that source cannot be
//! created and every deployment written from the documentation fails at its role.
//!
//! The table's rows differ along the SOURCE TYPE the policy was published for — a DynamoDB
//! stream, a Kinesis stream, an Amazon MSK cluster, an Amazon SQS queue and an Amazon MQ
//! broker — which changes the service namespace of the read, the form of the resource ARN the
//! read is made on, and the read another row's policy must NOT grant.
//!
//! The awsQuery harness is the one `tests/all/user_lifecycle.rs` owns and the other suites in
//! this crate share, and the decision is read through the simulation harness
//! `tests/all/policy_simulation.rs` owns.

use smithy_server_runtime::MultiServiceRouter;

use crate::policy_simulation::{reported, simulate, ALLOWED, IMPLICIT_DENY};
use crate::user_lifecycle::{account_id, call, element, elements, router};

/// The Region the resource each read is made on lives in; IAM itself is global.
const REGION: &str = "us-east-1";

/// The path AWS publishes every one of these policies under.
const SERVICE_ROLE_PATH: &str = "/service-role/";

/// The trust policy of a Lambda execution role: the service that assumes it.
const TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"lambda.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The log write every one of these policies carries, because every execution role writes the
/// function's own output.
const LOG_WRITE: &str = "logs:PutLogEvents";

/// The log group a function's own output is written to, which is where [`LOG_WRITE`] lands.
fn log_group() -> String {
    resource("logs", "log-group:/aws/lambda/order-consumer:*")
}

/// One row: the event source the policy was published for, the ARN AWS publishes it under,
/// the read Lambda's poller makes on such a source and the resource it is made on, and a read
/// of ANOTHER source type that this policy does not grant.
struct Row {
    /// What this row is about, named in every assertion of it.
    case: &'static str,
    /// The IAM role name the row creates, unique so each row's attachment is its own.
    role_name: &'static str,
    /// The friendly name AWS publishes the policy under, inside [`SERVICE_ROLE_PATH`].
    policy_name: &'static str,
    /// The action the poller of this row's source makes on the source itself.
    read: &'static str,
    /// The resource that read is made on, in the form that source's ARNs take.
    resource: String,
    /// A read of another source type, which this policy says nothing about.
    other_read: &'static str,
    /// The resource THAT read would be made on.
    other_resource: String,
}

/// An ARN of this account in [`REGION`].
fn resource(namespace: &str, resource: &str) -> String {
    format!("arn:aws:{namespace}:{REGION}:{}:{resource}", account_id())
}

/// The ARN a published policy of this family is addressed by.
fn policy_arn(policy_name: &str) -> String {
    format!("arn:aws:iam::aws:policy{SERVICE_ROLE_PATH}{policy_name}")
}

/// The table: the per-event-source execution-role policies AWS publishes (AWS Managed Policy
/// Reference, the `AWSLambda…ExecutionRole` family), the read each of them is published to
/// grant, and a read of another member's source as the row's control.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a DynamoDB stream source",
            role_name: "esm-policy-dynamodb",
            policy_name: "AWSLambdaDynamoDBExecutionRole",
            read: "dynamodb:GetRecords",
            resource: resource("dynamodb", "table/orders/stream/2026-01-01T00:00:00.000"),
            other_read: "mq:DescribeBroker",
            other_resource: resource("mq", "broker:order-broker:b-1111"),
        },
        Row {
            case: "a Kinesis stream source",
            role_name: "esm-policy-kinesis",
            policy_name: "AWSLambdaKinesisExecutionRole",
            read: "kinesis:GetRecords",
            resource: resource("kinesis", "stream/orders"),
            other_read: "mq:DescribeBroker",
            other_resource: resource("mq", "broker:order-broker:b-1111"),
        },
        Row {
            case: "an Amazon MSK cluster source",
            role_name: "esm-policy-msk",
            policy_name: "AWSLambdaMSKExecutionRole",
            read: "kafka:DescribeClusterV2",
            resource: resource("kafka", "cluster/orders/11111111-1111-1111-1111-111111111111-1"),
            other_read: "mq:DescribeBroker",
            other_resource: resource("mq", "broker:order-broker:b-1111"),
        },
        Row {
            case: "an Amazon SQS queue source",
            role_name: "esm-policy-sqs",
            policy_name: "AWSLambdaSQSQueueExecutionRole",
            read: "sqs:ReceiveMessage",
            resource: resource("sqs", "orders-queue"),
            other_read: "mq:DescribeBroker",
            other_resource: resource("mq", "broker:order-broker:b-1111"),
        },
        Row {
            // The member this suite was written for: the broker read Lambda makes before it
            // can connect to an Amazon MQ source at all, beside the read of the secret the
            // mapping authenticates with.
            case: "an Amazon MQ broker source",
            role_name: "esm-policy-mq",
            policy_name: "AWSLambdaAMQExecutionRole",
            read: "mq:DescribeBroker",
            resource: resource("mq", "broker:order-broker:b-1111"),
            other_read: "sqs:ReceiveMessage",
            other_resource: resource("sqs", "orders-queue"),
        },
    ]
}

/// Create the role `role_name` and attach `arn` to it, answering the ARN IAM minted for the
/// role — read off the response rather than constructed, so the simulation is addressed to
/// the principal IAM actually holds.
async fn role_carrying(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    arn: &str,
) -> String {
    let (status, body) = call(
        router,
        "CreateRole",
        &[
            ("RoleName", role_name),
            ("Path", SERVICE_ROLE_PATH),
            ("AssumeRolePolicyDocument", TRUST_POLICY),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole must succeed, got {status}: {body}"
    );
    let role_arn = element(&body, "Arn");
    let (status, attached) = call(
        router,
        "AttachRolePolicy",
        &[("RoleName", role_name), ("PolicyArn", arn)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AttachRolePolicy {arn} must succeed, got {status}: {attached}"
    );
    let (status, listed) =
        call(router, "ListAttachedRolePolicies", &[("RoleName", role_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListAttachedRolePolicies must succeed, got {status}: {listed}"
    );
    assert_eq!(
        elements(&listed, "PolicyArn"),
        vec![arn.to_string()],
        "case {case:?}: the role must carry the attachment it was given, got {listed}"
    );
    role_arn
}

/// The decision the simulation of `role_arn` reaches for one `(action, resource)` pair.
async fn decision(
    router: &MultiServiceRouter,
    case: &str,
    role_arn: &str,
    action: &str,
    resource: &str,
) -> String {
    let (status, body) = simulate(router, role_arn, &[action], &[resource], &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected SimulatePrincipalPolicy 200 for {action}, got {status}: {body}"
    );
    let reported = reported(&body);
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: one action was asked about, so one decision is reported, got {body}"
    );
    reported[0].1.clone()
}

/// RULE: every member of the published per-event-source execution-role family resolves, can
/// be attached to a role, and grants that source's own read and the log writes — and no other
/// source type's read.
#[tokio::test]
async fn each_event_sources_published_execution_policy_grants_that_sources_read() {
    let router = router();
    for row in rows() {
        let case = row.case;
        let arn = policy_arn(row.policy_name);

        // 1. The catalog resolves the ARN AWS publishes, at the path it publishes it under.
        let (status, read) = call(&router, "GetPolicy", &[("PolicyArn", &arn)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPolicy {arn} must resolve the published policy, got {status}: \
             {read}"
        );
        assert_eq!(
            (
                element(&read, "PolicyName"),
                element(&read, "Path"),
                element(&read, "IsAttachable"),
            ),
            (
                row.policy_name.to_string(),
                SERVICE_ROLE_PATH.to_string(),
                "true".to_string(),
            ),
            "case {case:?}: expected the published identity of {arn}, got {read}"
        );

        // 2. A role of this account may attach it.
        let role_arn = role_carrying(&router, case, row.role_name, &arn).await;

        // 3. What it grants: this source's own read and the log writes, and nothing of
        //    another source type.
        let group = log_group();
        for (action, resource, expected) in [
            (row.read, row.resource.as_str(), ALLOWED),
            (LOG_WRITE, group.as_str(), ALLOWED),
            (row.other_read, row.other_resource.as_str(), IMPLICIT_DENY),
        ] {
            let reached = decision(&router, case, &role_arn, action, resource).await;
            assert_eq!(
                reached, expected,
                "case {case:?}: expected {expected} for {action} on {resource} under {}, got \
                 {reached}",
                row.policy_name
            );
        }
    }
}
