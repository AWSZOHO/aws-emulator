// SPDX-License-Identifier: CC0-1.0

//! How the three commands over a table's Kinesis streaming destination refuse a request
//! their own INPUT is wrong in, rather than one the table's state cannot serve.
//!
//! Two rules, each asserted over a table of inputs rather than over one request:
//!
//! 1. the command that STOPS replication puts no configuration in force, so it does not
//!    accept the configuration member the commands that start replication and change it
//!    take: a stop carrying `EnableKinesisStreamingConfiguration` at all is refused HTTP 400
//!    `ValidationException` with the fixed sentence `Stream cannot be disabled using
//!    EnableKinesisStreamingConfiguration parameters` — before the destination's status is
//!    read, so the same refusal answers whatever status the destination is in, and the
//!    refused request changes nothing: the destination keeps replicating and the same stop
//!    WITHOUT the member is then served;
//! 2. the member that names the table is the whole selector a request addresses one by, and
//!    these commands read it before the rest of the request's values: a request whose
//!    `TableName` is outside the bound that member declares is refused by that member's
//!    clause ALONE, with nothing of the other members the same request got wrong — while a
//!    request whose name the member admits is refused by the clauses of whatever else it
//!    broke, and an operation that reads no such selector first counts every violated
//!    member's clause in one envelope.
//!
//! The bounds are the model's own:
//! `smithy_query(query="operation", operation="EnableKinesisStreamingDestination")` gives
//! `TableName` targeting `TableArn` with `@length` 1..1024 and `StreamArn` targeting
//! `StreamArn` with `@length` 37..1024, which the configuration change and the stop carry
//! too (all three take `KinesisStreamingDestinationInput`); the precision member's value set
//! is `smithy_query(query="shape", shape="ApproximateCreationDateTimePrecision")`'s
//! MILLISECOND and MICROSECOND.
//!
//! Every call is driven over the wire (`POST /` with
//! `X-Amz-Target: DynamoDB_20120810.<OperationName>`) through the same `MultiServiceRouter`
//! the emulator's front doors use, with nothing seeded through the store. A command's
//! transient span is waited out by POLLING the reader for the status it settles on, never by
//! sleeping a span.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::contributor_insights::create_table;
use crate::emulator::{
    call, emulator, ensure_kinesis_stream, error_code, message, ok, ACTIVE_DEADLINE,
    POLL_INTERVAL,
};

/// The sentence DynamoDB refuses a stop that carries the enable configuration with: fixed
/// text, with nothing of the request in it.
const CARRIES_THE_CONFIGURATION: &str =
    "Stream cannot be disabled using EnableKinesisStreamingConfiguration parameters";

/// The sentence DynamoDB refuses a stop against a destination that is not `ACTIVE` with —
/// the refusal rule 1 must come BEFORE.
const NOT_ACTIVE: &str = "Table is not in a valid state to enable Kinesis Streaming \
                          Destination: KinesisStreamingDestination must be ACTIVE to perform \
                          DISABLE operation.";

/// The destination the reader reports for `stream_arn`, or `Value::Null` when the table
/// reports none for that stream.
pub(crate) async fn described(router: &MultiServiceRouter, table: &str, stream_arn: &str) -> Value {
    let report = ok(
        router,
        "DescribeKinesisStreamingDestination",
        json!({"TableName": table}),
    )
    .await;
    report["KinesisDataStreamDestinations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|destination| destination["StreamArn"] == json!(stream_arn))
        .unwrap_or(Value::Null)
}

/// Poll the reader until the destination for `stream_arn` reports `wanted`, and answer the
/// report that did. The span a command owes is the emulator's, so the wait is for the
/// CONDITION and bounded only by the suite's generous deadline.
pub(crate) async fn destination_when(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
    stream_arn: &str,
    wanted: &str,
) -> Value {
    let started = Instant::now();
    let mut last = Value::Null;
    while started.elapsed() < ACTIVE_DEADLINE {
        last = described(router, table, stream_arn).await;
        if last["DestinationStatus"] == json!(wanted) {
            return last;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: the destination never reported {wanted}, last saw {last}")
}

/// The 400 `ValidationException` `request` earns, as the sentence it states.
async fn refusal(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: Value,
) -> String {
    let (status, body) = call(router, operation, request).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case {case:?} ({operation}): expected 400 ValidationException, got {status} with {body}"
    );
    message(&body)
}

/// Rule 1: whatever the configuration member carries and whatever status the destination is
/// in, a stop that carries it is refused on the member — never on the state.
#[tokio::test]
async fn a_stop_carrying_the_enable_configuration_is_refused_on_that_member() {
    // (case, the configuration the stopping request carries, whether the destination it
    // addresses is replicating by then). The configurations span the member's own shape: one
    // naming each value of the precision enum and one naming none at all; the status spans
    // the two the state check tells apart, so a request that would have been refused on the
    // state is refused on the member instead.
    let rows: Vec<(&str, Value, bool)> = vec![
        ("an empty configuration", json!({}), true),
        (
            "a configuration naming MILLISECOND",
            json!({"ApproximateCreationDateTimePrecision": "MILLISECOND"}),
            true,
        ),
        (
            "a configuration naming MICROSECOND",
            json!({"ApproximateCreationDateTimePrecision": "MICROSECOND"}),
            true,
        ),
        (
            "a configuration against a destination still registering",
            json!({"ApproximateCreationDateTimePrecision": "MILLISECOND"}),
            false,
        ),
        ("an empty configuration, still registering", json!({}), false),
    ];

    for (index, (case, configuration, replicating)) in rows.into_iter().enumerate() {
        let router = emulator();
        let table = format!("Carried{index}");
        create_table(&router, &table, &[]).await;
        let arn = ensure_kinesis_stream(&router, "cdc").await;
        ok(
            &router,
            "EnableKinesisStreamingDestination",
            json!({"TableName": table.clone(), "StreamArn": arn.clone()}),
        )
        .await;
        if replicating {
            destination_when(&router, case, &table, &arn, "ACTIVE").await;
        }

        let stated = refusal(
            &router,
            case,
            "DisableKinesisStreamingDestination",
            json!({
                "TableName": table.clone(),
                "StreamArn": arn.clone(),
                "EnableKinesisStreamingConfiguration": configuration,
            }),
        )
        .await;
        assert_eq!(
            stated, CARRIES_THE_CONFIGURATION,
            "case {case:?}: expected the member's own sentence, got {stated:?}"
        );
        assert_ne!(
            stated, NOT_ACTIVE,
            "case {case:?}: the request's own contents are refused ahead of the state"
        );

        // The refused stop changed nothing: the destination this emulator holds is the one
        // the registration left, so the same command WITHOUT the member is served from there.
        let before = described(&router, &table, &arn).await;
        assert!(
            before["DestinationStatus"] == json!("ACTIVE")
                || before["DestinationStatus"] == json!("ENABLING"),
            "case {case:?}: a refused stop starts no stop of its own, got {before}"
        );
        destination_when(&router, case, &table, &arn, "ACTIVE").await;
        let answered = ok(
            &router,
            "DisableKinesisStreamingDestination",
            json!({"TableName": table.clone(), "StreamArn": arn.clone()}),
        )
        .await;
        assert_eq!(
            (
                answered["TableName"].clone(),
                answered["StreamArn"].clone(),
                answered["DestinationStatus"].clone(),
            ),
            (json!(table), json!(arn), json!("DISABLING")),
            "case {case:?}: the stop without the member is served, got {answered}"
        );
        destination_when(&router, case, &table, &arn, "DISABLED").await;
    }
}

/// A value of `length` characters for the table-naming member, spelled the way a table name
/// is spelled so nothing but its LENGTH is wrong.
fn name_of(length: usize) -> String {
    "n".repeat(length)
}

/// A name the member admits and the documented form takes, for the rows whose selector is
/// not what is wrong.
const ADMITTED_NAME: &str = "Addressed";

/// A value of `length` characters for the stream member, spelled as a Kinesis stream ARN so
/// nothing but its length is wrong.
fn stream_of(length: usize) -> String {
    let frame = "arn:aws:kinesis:us-east-1:000000000000:stream/";
    format!(
        "{frame}{}",
        "s".repeat(length.saturating_sub(frame.chars().count()))
    )
}

/// One clause of a length refusal, as the validating walk states it.
fn too_long(value: &str, path: &str, max: usize) -> String {
    format!(
        "Value '{value}' at '{path}' failed to satisfy constraint: Member must have length \
         less than or equal to {max}"
    )
}

/// Rule 2: the selector is read first, so a `TableName` the member cannot hold is the whole
/// refusal — and a name the member admits leaves the other members' clauses to be stated.
#[tokio::test]
async fn an_unusable_table_name_is_the_whole_refusal_of_these_commands() {
    let router = emulator();

    // Each row: how far past its 1024 maximum the table name reaches — `None` for a name the
    // member admits — and how far past its own the stream ARN does, 0 meaning the ARN is
    // inside its bound. The rows span a request that breaks BOTH members, one that breaks the
    // selector alone and one that breaks the other member alone, at one character past the
    // maximum and far past it, so a refusal that merely reported the first clause it found
    // would read the same as one that reads the selector first.
    let rows: [(Option<usize>, usize); 6] = [
        (Some(1), 1),
        (Some(1), 0),
        (None, 1),
        (Some(300), 2),
        (Some(2), 300),
        (None, 300),
    ];

    for operation in [
        "DisableKinesisStreamingDestination",
        "EnableKinesisStreamingDestination",
        "UpdateKinesisStreamingDestination",
    ] {
        for (name_overshoot, stream_overshoot) in rows {
            let name = name_overshoot
                .map_or_else(|| ADMITTED_NAME.to_string(), |past| name_of(1024 + past));
            let stream = stream_of(1024 + stream_overshoot);
            let case = format!(
                "{operation} with a name {name_overshoot:?} past 1024 and a stream \
                 {stream_overshoot} past 1024"
            );
            let stated = refusal(
                &router,
                &case,
                operation,
                json!({"TableName": name.clone(), "StreamArn": stream.clone()}),
            )
            .await;
            let expected = if name_overshoot.is_some() {
                // The selector is unusable, so its clause is the whole refusal.
                format!(
                    "1 validation error detected: {}",
                    too_long(&name, "tableName", 1024)
                )
            } else {
                format!(
                    "1 validation error detected: {}",
                    too_long(&stream, "streamArn", 1024)
                )
            };
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    // The other side of the rule: an operation that does NOT read a selector ahead of the
    // rest of its input counts every violated member's clause in one envelope, the
    // table-naming member's among them.
    let name = name_of(1025);
    let backup = "b".repeat(256);
    let case = "a backup named past its own maximum of a table named past the member's";
    let stated = refusal(
        &router,
        case,
        "CreateBackup",
        json!({"TableName": name.clone(), "BackupName": backup.clone()}),
    )
    .await;
    assert!(
        stated.starts_with("2 validation errors detected: ")
            && stated.contains(&too_long(&name, "tableName", 1024))
            && stated.contains(&too_long(&backup, "backupName", 255)),
        "case {case:?}: expected both members counted in one envelope, got {stated:?}"
    );
}
