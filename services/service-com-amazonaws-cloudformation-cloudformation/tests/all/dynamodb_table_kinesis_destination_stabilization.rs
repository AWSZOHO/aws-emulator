// SPDX-License-Identifier: CC0-1.0

//! The stabilization of an `AWS::DynamoDB::Table` whose `KinesisStreamSpecification` declares
//! a replication destination: the stack holds the table's creation open until DynamoDB reports
//! that destination replicating, and gives up on one that service will never bring up.
//!
//! RULE: a stack reports a resource created only once the owning service reports every setting
//! the declaration asked for IN FORCE, and when that service settles such a setting in a status
//! it reports a change it is NOT GOING TO BRING ABOUT in, the resource DID NOT STABILIZE — the
//! stack records its failure with the provider's own did-not-stabilize report under
//! `HandlerErrorCode: NotStabilized`, rolls the deployment back and removes what the create
//! made, rather than publishing a resource whose declared configuration can never work.
//!
//! The setting this suite drives it through is the Kinesis destination, whose
//! `DestinationStatus` is the one of the type's four with a status for a setting that service
//! gave up on (`ENABLE_FAILED`): a destination replicates in `ACTIVE`, and DynamoDB settles one
//! whose `StreamArn` resolves to no stream of the table's Region in `ENABLE_FAILED` instead.
//!
//! The rows differ along what the rule generalises over — WHY the declared ARN resolves to no
//! stream: a stream never created, one of another Region, one of another account, and a value
//! that is no stream ARN at all; the control row is the same template over a stream that really
//! is there, which is what the failing rows must be distinguished from.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::dynamodb_table_resources::{describe_table, dynamodb, failure_reasons};
use crate::dynamodb_table_settings::{wait_for_stack_status, POLL_INTERVAL};
use crate::harness::failed_resource_reason;
use crate::stack_lifecycle::{
    create_stack, kinesis_in, resource_event_statuses, router, stream_arn_in, REGION,
};

/// The `StackStatus` values the rows settle on.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The logical id every row declares its table under, which the failed resource's own event is
/// recorded against.
const LOGICAL_ID: &str = "Table";

/// The `ResourceStatus` a resource whose creation failed is reported in.
const CREATE_FAILED: &str = "CREATE_FAILED";

/// The name of the Kinesis data stream the control row replicates to, created through that
/// service's own wire before the stacks are deployed.
const LIVE_STREAM: &str = "live-item-changes";

/// How long a row of THIS suite goes on asking, at the shared interval
/// ([`crate::dynamodb_table_settings::POLL_INTERVAL`]).
///
/// Longer than the settings suite's own budget because a row here owes more of DynamoDB's
/// spans: the table's creation, the destination's enable, and — for a row that fails — the
/// rollback's delete of the table. Generous so a loaded machine is slower than those spans
/// without the rule being any different, and a row that never settles reports rather than
/// running on.
const POLLS: usize = 1_200;

/// One row: a stack whose single table declares a destination, the ARN it declares, and whether
/// that ARN resolves to a stream of the Region the stack deploys in.
struct Row {
    case: &'static str,
    stack: &'static str,
    table: &'static str,
    stream_arn: String,
    resolves: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the control: a destination whose stream really is there",
            stack: "ddb-kinesis-live",
            table: "kinesis-live-table",
            stream_arn: stream_arn_in(REGION, LIVE_STREAM),
            resolves: true,
        },
        Row {
            case: "a stream of this Region that was never created",
            stack: "ddb-kinesis-absent",
            table: "kinesis-absent-table",
            stream_arn: stream_arn_in(REGION, "never-created-stream"),
            resolves: false,
        },
        Row {
            case: "a stream of ANOTHER Region, under a name this Region does hold",
            stack: "ddb-kinesis-other-region",
            table: "kinesis-other-region-table",
            stream_arn: stream_arn_in("eu-west-1", LIVE_STREAM),
            resolves: false,
        },
        Row {
            case: "a stream of another ACCOUNT, under a name this account does hold",
            stack: "ddb-kinesis-other-account",
            table: "kinesis-other-account-table",
            stream_arn: format!("arn:aws:kinesis:{REGION}:111122223333:stream/{LIVE_STREAM}"),
            resolves: false,
        },
        Row {
            // `StreamArn` is bounded at 37..1024 and carries no other constraint
            // (`smithy_query(query="shape",shape="StreamArn")` of the DynamoDB model), so a
            // value this long is ACCEPTED by the declaration and resolves to nothing.
            case: "a value that clears the length bound and is no stream ARN at all",
            stack: "ddb-kinesis-not-an-arn",
            table: "kinesis-not-an-arn-table",
            stream_arn: "a-value-that-is-not-a-stream-arn-at-all".to_string(),
            resolves: false,
        },
    ]
}

/// The template one row deploys: one table, replicating its item-level changes to the
/// destination the row declares.
fn template(table_name: &str, stream_arn: &str) -> String {
    json!({
        "Resources": {
            LOGICAL_ID: {
                "Type": "AWS::DynamoDB::Table",
                "Properties": {
                    "TableName": table_name,
                    "BillingMode": "PAY_PER_REQUEST",
                    "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
                    "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                    "KinesisStreamSpecification": {"StreamArn": stream_arn},
                },
            },
        },
    })
    .to_string()
}

/// What `DescribeKinesisStreamingDestination` reports for `table`: the status of the record it
/// holds for `stream_arn`, polled until it is `wanted` or the deadline passes.
async fn wait_for_destination_status(
    router: &MultiServiceRouter,
    table: &str,
    stream_arn: &str,
    wanted: &str,
) -> String {
    let mut last = String::new();
    for _ in 0..POLLS {
        let (_, answered) = dynamodb(
            router,
            "DescribeKinesisStreamingDestination",
            &json!({"TableName": table}),
        )
        .await;
        last = answered
            .pointer("/KinesisDataStreamDestinations")
            .and_then(Value::as_array)
            .and_then(|records| {
                records
                    .iter()
                    .find(|record| {
                        record.get("StreamArn").and_then(Value::as_str) == Some(stream_arn)
                    })
                    .and_then(|record| record.get("DestinationStatus"))
                    .and_then(Value::as_str)
            })
            .unwrap_or_default()
            .to_string();
        if last == wanted {
            return last;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    last
}

/// The error code and message DynamoDB answers a read of `table` with, or `None` while that
/// service still holds the table — polled until it holds none or the deadline passes.
///
/// A rollback deletes the table the failed create made, and DynamoDB reports a deleted table
/// `DELETING` until its own span falls due, so the read is taken again until that service
/// answers that it holds no such table.
async fn wait_until_no_table(router: &MultiServiceRouter, table: &str) -> Option<(String, String)> {
    for _ in 0..POLLS {
        let asked = json!({"TableName": table});
        let (status, answered) = dynamodb(router, "DescribeTable", &asked).await;
        if status != 200 {
            let code = answered
                .get("__type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .rsplit(['#', '.'])
                .next()
                .unwrap_or_default()
                .to_string();
            let message = answered
                .get("message")
                .or_else(|| answered.get("Message"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            return Some((code, message));
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    None
}

/// Every row: the destination that RESOLVES reaches `ACTIVE` and its stack completes, and every
/// one that resolves to no stream of the table's Region fails the resource as one that did not
/// stabilize — the stack rolls back, the table's single `CREATE_FAILED` event carries the
/// provider's did-not-stabilize report under `NotStabilized`, and DynamoDB holds no such table
/// afterwards.
#[tokio::test]
async fn a_declared_kinesis_destination_that_never_comes_up_fails_the_table_to_stabilize() {
    let router = router();
    // The one stream that really exists, created through Kinesis's own wire first: the control
    // row's destination resolves against that service's registry, and the rows naming another
    // Region or another account name THIS stream, so what fails them is the resolution and not
    // the name.
    let (status, answered) = kinesis_in(
        &router,
        REGION,
        "CreateStream",
        &json!({"StreamName": LIVE_STREAM, "ShardCount": 1}),
    )
    .await;
    assert_eq!(
        status, 200,
        "creating the Kinesis stream {LIVE_STREAM:?}: expected HTTP 200, got {status} with \
         {answered}"
    );

    for row in rows() {
        let case = row.case;
        let (status, answer) = create_stack(
            &router,
            row.stack,
            &template(row.table, &row.stream_arn),
            &[],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} {answer}"
        );

        if row.resolves {
            let (reported, described) =
                wait_for_stack_status(&router, row.stack, CREATE_COMPLETE, POLLS).await;
            assert_eq!(
                reported, CREATE_COMPLETE,
                "case {case:?}: expected the stack to reach {CREATE_COMPLETE}, got {reported:?} \
                 because {:?} in {described}",
                failure_reasons(&router, row.stack).await
            );
            // And the destination the declaration asked for is the one DynamoDB reports
            // replicating, by the ARN the template named.
            let destination =
                wait_for_destination_status(&router, row.table, &row.stream_arn, "ACTIVE").await;
            assert_eq!(
                destination, "ACTIVE",
                "case {case:?}: expected DynamoDB to report the destination {:?} ACTIVE on the \
                 table the completed stack published, got {destination:?}",
                row.stream_arn
            );
            assert!(
                describe_table(&router, row.table).await.is_some(),
                "case {case:?}: expected DynamoDB to hold the table {:?} the stack reports \
                 created, got no table at all",
                row.table
            );
            continue;
        }

        let (reported, described) =
            wait_for_stack_status(&router, row.stack, ROLLBACK_COMPLETE, POLLS).await;
        assert_eq!(
            reported, ROLLBACK_COMPLETE,
            "case {case:?}: expected the destination that never comes up to fail the table and \
             roll the stack back to {ROLLBACK_COMPLETE}, got {reported:?} because {:?} in \
             {described}",
            failure_reasons(&router, row.stack).await
        );

        // The table failed as a resource that DID NOT STABILIZE: the provider's own report,
        // quoted in the envelope a provider answer is reported in, under the class for exactly
        // that. The request token inside it is the resource request's own, so the fixed text
        // around it is what is asserted.
        let reason = failed_resource_reason(
            case,
            &router,
            REGION,
            row.stack,
            LOGICAL_ID,
            CREATE_FAILED,
        )
        .await;
        let opening = format!(
            "Resource handler returned message: \"Resource of type 'AWS::DynamoDB::Table' with \
             identifier '{}' did not stabilize.\" (RequestToken: ",
            row.table
        );
        assert!(
            reason.starts_with(&opening),
            "case {case:?}: expected the failure reason to open {opening:?}, got {reason:?}"
        );
        assert!(
            reason.ends_with(", HandlerErrorCode: NotStabilized)"),
            "case {case:?}: expected the failure reason to close under HandlerErrorCode \
             NotStabilized, got {reason:?}"
        );

        // ONE such failure is recorded for the resource, not a report per poll of the stack.
        let failures = resource_event_statuses(&router, case, row.stack, LOGICAL_ID)
            .await
            .into_iter()
            .filter(|status| status == CREATE_FAILED)
            .count();
        assert_eq!(
            failures, 1,
            "case {case:?}: expected exactly one {CREATE_FAILED} event for the table, got \
             {failures}"
        );

        // And the table the failed create had made is removed again, so a client reading it
        // through DynamoDB is answered that there is no such table.
        let answered = wait_until_no_table(&router, row.table).await;
        assert_eq!(
            answered,
            Some((
                "ResourceNotFoundException".to_string(),
                format!("Requested resource not found: Table: {} not found", row.table),
            )),
            "case {case:?}: expected DynamoDB to hold no table for the rolled-back create of \
             {:?}, got {answered:?}",
            row.table
        );
    }
}
