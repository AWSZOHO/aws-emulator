// SPDX-License-Identifier: CC0-1.0

//! The HOLD a resource-based policy write leaves on the resource it was made against.
//!
//! RULE under test: while the newest resource-based policy write on a resource has not been
//! applied yet — the span between the write landing and the revision it left coming into
//! force, which is the same span an eventually consistent read lags by ("`PutResourcePolicy`
//! is an asynchronous operation", "the policy application is eventually consistent") — that
//! resource is one "that was already being updated… wait for the ongoing update to complete
//! and attempt the request again" (the `ResourceInUseException` doc, the error both
//! `PutResourcePolicy` and `DeleteResourcePolicy` model). So every further change to it is
//! refused with HTTP 400 `ResourceInUseException` and ONE sentence naming the table the held
//! resource belongs to, and nothing of the refused call is applied: a second put, a replacing
//! put and a delete of the policy, and the `DeleteTable` that would destroy the table
//! carrying it — which keeps serving its items meanwhile. Once the hold lapses the identical
//! calls are served.
//!
//! The rows span what the rule generalises over: WHICH change is attempted (remove the
//! policy, re-attach the same document, attach a different one, delete the table), and WHICH
//! of the two resources a policy attaches to carries the held write (a table and that table's
//! stream, each holding its own writes).
//!
//! Driven over the wire (`POST /` with `X-Amz-Target: DynamoDB_20120810.<Operation>`) through
//! the same `MultiServiceRouter` the emulator's front doors use, and every assertion reads
//! the outcome back through the service's own readers.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    call, describe_when_active, emulator, error_code, message, ok, POLL_INTERVAL, REGION,
};

/// How long a poll for the hold to lapse may take before the test calls it a defect:
/// generously more than the span itself, so a loaded or slow host is not one.
const LAPSE_DEADLINE: Duration = Duration::from_secs(60);

/// The item every row's table holds, so a refused `DeleteTable` can be shown to have
/// destroyed nothing.
fn kept_item() -> Value {
    json!({"id": {"S": "kept"}, "n": {"N": "7"}})
}

/// One policy document granting `action` to this emulator's account on `resource`.
fn document(action: &str, resource: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "grant",
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{}:root", engine::emulator_account_id())},
            "Action": [action],
            "Resource": [resource],
        }],
    })
    .to_string()
}

/// Create one table with a stream, hold one item in it, and report its ARN and its stream's.
async fn policy_table(router: &MultiServiceRouter, name: &str) -> (String, String) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "id", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "id", "AttributeType": "S"}],
            "StreamSpecification": {"StreamEnabled": true, "StreamViewType": "NEW_IMAGE"},
        }),
    )
    .await;
    let described = describe_when_active(router, name, name).await;
    ok(
        router,
        "PutItem",
        json!({"TableName": name, "Item": kept_item()}),
    )
    .await;
    (
        described["TableArn"].as_str().unwrap_or_default().to_string(),
        described["LatestStreamArn"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
    )
}

/// Which change one row attempts while the resource is held.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    /// Remove the policy the resource carries.
    Remove,
    /// Attach the document it already carries.
    Reattach,
    /// Attach a different document.
    Replace,
    /// Delete the table the held resource belongs to.
    DeleteTable,
}

impl Change {
    /// The operation this change is made with.
    fn operation(self) -> &'static str {
        match self {
            Self::Remove => "DeleteResourcePolicy",
            Self::Reattach | Self::Replace => "PutResourcePolicy",
            Self::DeleteTable => "DeleteTable",
        }
    }

    /// The request body it is made with, against the resource `arn` of table `table`.
    fn body(self, table: &str, arn: &str, attached: &str, other: &str) -> Value {
        match self {
            Self::Remove => json!({"ResourceArn": arn}),
            Self::Reattach => json!({"ResourceArn": arn, "Policy": attached}),
            Self::Replace => json!({"ResourceArn": arn, "Policy": other}),
            Self::DeleteTable => json!({"TableName": table}),
        }
    }
}

/// One served row: the resource whose policy write holds it, and the change that runs into
/// the hold.
struct Row {
    case: &'static str,
    /// The table the row works on, one per row so the rows cannot hold each other up.
    table: &'static str,
    /// Whether the held write was made against the table's stream rather than the table.
    on_stream: bool,
    /// The change attempted inside the hold.
    change: Change,
}

/// The `RevisionId` a policy write reported, held to the form the member takes.
fn revision_id(case: &str, body: &Value) -> String {
    let reported = body["RevisionId"].as_str().unwrap_or_default().to_string();
    assert!(
        !reported.is_empty()
            && reported.len() <= 255
            && reported.chars().all(|digit| digit.is_ascii_digit()),
        "case {case:?}: a revision id is 1..255 decimal digits, got {reported:?}"
    );
    reported
}

/// Wait for the hold to lapse, which is the instant the revision the write left becomes the
/// one an eventually consistent read reports: polled for the CONDITION, never slept out, so a
/// slow host only makes the loop go round again.
async fn hold_lapsed(router: &MultiServiceRouter, case: &str, arn: &str, revision: &str) {
    let deadline = Instant::now() + LAPSE_DEADLINE;
    loop {
        let (_, read) = call(router, "GetResourcePolicy", json!({"ResourceArn": arn})).await;
        if read["RevisionId"].as_str() == Some(revision) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the write to come into force as revision {revision}, last \
             {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn a_policy_write_still_being_applied_holds_every_further_change() {
    let router = emulator();

    let rows: [Row; 5] = [
        Row {
            case: "the policy removed inside the hold",
            table: "PolicyHoldRemove",
            on_stream: false,
            change: Change::Remove,
        },
        Row {
            case: "the same document re-attached inside the hold",
            table: "PolicyHoldReattach",
            on_stream: false,
            change: Change::Reattach,
        },
        Row {
            case: "a different document attached inside the hold",
            table: "PolicyHoldReplace",
            on_stream: false,
            change: Change::Replace,
        },
        Row {
            case: "the table deleted inside the hold",
            table: "PolicyHoldDeleteTable",
            on_stream: false,
            change: Change::DeleteTable,
        },
        Row {
            case: "the stream's own policy replaced inside its hold",
            table: "PolicyHoldStream",
            on_stream: true,
            change: Change::Replace,
        },
    ];

    for row in rows {
        let case = row.case;
        let (table_arn, stream_arn) = policy_table(&router, row.table).await;
        let arn = if row.on_stream {
            assert!(
                !stream_arn.is_empty(),
                "case {case:?}: the table reports the stream ARN a policy attaches to"
            );
            stream_arn
        } else {
            table_arn
        };
        let attached = document(
            if row.on_stream {
                "dynamodb:GetRecords"
            } else {
                "dynamodb:GetItem"
            },
            &arn,
        );
        let other = document(
            if row.on_stream {
                "dynamodb:DescribeStream"
            } else {
                "dynamodb:Query"
            },
            &arn,
        );

        // The write that holds the resource: accepted, and reporting the revision it left.
        let written = ok(
            &router,
            "PutResourcePolicy",
            json!({"ResourceArn": &arn, "Policy": &attached}),
        )
        .await;
        let revision = revision_id(case, &written);

        // THE DIVERGENCE: inside that hold, the change is refused rather than applied.
        let (status, refused) = call(
            &router,
            row.change.operation(),
            row.change.body(row.table, &arn, &attached, &other),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ResourceInUseException"),
            "case {case:?}: expected the held resource to refuse {}, got {status} with {refused}",
            row.change.operation()
        );
        let expected = format!(
            "Attempt to change a resource which is still in use: Table is pending previous \
             resource-based policy update: {}",
            row.table
        );
        let stated = message(&refused);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the message {expected:?}, got {stated:?}"
        );

        // Nothing of the refused call was applied: the table is there, ACTIVE, and still
        // serving the item it holds.
        let described = ok(&router, "DescribeTable", json!({"TableName": row.table})).await;
        assert_eq!(
            described["Table"]["TableStatus"],
            json!("ACTIVE"),
            "case {case:?}: a refused change leaves the table ACTIVE, got {described}"
        );
        let read = ok(
            &router,
            "GetItem",
            json!({
                "TableName": row.table,
                "Key": {"id": {"S": "kept"}},
                "ConsistentRead": true,
            }),
        )
        .await;
        assert_eq!(
            read["Item"],
            kept_item(),
            "case {case:?}: a refused change destroys no item, got {read}"
        );

        // ...and once the hold lapses the identical call is served.
        hold_lapsed(&router, case, &arn, &revision).await;
        let (status, served) = call(
            &router,
            row.change.operation(),
            row.change.body(row.table, &arn, &attached, &other),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {} to be served once the hold lapsed, got {status} with \
             {served}",
            row.change.operation()
        );
        if row.change == Change::DeleteTable {
            assert_eq!(
                served["TableDescription"]["TableStatus"],
                json!("DELETING"),
                "case {case:?}: the accepted delete reports the table going, got {served}"
            );
        } else {
            revision_id(case, &served);
        }
    }
}

#[tokio::test]
async fn a_policy_that_arrives_with_the_table_holds_nothing() {
    let router = emulator();
    let name = "PolicyHoldSeeded";
    let arn = engine::emulator_arn("dynamodb", REGION, &format!("table/{name}"));
    // "When you attach a resource-based policy while creating a table, the policy application
    // is strongly consistent" (`CreateTable$ResourcePolicy`): nothing is being applied after
    // such a create, so the table takes a policy change straight away.
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": name,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "id", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "id", "AttributeType": "S"}],
            "ResourcePolicy": document("dynamodb:GetItem", &arn),
        }),
    )
    .await;
    describe_when_active(&router, "seeded policy", name).await;

    let (status, served) = call(
        &router,
        "PutResourcePolicy",
        json!({"ResourceArn": &arn, "Policy": document("dynamodb:Query", &arn)}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case a policy attached by the create: no application is in flight, so the next write \
         is served, got {status} with {served}"
    );
    revision_id("a policy attached by the create", &served);
}
