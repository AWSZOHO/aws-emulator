// SPDX-License-Identifier: CC0-1.0

//! WHAT one synchronous EXPRESS run of a `Task` state whose `Resource` names Amazon SQS's
//! batch delete through the AWS SDK integration family puts out when the batch mixes handles
//! the queue minted with values it never minted, and WHAT the queue then holds — driven
//! across the three services the question spans, mounted on ONE engine exactly as
//! `core/router/src/lib.rs` mounts them.
//!
//! RULE: a batch delete judges each entry on its own and reports the outcome per entry —
//! an entry naming a message the queue holds, or one whose handle a delete already consumed,
//! is reported in `Successful` under the `Id` the request gave it, and an entry carrying a
//! value the queue addressed never minted is reported in `Failed` under that same `Id` with
//! the sender's fault and the code the single-message refusal of that handle carries — so
//! the call answers a success whatever mixture of the two it was handed, the messages its
//! successful entries named are gone for good, and every message the batch did not name is
//! handed over again once the visibility timeout its receive set lapses.
//!
//! Where each half comes from:
//!
//! * "The result of the action on each message is reported individually in the response.
//!   Because the batch request can result in a combination of successful and unsuccessful
//!   actions, you should check for batch errors even when the call returns an HTTP status
//!   code of 200" (`smithy_query(query="operation",operation="DeleteMessageBatch",
//!   model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/
//!   com-amazonaws-sqs-amazonsqs.json")`), whose `Failed` member is a
//!   `BatchResultErrorEntryList` — each entry an `Id`, a `SenderFault`, a `Code` and a
//!   `Message` (`smithy_query(query="shape",shape="BatchResultErrorEntry")`).
//! * The code a handle the queue cannot resolve earns is the `awsQueryError` code of the
//!   refusal the single-message delete answers for it, `ReceiptHandleIsInvalid`
//!   (`smithy_query(query="shape",shape="ReceiptHandleIsInvalid")`).
//! * The AWS SDK integration family names an operation of a service by that service's SDK
//!   token and the operation in lowerCamelCase, and performs it as the state machine's
//!   execution role; the action that role is judged by is the one Amazon SQS publishes the
//!   call under, `sqs:DeleteMessage`, over the queue's own ARN.
//! * `StartSyncExecution` answers `status` and `output` for the EXPRESS run it just
//!   completed (`smithy_query(query="operation",operation="StartSyncExecution")`), which is
//!   how such a run's result is observed at all — and it is the one call, so a client driving
//!   a queue through a workflow gets the batch's outcome back from it rather than having to
//!   wait for anything.
//!
//! The rows differ along what the rule generalises over: how many entries name a live
//! handle, how many name a value the queue never minted and in which FORM that value is
//! written (one in the alphabet an encoded handle uses, one holding characters no such token
//! does), whether an entry repeats a handle another entry of the same batch already consumed,
//! and how many messages the batch leaves untouched.
//!
//! Three crates have to agree for the rule to hold — Step Functions runs the call, IAM holds
//! the document it is judged against, and Amazon SQS holds the queue and serves it — so the
//! suite lives here rather than in any of them. The emulator, the IAM caller, the trust
//! document, the Step Functions and Amazon SQS callers and the statement builders are
//! `crate::sfn_task_target_authorization`'s; `tests/all/main.rs` is one crate root, so this
//! suite borrows them rather than writing them a second time.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::sfn_task_target_authorization::{
    allow, emulator, logs_only, queue, role, sfn, sqs, string,
};

/// The `Resource` the AWS SDK integration family names Amazon SQS's batch delete by: that
/// family's token for the service and the operation in lowerCamelCase.
const RESOURCE: &str = "arn:aws:states:::aws-sdk:sqs:deleteMessageBatch";

/// The action Amazon SQS publishes the batch delete under: "the following actions are also
/// available for the corresponding batch actions: SendMessageBatch, DeleteMessageBatch, and
/// ChangeMessageVisibilityBatch".
const DELETE_ACTION: &str = "sqs:DeleteMessage";

/// The code a batch entry carrying a value the queue addressed never minted fails under.
const INVALID_HANDLE_CODE: &str = "ReceiptHandleIsInvalid";

/// The sentence Amazon SQS answers for a value supplied where a receipt handle was expected
/// that is not written as one at all: fixed text with nothing of the request in it.
const INVALID_HANDLE_MESSAGE: &str = "The input receipt handle is invalid.";

/// How long the receive each row makes holds the messages it was handed for, in seconds —
/// the span this caller ASKS for, which is what decides when an untouched message is handed
/// over again. Short, because the read-back waits for it to lapse.
const VISIBILITY_TIMEOUT: i64 = 2;

/// How long one receive waits for a message that has not arrived yet, in seconds.
const WAIT_TIME: i64 = 5;

/// How long a read-back waits for the untouched messages to be handed over again. Generous,
/// so a loaded host cannot fail a row the emulator is still working through — the row waits
/// for the CONDITION, not for a span.
const PATIENCE: Duration = Duration::from_secs(90);

/// How long one look at the queue waits before looking again.
const POLL: Duration = Duration::from_millis(50);

/// An EXPRESS state machine whose one `Task` state runs the batch delete over the queue and
/// the entries the execution's own input names; answers its ARN.
async fn express_machine(router: &MultiServiceRouter, name: &str, role_arn: &str) -> String {
    let definition = json!({
        "StartAt": "Delete",
        "States": {
            "Delete": {
                "Type": "Task",
                "Resource": RESOURCE,
                "Parameters": { "QueueUrl.$": "$.queue", "Entries.$": "$.entries" },
                "End": true,
            },
        },
    })
    .to_string();
    let created = sfn(
        router,
        "CreateStateMachine",
        &json!({
            "name": name,
            "definition": definition,
            "roleArn": role_arn,
            "type": "EXPRESS",
        }),
    )
    .await;
    string(&created, "stateMachineArn")
}

/// Run `machine_arn` to completion in the one call an EXPRESS workflow is run by, require
/// the terminal success, and answer the batch result it put out.
async fn ran(
    router: &MultiServiceRouter,
    machine_arn: &str,
    queue_url: &str,
    entries: &[Value],
    case: &str,
) -> Value {
    let input = json!({ "queue": queue_url, "entries": entries }).to_string();
    let answered = sfn(
        router,
        "StartSyncExecution",
        &json!({ "stateMachineArn": machine_arn, "input": input }),
    )
    .await;
    assert_eq!(
        (
            answered.get("status").and_then(Value::as_str),
            answered.get("error").and_then(Value::as_str),
        ),
        (Some("SUCCEEDED"), None),
        "case {case:?}: expected the run to reach a terminal success, got {answered:?}"
    );
    match answered.get("output").and_then(Value::as_str) {
        Some(text) => serde_json::from_str(text).unwrap_or_else(|error| {
            panic!("case {case:?}: expected JSON output, got {error} in {answered:?}")
        }),
        None => panic!("case {case:?}: expected the run's own output in {answered:?}"),
    }
}

/// The `Id`s a batch result lists under `member`, in the order the answer carries them.
fn entry_ids(result: &Value, member: &str) -> Vec<String> {
    result
        .get(member)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| string(entry, "Id"))
        .collect()
}

/// One message as a receive hands it over: the body it carries and the handle minted for it.
#[derive(Debug, Clone)]
struct Handed {
    body: String,
    receipt_handle: String,
}

/// One receive of up to ten messages, holding what it hands over for `visibility` seconds and
/// waiting `wait` seconds for a message that has not arrived yet.
async fn received(
    router: &MultiServiceRouter,
    queue_url: &str,
    visibility: i64,
    wait: i64,
) -> Vec<Handed> {
    let answered = sqs(
        router,
        "ReceiveMessage",
        &json!({
            "QueueUrl": queue_url,
            "MaxNumberOfMessages": 10,
            "WaitTimeSeconds": wait,
            "VisibilityTimeout": visibility,
        }),
    )
    .await;
    answered
        .get("Messages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|message| Handed {
            body: string(message, "Body"),
            receipt_handle: string(message, "ReceiptHandle"),
        })
        .collect()
}

/// The body every message of `row` carries at `index`, so a row reads back what it sent.
fn body(case_index: usize, index: usize) -> String {
    format!("batch-{case_index}-message-{index}")
}

/// A value supplied where a receipt handle was expected that NO queue of this store minted —
/// the "stale handle" half of the batch. The two forms differ in one thing only: whether the
/// value is written in the alphabet an encoded handle uses, which is what decides whether the
/// refusal quotes it back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stale {
    /// Holds characters no encoded token does, so the refusal states the class alone.
    NotAToken,
    /// Written in a handle's own alphabet, so the refusal names which value was refused.
    Token,
}

impl Stale {
    /// The value itself.
    fn handle(self) -> &'static str {
        match self {
            // A hyphen is in no encoded token's alphabet.
            Self::NotAToken => "stale-receipt-handle",
            Self::Token => "AQEBc3RhbGVoYW5kbGU",
        }
    }

    /// The sentence the entry carrying it fails with.
    fn message(self) -> String {
        match self {
            Self::NotAToken => INVALID_HANDLE_MESSAGE.to_string(),
            Self::Token => format!(
                "The input receipt handle {:?} is not a valid receipt handle.",
                self.handle()
            ),
        }
    }
}

/// One row of the table.
struct Row {
    case: &'static str,
    /// How many messages the row sends before the batch.
    sent: usize,
    /// Which of those messages the batch's live entries name, by their position.
    deleted: &'static [usize],
    /// Whether a further entry repeats the FIRST deleted message's handle, which is a delete
    /// of a handle the same batch has already consumed.
    repeats_the_first: bool,
    /// The values the batch supplies that no queue minted, each its own entry.
    stale: &'static [Stale],
}

/// The rows: every mixture of live and stale entries the rule has to answer the same way.
const ROWS: &[Row] = &[
    Row {
        case: "one live handle beside one value that is written as no handle at all",
        sent: 2,
        deleted: &[0],
        repeats_the_first: false,
        stale: &[Stale::NotAToken],
    },
    Row {
        case: "one live handle beside a value written in a handle's own alphabet",
        sent: 2,
        deleted: &[0],
        repeats_the_first: false,
        stale: &[Stale::Token],
    },
    Row {
        case: "every entry live, with one message left untouched",
        sent: 3,
        deleted: &[0, 1],
        repeats_the_first: false,
        stale: &[],
    },
    Row {
        case: "nothing but stale values, in both forms",
        sent: 1,
        deleted: &[],
        repeats_the_first: false,
        stale: &[Stale::NotAToken, Stale::Token],
    },
    Row {
        case: "a live handle this same batch already consumed, repeated",
        sent: 2,
        deleted: &[0],
        repeats_the_first: true,
        stale: &[Stale::NotAToken],
    },
];

/// The `Id` the row gives the entry naming the message at `position`.
fn live_id(position: usize) -> String {
    format!("live-{position}")
}

/// The `Id` the row gives its `index`th stale entry.
fn stale_id(index: usize) -> String {
    format!("stale-{index}")
}

/// RULE: the batch reports each entry on its own — the live ones successful, the stale ones
/// failed with the sender's fault and the invalid-handle code — the run ends SUCCEEDED, and
/// the queue then hands over every message the batch did not name and none that it did.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_sdk_batch_delete_task_reports_each_entry_on_its_own_and_deletes_only_those() {
    let router = emulator();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let (queue_url, queue_arn) = queue(&router, &format!("sdk-batch-delete-{index}")).await;
        let role_arn = role(
            &router,
            &format!("SfnBatchDeleteRole{index}"),
            &json!({
                "Version": "2012-10-17",
                "Statement": [logs_only(), allow(DELETE_ACTION, &queue_arn)],
            }),
        )
        .await;
        let machine_arn =
            express_machine(&router, &format!("sdk-batch-delete-{index}"), &role_arn).await;

        for position in 0..row.sent {
            sqs(
                &router,
                "SendMessage",
                &json!({ "QueueUrl": queue_url, "MessageBody": body(index, position) }),
            )
            .await;
        }
        // Every message that was sent is handed over by the ONE receive that asks for up to
        // ten of them: a consumer draining a queue it has just filled does not have to poll
        // again for the rest.
        let mut handed = received(&router, &queue_url, VISIBILITY_TIMEOUT, WAIT_TIME).await;
        handed.sort_by(|left, right| left.body.cmp(&right.body));
        let bodies: Vec<String> = handed.iter().map(|one| one.body.clone()).collect();
        let expected_bodies: Vec<String> = (0..row.sent).map(|at| body(index, at)).collect();
        assert_eq!(
            bodies, expected_bodies,
            "case {case:?}: expected one receive to hand over every message sent"
        );

        // The batch: the live entries first, then the one repeating a consumed handle, then
        // the stale ones — so the answer's own ordering is read off a request that mixes them.
        let mut entries: Vec<Value> = row
            .deleted
            .iter()
            .map(|position| {
                json!({
                    "Id": live_id(*position),
                    "ReceiptHandle": handed[*position].receipt_handle,
                })
            })
            .collect();
        let mut expected_successful: Vec<String> =
            row.deleted.iter().copied().map(live_id).collect();
        if row.repeats_the_first {
            let first = *row
                .deleted
                .first()
                .expect("a row repeating a handle names one");
            entries.push(json!({
                "Id": "repeat",
                "ReceiptHandle": handed[first].receipt_handle,
            }));
            expected_successful.push("repeat".to_string());
        }
        for (at, stale) in row.stale.iter().enumerate() {
            entries.push(json!({ "Id": stale_id(at), "ReceiptHandle": stale.handle() }));
        }

        let result = ran(&router, &machine_arn, &queue_url, &entries, case).await;
        assert_eq!(
            entry_ids(&result, "Successful"),
            expected_successful,
            "case {case:?}: expected the live entries to succeed, got {result:?}"
        );
        let failed = result
            .get("Failed")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            failed.len(),
            row.stale.len(),
            "case {case:?}: expected one failure per stale entry, got {result:?}"
        );
        for (at, (stale, entry)) in row.stale.iter().zip(failed.iter()).enumerate() {
            assert_eq!(
                (
                    string(entry, "Id"),
                    string(entry, "Code"),
                    string(entry, "Message"),
                    entry.get("SenderFault").and_then(Value::as_bool),
                ),
                (
                    stale_id(at),
                    INVALID_HANDLE_CODE.to_string(),
                    stale.message(),
                    Some(true),
                ),
                "case {case:?}: expected the entry Amazon SQS fails a stale handle with, got \
                 {entry:?}"
            );
        }

        // The read-back: the messages the batch did not name come back once the visibility
        // timeout their receive set lapses, and the ones it deleted never do. Nothing is
        // held by these looks (`VisibilityTimeout` 0), so what the queue holds does not
        // change under them.
        let untouched: BTreeSet<String> = (0..row.sent)
            .filter(|position| !row.deleted.contains(position))
            .map(|position| body(index, position))
            .collect();
        let gone: BTreeSet<String> = row
            .deleted
            .iter()
            .map(|position| body(index, *position))
            .collect();
        let began = Instant::now();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        loop {
            for one in received(&router, &queue_url, 0, 0).await {
                seen.insert(one.body);
            }
            assert!(
                seen.is_disjoint(&gone),
                "case {case:?}: expected a deleted message never to come back, got {seen:?}"
            );
            if untouched.iter().all(|one| seen.contains(one)) {
                break;
            }
            assert!(
                began.elapsed() < PATIENCE,
                "case {case:?}: expected {untouched:?} to be handed over again, got {seen:?}"
            );
            ::tokio::time::sleep(POLL).await;
        }
        let left: BTreeSet<String> = received(&router, &queue_url, 0, 0)
            .await
            .into_iter()
            .map(|one| one.body)
            .collect();
        assert_eq!(
            left, untouched,
            "case {case:?}: expected the queue to hold exactly the untouched messages"
        );
    }
}

/// RULE, the half a client driving a queue through a workflow depends on first: a role
/// created a moment earlier is usable at once, so the FIRST `CreateStateMachine` naming it is
/// accepted and the FIRST `StartSyncExecution` over the machine it created performs the
/// integration call — nothing here has to be retried while anything propagates.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_first_sync_execution_after_the_role_is_created_performs_the_batch_call() {
    let router = emulator();
    let case = "the first call over a freshly created role";
    let (queue_url, queue_arn) = queue(&router, "sdk-batch-delete-first-call").await;
    // Created, then named by the very next call: no wait between the two.
    let role_arn = role(
        &router,
        "SfnBatchDeleteFirstCallRole",
        &json!({
            "Version": "2012-10-17",
            "Statement": [logs_only(), allow(DELETE_ACTION, &queue_arn)],
        }),
    )
    .await;
    let machine_arn = express_machine(&router, "sdk-batch-delete-first-call", &role_arn).await;

    // One stale entry and nothing else: the answer proves the call was MADE — a call the
    // role could not make would have reached the state as that service's refusal instead.
    let entries = [json!({
        "Id": stale_id(0),
        "ReceiptHandle": Stale::NotAToken.handle(),
    })];
    let result = ran(&router, &machine_arn, &queue_url, &entries, case).await;
    assert_eq!(
        entry_ids(&result, "Successful"),
        Vec::<String>::new(),
        "case {case:?}: expected no entry to succeed, got {result:?}"
    );
    assert_eq!(
        entry_ids(&result, "Failed"),
        vec![stale_id(0)],
        "case {case:?}: expected the stale entry to be the one failure, got {result:?}"
    );
}
