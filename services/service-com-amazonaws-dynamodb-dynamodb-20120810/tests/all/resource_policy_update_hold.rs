// SPDX-License-Identifier: CC0-1.0

//! What a resource-based policy write that is STILL PROPAGATING does to the next change of
//! the same resource.
//!
//! RULE under test: the span between a policy write landing on a resource and the revision it
//! left coming into force is a property of what a READ reports — "`PutResourcePolicy` is an
//! asynchronous operation. If you issue a `GetResourcePolicy` request immediately after a
//! `PutResourcePolicy` request, DynamoDB might return your previous policy, if there was one,
//! or return the `PolicyNotFoundException`" (the `PutResourcePolicy` doc) — and it is NOT a
//! lock on the resource. Every further change is decided on the revision the WRITES have left
//! on it: a further attach, a removal, and the deletion of the table carrying the policy are
//! served inside that span, and a conditional one is answered on its `ExpectedRevisionId`
//! against that stored revision — "if the revision ID of the existing policy on the resource
//! doesn't match or if there's no policy attached to the resource, your request will be
//! rejected with a `PolicyNotFoundException`" (`PutResourcePolicy$ExpectedRevisionId`).
//! `ResourceInUseException` states the resource's OWN availability instead — "You attempted to
//! recreate an existing table. You tried to delete a table currently in the CREATING state"
//! (the `ResourceInUseException` doc) — which the table's status decides.
//!
//! The rows span what the rule generalises over: WHICH change follows the propagating write
//! (remove the policy, re-attach the same document, attach a different one, delete the table),
//! WHICH of the two resources a policy attaches to carries it (a table and that table's
//! stream, each holding its own writes), and — for the conditional calls — WHICH expectation
//! the request states (a revision nothing minted, and `NO_POLICY` against a resource that does
//! carry one). Each refusal is driven twice, once inside the propagation span and once after
//! it has settled, and both have to answer the same: a decision that moved with the
//! propagation would differ between the two.
//!
//! Driven over the wire (`POST /` with `X-Amz-Target: DynamoDB_20120810.<Operation>`) through
//! the same `MultiServiceRouter` the emulator's front doors use, and every assertion reads the
//! outcome back through the service's own readers. Nothing sleeps for a span: the waits poll
//! for the CONDITION under a generous deadline.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok, POLL_INTERVAL};

/// How long a poll for a propagating write to come into force may take before the suite calls
/// it a defect: generously more than the span itself, so a loaded or slow host is not one.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// The fixed opening of every `PolicyNotFoundException` message, written out here rather than
/// read off the crate under test: the WORDING is what these rows hold the service to.
const POLICY_NOT_FOUND_PREFIX: &str = "Resource-based policy not found for the provided ResourceArn: ";

/// The item every row's table holds, so a served `DeleteTable` can be told apart from one that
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

/// The ARN of the resource a row writes its policy against — the table, or that table's
/// stream — asserting the table reports the stream ARN a policy attaches to.
fn policy_resource(case: &str, on_stream: bool, table_arn: String, stream_arn: String) -> String {
    if on_stream {
        assert!(
            !stream_arn.is_empty(),
            "case {case:?}: the table reports the stream ARN a policy attaches to"
        );
        stream_arn
    } else {
        table_arn
    }
}

/// The actions the one statement of a read document states, in either spelling the IAM
/// grammar admits for a single-valued element: the store holds such an element in its
/// canonical form, so one action reads back as the value itself rather than as a list of one.
fn stated_actions(case: &str, read: &Value) -> Vec<String> {
    let text = read["Policy"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the read reports a policy document, got {read}"));
    let document: Value = serde_json::from_str(text).unwrap_or_else(|error| {
        panic!("case {case:?}: the reported document must be JSON, got {error} for {text}")
    });
    match &document["Statement"][0]["Action"] {
        Value::String(one) => vec![one.clone()],
        Value::Array(values) => values
            .iter()
            .map(|value| value.as_str().unwrap_or_default().to_string())
            .collect(),
        other => panic!("case {case:?}: a statement states the actions it grants, got {other}"),
    }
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

/// Wait for the write that left `revision` to come into force, which is the instant an
/// eventually consistent read starts reporting it: polled for the CONDITION, never slept out,
/// so a slow host only makes the loop go round again.
async fn propagation_settled(router: &MultiServiceRouter, case: &str, arn: &str, revision: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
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

/// Wait for the resource `arn` to report no policy at all, which is what a served removal
/// leaves behind once its propagation has fallen due.
async fn policy_gone(router: &MultiServiceRouter, case: &str, arn: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = call(router, "GetResourcePolicy", json!({"ResourceArn": arn})).await;
        if (status, error_code(&body).as_str()) == (400, "PolicyNotFoundException") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the removal to leave the resource without a policy, last \
             {status} with {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Wait for the table `name` to be gone, which is what a served `DeleteTable` leaves behind.
async fn table_gone(router: &MultiServiceRouter, case: &str, name: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = call(router, "DescribeTable", json!({"TableName": name})).await;
        if (status, error_code(&body).as_str()) == (400, "ResourceNotFoundException") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the accepted delete to destroy the table, last {status} with \
             {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Which change one row of the first table makes while the resource's newest write is still
/// propagating.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    /// Remove the policy the resource carries.
    Remove,
    /// Attach the document it already carries.
    Reattach,
    /// Attach a different document.
    Replace,
    /// Delete the table the written resource belongs to.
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

/// One row of the first table: the resource whose policy write is propagating, and the change
/// made while it is.
struct Row {
    case: &'static str,
    /// The table the row works on, one per row so the rows cannot interfere.
    table: &'static str,
    /// Whether the propagating write was made against the table's stream rather than the table.
    on_stream: bool,
    /// The change made inside the propagation span.
    change: Change,
}

#[tokio::test]
async fn a_policy_write_still_propagating_holds_no_further_change() {
    let router = emulator();

    let rows: [Row; 5] = [
        Row {
            case: "the policy removed inside the span",
            table: "PolicyHoldRemove",
            on_stream: false,
            change: Change::Remove,
        },
        Row {
            case: "the same document re-attached inside the span",
            table: "PolicyHoldReattach",
            on_stream: false,
            change: Change::Reattach,
        },
        Row {
            case: "a different document attached inside the span",
            table: "PolicyHoldReplace",
            on_stream: false,
            change: Change::Replace,
        },
        Row {
            case: "the table deleted inside the span",
            table: "PolicyHoldDeleteTable",
            on_stream: false,
            change: Change::DeleteTable,
        },
        Row {
            case: "the stream's own policy replaced inside its span",
            table: "PolicyHoldStream",
            on_stream: true,
            change: Change::Replace,
        },
    ];

    for row in rows {
        let case = row.case;
        let (table_arn, stream_arn) = policy_table(&router, row.table).await;
        let arn = policy_resource(case, row.on_stream, table_arn, stream_arn);
        let attached_action = if row.on_stream {
            "dynamodb:GetRecords"
        } else {
            "dynamodb:GetItem"
        };
        let other_action = if row.on_stream {
            "dynamodb:DescribeStream"
        } else {
            "dynamodb:Query"
        };
        let attached = document(attached_action, &arn);
        let other = document(other_action, &arn);

        // The write whose application is still outstanding: accepted, and reporting the
        // revision it left on the resource.
        let written = ok(
            &router,
            "PutResourcePolicy",
            json!({"ResourceArn": &arn, "Policy": &attached}),
        )
        .await;
        let revision = revision_id(case, &written);

        // Inside that span, the change is SERVED: the propagation is a read's lag, not a hold.
        let (status, served) = call(
            &router,
            row.change.operation(),
            row.change.body(row.table, &arn, &attached, &other),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {} to be served while the previous write propagates, got \
             {status} with {served}",
            row.change.operation()
        );

        // ...and what it asked for really happened, read back through this service's own
        // readers once the change it made has itself come into force.
        match row.change {
            Change::Remove => {
                assert_eq!(
                    revision_id(case, &served),
                    revision,
                    "case {case:?}: a removal reports the revision it removed, got {served}"
                );
                policy_gone(&router, case, &arn).await;
            }
            Change::Reattach => {
                assert_eq!(
                    revision_id(case, &served),
                    revision,
                    "case {case:?}: re-attaching the stored document reports the revision the \
                     resource already carries, got {served}"
                );
                propagation_settled(&router, case, &arn, &revision).await;
            }
            Change::Replace => {
                let replaced = revision_id(case, &served);
                assert_ne!(
                    replaced, revision,
                    "case {case:?}: a different document is a new revision, got {served}"
                );
                propagation_settled(&router, case, &arn, &replaced).await;
                let read = ok(&router, "GetResourcePolicy", json!({"ResourceArn": &arn})).await;
                assert_eq!(
                    stated_actions(case, &read),
                    vec![other_action.to_string()],
                    "case {case:?}: the document the served attach left is the one in force, got \
                     {read}"
                );
            }
            Change::DeleteTable => {
                assert_eq!(
                    served["TableDescription"]["TableStatus"],
                    json!("DELETING"),
                    "case {case:?}: the accepted delete reports the table going, got {served}"
                );
                table_gone(&router, case, row.table).await;
            }
        }
    }
}

/// What a conditional call states as its `ExpectedRevisionId`.
#[derive(Clone, Copy)]
enum Expectation {
    /// A revision id of the right form that no write on this resource ever minted.
    Unminted,
    /// `NO_POLICY`, which asks for the ABSENCE of a policy on a resource that carries one.
    NoPolicy,
}

/// One row of the conditional table: the resource carrying the propagating write, the call
/// made against it, and the expectation that call states.
struct Conditioned {
    case: &'static str,
    table: &'static str,
    on_stream: bool,
    /// The conditional call: a further attach, or the removal of the policy.
    operation: &'static str,
    expectation: Expectation,
}

#[tokio::test]
async fn a_conditional_call_inside_the_span_is_decided_on_the_stored_revision() {
    let router = emulator();

    let rows: [Conditioned; 3] = [
        Conditioned {
            case: "an attach naming a revision nothing minted",
            table: "PolicyRevisionAttach",
            on_stream: false,
            operation: "PutResourcePolicy",
            expectation: Expectation::Unminted,
        },
        Conditioned {
            case: "an attach asking for no policy at all",
            table: "PolicyRevisionNoPolicy",
            on_stream: false,
            operation: "PutResourcePolicy",
            expectation: Expectation::NoPolicy,
        },
        Conditioned {
            case: "a removal naming a revision nothing minted, on the stream's own policy",
            table: "PolicyRevisionStream",
            on_stream: true,
            operation: "DeleteResourcePolicy",
            expectation: Expectation::Unminted,
        },
    ];

    for row in rows {
        let case = row.case;
        let (table_arn, stream_arn) = policy_table(&router, row.table).await;
        let arn = policy_resource(case, row.on_stream, table_arn, stream_arn);
        let attached = document(
            if row.on_stream {
                "dynamodb:GetRecords"
            } else {
                "dynamodb:GetItem"
            },
            &arn,
        );
        let written = ok(
            &router,
            "PutResourcePolicy",
            json!({"ResourceArn": &arn, "Policy": &attached}),
        )
        .await;
        let revision = revision_id(case, &written);

        // A revision id of the modelled form that no write minted: the stored one with a digit
        // appended, so it is never the revision the resource actually carries.
        let expected_revision = match row.expectation {
            Expectation::Unminted => format!("{revision}0"),
            Expectation::NoPolicy => "NO_POLICY".to_string(),
        };
        let mut request = json!({
            "ResourceArn": &arn,
            "ExpectedRevisionId": &expected_revision,
        });
        if row.operation == "PutResourcePolicy" {
            request["Policy"] = json!(&attached);
        }

        // The refusal names the revision the request asked for and the one the WRITES have
        // left on the resource, which is what tells a stale revision from a policy that is
        // not there.
        let expected_message = format!(
            "{POLICY_NOT_FOUND_PREFIX}Requested update for policy with revision id \
             {expected_revision}, but the policy associated to target table {} has revision id \
             {revision}.",
            row.table
        );

        // Inside the propagation span: decided on the stored revision, so the modelled
        // not-found refusal rather than the resource's availability.
        let (status, refused) = call(&router, row.operation, request.clone()).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "PolicyNotFoundException"),
            "case {case:?}: expected {} inside the span to be decided on the stored revision, got \
             {status} with {refused}",
            row.operation
        );
        let stated = message(&refused);
        assert_eq!(
            stated, expected_message,
            "case {case:?}: expected the message {expected_message:?}, got {stated:?}"
        );

        // ...and the identical call answers the identical refusal once that write has come
        // into force: the decision follows the stored revision, never the propagation.
        propagation_settled(&router, case, &arn, &revision).await;
        let (settled_status, settled) = call(&router, row.operation, request).await;
        assert_eq!(
            (settled_status, error_code(&settled), message(&settled)),
            (status, error_code(&refused), stated),
            "case {case:?}: the answer must not move with the propagation, got {settled_status} \
             with {settled}"
        );

        // Nothing of either refused call was applied: the revision the accepted write left is
        // still the one the resource carries.
        let read = ok(&router, "GetResourcePolicy", json!({"ResourceArn": &arn})).await;
        assert_eq!(
            revision_id(case, &read),
            revision,
            "case {case:?}: a refused conditional call changes no revision, got {read}"
        );
    }
}

#[tokio::test]
async fn a_conditional_attach_naming_the_stored_revision_is_served_inside_the_span() {
    let router = emulator();
    let case = "an attach naming the revision the propagating write left";
    let table = "PolicyRevisionMatched";
    let (arn, _) = policy_table(&router, table).await;

    let attached = document("dynamodb:GetItem", &arn);
    let other_action = "dynamodb:Query";
    let other = document(other_action, &arn);
    let written = ok(
        &router,
        "PutResourcePolicy",
        json!({"ResourceArn": &arn, "Policy": &attached}),
    )
    .await;
    let revision = revision_id(case, &written);

    // The positive control: the expectation the stored revision satisfies is served while that
    // very write is still propagating, so what the rows above refuse is the EXPECTATION and
    // not the propagation.
    let (status, served) = call(
        &router,
        "PutResourcePolicy",
        json!({
            "ResourceArn": &arn,
            "Policy": &other,
            "ExpectedRevisionId": &revision,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the satisfied expectation to be served, got {status} with \
         {served}"
    );
    let replaced = revision_id(case, &served);
    assert_ne!(
        replaced, revision,
        "case {case:?}: the accepted attach is a new revision, got {served}"
    );

    propagation_settled(&router, case, &arn, &replaced).await;
    let read = ok(&router, "GetResourcePolicy", json!({"ResourceArn": &arn})).await;
    assert_eq!(
        stated_actions(case, &read),
        vec![other_action.to_string()],
        "case {case:?}: the document the served attach left is the one in force, got {read}"
    );
}
