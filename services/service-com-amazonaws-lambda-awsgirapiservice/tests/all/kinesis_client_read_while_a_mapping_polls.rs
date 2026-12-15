// SPDX-License-Identifier: CC0-1.0

//! A CLIENT reading a Kinesis data stream's shard directly WHILE an event source mapping of
//! this emulator consumes the same shard, end to end over the wire with Lambda, Kinesis and
//! CloudWatch mounted on ONE engine: `CreateStream` -> `PutRecords` ->
//! `CreateEventSourceMapping` -> `GetShardIterator` -> `GetRecords`.
//!
//! RULE: "GetShardIterator has a limit of five transactions per second per account per open
//! shard" meters the transactions an account's CLIENTS make against that shard. An event source
//! mapping consumes the shard through this service's own reader, so neither reader spends or is
//! refused the other's allowance: a client is served its whole per-shard allowance however hard
//! a mapping polls the same shard, and a mapping keeps reading while that allowance is spent
//! whole.
//!
//! The recorded flow this was derived from takes ONE iterator of the single shard of a
//! one-shard stream, at a sequence number it read out of a mapping's failure record, while that
//! mapping polls the same shard — the first row of the table below. The rows differ along what
//! the rule generalises over: how many shards the stream has, which `ShardIteratorType` names
//! the client's position, how many records are waiting, and the `BatchSize` the mapping reads
//! them in — none of which the allowance depends on.
//!
//! The mapping here is on a function whose package no runtime can run, so every invocation
//! fails: the mapping keeps coming back to the shard for the batch it could not hand over,
//! which is what makes it a reader that is polling throughout the client's reads. What the
//! client gets is asserted over the SAME awsJson1_1 request path a client drives
//! (`POST /` with `X-Amz-Target: Kinesis_20131202.<Operation>` through
//! `MultiServiceRouter::dispatch`), and the iterator it is handed is DEREFERENCED with
//! `GetRecords`, which is the walk a client makes to resolve a batch a mapping reported.
//!
//! The Lambda, Kinesis and CloudWatch helpers are the ones `kinesis_event_source_delivery.rs`
//! publishes, so every suite over this surface drives the same wire.

use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_kinesis_kinesis_20131202::state::{
    SHARD_ITERATOR_TYPE_AT_SEQUENCE_NUMBER, SHARD_ITERATOR_TYPE_LATEST,
    SHARD_ITERATOR_TYPE_TRIM_HORIZON,
};
use service_com_amazonaws_lambda_awsgirapiservice::state::metrics::{
    FUNCTION_NAME_DIMENSION, ITERATOR_AGE_METRIC, METRIC_NAMESPACE,
};
use service_com_amazonaws_lambda_awsgirapiservice::state::{
    LAST_PROCESSING_RESULT_NO_RECORDS, STARTING_POSITION_TRIM_HORIZON,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::kinesis_event_source_delivery::{
    cloudwatch, emulator, get_mapping, given_function, given_stream, kinesis, lambda, put_records,
    BUDGET, LOOK_AGAIN, MAPPINGS_URI,
};

/// The transactions one shard admits a client a second: "GetShardIterator has a limit of five
/// transactions per second per account per open shard" (`GetShardIterator`), which is also the
/// capacity a shard nothing has read holds at one instant.
const PUBLISHED_RATE: usize = 5;

/// The modelled maximum length of a `ShardIterator`
/// (`smithy_query(query="operation",operation="GetShardIterator")` -> `ShardIterator`
/// len 1..512).
const MAX_SHARD_ITERATOR_LEN: usize = 512;

/// The name of the modelled error a shard answers a request past the rate it is metered at
/// with: "The request rate for the stream is too high, or the requested data is too large for
/// the available throughput" (`ProvisionedThroughputExceededException`, HTTP 400).
const THROUGHPUT_EXCEEDED: &str = "ProvisionedThroughputExceededException";

/// One row: the stream a mapping and a client both read, and how the client names its position.
struct Row {
    case: &'static str,
    /// How many shards the stream is created with; the client reads EVERY one of them.
    shards: i64,
    /// How many records are put to the stream before the mapping is created.
    records: usize,
    /// The `BatchSize` the mapping reads with.
    batch_size: i64,
    /// The `ShardIteratorType` the client's own `GetShardIterator` names its position with.
    /// `AT_SEQUENCE_NUMBER` reads the shard map's published starting sequence number.
    iterator_type: &'static str,
}

/// The `__type` an awsJson1_1 error body carries, reduced to the error's shape name.
fn error_code(response: &Value) -> String {
    response
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', '/'])
        .next()
        .unwrap_or("<no __type>")
        .to_string()
}

/// The `message` an awsJson1_1 error body carries, under either casing the protocols use.
fn error_message(response: &Value) -> String {
    response
        .get("message")
        .or_else(|| response.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The sentence a request past a rate the shard is metered at is refused with. Written out here
/// rather than borrowed from the Kinesis crate, so the wording itself is what the case pins; its
/// variable parts are the shard, the stream and the account of the call.
fn rate_exceeded(stream: &str, shard: &str) -> String {
    format!(
        "Rate exceeded for shard {shard} in stream {stream} under account {}.",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// Assert `response` carries an iterator a client can use, and answer it.
fn answered_iterator(case: &str, what: &str, status: u16, response: &Value) -> String {
    assert_eq!(
        status, 200,
        "case {case:?}: expected {what} to answer 200, got {status} with body {response}"
    );
    let iterator = response["ShardIterator"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: {what} reported no ShardIterator: {response}"))
        .to_string();
    assert!(
        !iterator.is_empty() && iterator.len() <= MAX_SHARD_ITERATOR_LEN,
        "case {case:?}: a ShardIterator is 1..{MAX_SHARD_ITERATOR_LEN} characters, got {} \
         characters",
        iterator.len()
    );
    iterator
}

/// Every shard of the stream `name` names, each with the `StartingSequenceNumber` its range
/// publishes — the position a client can always name at a sequence number.
async fn listed_shards(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> Vec<(String, String)> {
    let (status, listed) = kinesis(router, "ListShards", &json!({ "StreamName": name })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListShards answered {status} {listed}"
    );
    let shards: Vec<(String, String)> = listed["Shards"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            (
                entry["ShardId"].as_str().unwrap_or_default().to_string(),
                entry["SequenceNumberRange"]["StartingSequenceNumber"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect();
    assert!(
        !shards.is_empty(),
        "case {case:?}: the stream must publish its shards, got {listed}"
    );
    shards
}

/// The `GetShardIterator` request a CLIENT makes for `shard`, with its position named the way
/// the row names it.
fn iterator_request(row: &Row, stream: &str, shard: &str, starting: &str) -> Value {
    let mut body = json!({
        "StreamName": stream,
        "ShardId": shard,
        "ShardIteratorType": row.iterator_type,
    });
    if row.iterator_type == SHARD_ITERATOR_TYPE_AT_SEQUENCE_NUMBER {
        body["StartingSequenceNumber"] = json!(starting);
    }
    body
}

/// How many `IteratorAge` values the mapping's function has published: "ONE age per READ",
/// so a count that GROWS is a mapping that is still reading its shards.
async fn batches_read(router: &MultiServiceRouter, case: &str, function: &str) -> f64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    let (status, stats) = cloudwatch(
        router,
        "GetMetricStatistics",
        &json!({
            "Namespace": METRIC_NAMESPACE,
            "MetricName": ITERATOR_AGE_METRIC,
            "Dimensions": [{ "Name": FUNCTION_NAME_DIMENSION, "Value": function }],
            "StartTime": now - 600.0,
            "EndTime": now + 600.0,
            "Period": 60,
            "Statistics": ["SampleCount"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetMetricStatistics answered {status} {stats}"
    );
    stats["Datapoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|point| point["SampleCount"].as_f64())
        .sum()
}

/// Look again until the mapping reports the result of a processing ATTEMPT — the mapping has
/// read a batch off the shards, so it is a reader that is consuming them.
async fn wait_until_it_polls(router: &MultiServiceRouter, case: &str, uuid: &str) {
    let deadline = Instant::now() + BUDGET;
    loop {
        let read = get_mapping(router, case, uuid).await;
        let reported = read["LastProcessingResult"].as_str().unwrap_or_default();
        if !reported.is_empty() && reported != LAST_PROCESSING_RESULT_NO_RECORDS {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the mapping never read a batch off the stream: {read}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Look again until the mapping has read MORE batches than `before` — the condition that says
/// its own reading went on, whatever the client spent of its allowance meanwhile.
async fn wait_for_another_batch(
    router: &MultiServiceRouter,
    case: &str,
    function: &str,
    before: f64,
) {
    let deadline = Instant::now() + BUDGET;
    loop {
        let now = batches_read(router, case, function).await;
        if now > before {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: with the client's allowance spent, the mapping stopped reading: it \
             had read {before} batches and still reports {now}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// RULE: the published per-shard `GetShardIterator` rate meters a CLIENT's transactions — a
/// client reading a shard directly is served its whole allowance while an event source mapping
/// polls the same shard, the iterator it is handed dereferences through `GetRecords`, the client
/// IS still metered past that allowance, and the mapping goes on reading while the client has
/// spent it whole.
#[tokio::test]
async fn a_client_reads_a_shard_an_event_source_mapping_polls() {
    let rows = vec![
        // The recorded shape: one shard, read at a sequence number while the mapping polls it.
        Row {
            case: "one-shard-at-a-sequence-number",
            shards: 1,
            records: 3,
            batch_size: 10,
            iterator_type: SHARD_ITERATOR_TYPE_AT_SEQUENCE_NUMBER,
        },
        // Several shards, each read from the oldest record it retains, in batches smaller than
        // what is waiting — so the mapping comes back to every shard.
        Row {
            case: "two-shards-from-the-horizon",
            shards: 2,
            records: 6,
            batch_size: 2,
            iterator_type: SHARD_ITERATOR_TYPE_TRIM_HORIZON,
        },
        // One shard read at its tip, with the mapping reading one record at a time.
        Row {
            case: "one-shard-at-the-tip",
            shards: 1,
            records: 4,
            batch_size: 1,
            iterator_type: SHARD_ITERATOR_TYPE_LATEST,
        },
    ];

    for row in &rows {
        let case = row.case;
        let router = emulator();
        let stream = format!("stream-{case}");
        let function = format!("function-{case}");
        let stream_arn = given_stream(&router, case, &stream, row.shards).await;
        given_function(&router, case, &function).await;
        put_records(&router, case, &stream, row.records).await;

        let (status, created) = lambda(
            &router,
            "POST",
            MAPPINGS_URI,
            &json!({
                "FunctionName": function,
                "EventSourceArn": stream_arn,
                "StartingPosition": STARTING_POSITION_TRIM_HORIZON,
                "BatchSize": row.batch_size,
                "Enabled": true,
                "BisectBatchOnFunctionError": false,
                "MaximumRetryAttempts": 1,
            }),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {case:?}: CreateEventSourceMapping answered {status} {created}"
        );
        let uuid = created["UUID"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no UUID in {created}"))
            .to_string();

        // The mapping is a reader that is CONSUMING the shards: it has read a batch off them
        // and reported what the attempt at it came to.
        wait_until_it_polls(&router, case, &uuid).await;

        // Every shard of the stream serves the client its whole published allowance while the
        // mapping polls it — none of its own reads is charged to the account's clients.
        let shards = listed_shards(&router, case, &stream).await;
        let mut iterators: Vec<(String, String)> = Vec::new();
        for (shard, starting) in &shards {
            let body = iterator_request(row, &stream, shard, starting);
            let mut handed = String::new();
            for transaction in 0..PUBLISHED_RATE {
                let (status, response) = kinesis(&router, "GetShardIterator", &body).await;
                handed = answered_iterator(
                    case,
                    &format!(
                        "the client's transaction {transaction} of {PUBLISHED_RATE} on {shard}"
                    ),
                    status,
                    &response,
                );
            }
            iterators.push((shard.clone(), handed));
        }

        // An iterator a client is handed DEREFERENCES: it reads the shard it names, which is
        // the walk a client makes to resolve a batch the mapping reported. An open shard answers
        // the reader to read on with ("Each shard iterator expires five minutes after it is
        // returned to the requester", and `NextShardIterator` is `null` only for a shard that has
        // been closed), and a position BEFORE what is in the shard resolves to the records
        // themselves — which this row knows the shard holds where its one shard took every record
        // put and its position is not the tip.
        let resolves_to_records =
            row.shards == 1 && row.iterator_type != SHARD_ITERATOR_TYPE_LATEST;
        for (shard, iterator) in &iterators {
            let (status, read) = kinesis(
                &router,
                "GetRecords",
                &json!({ "ShardIterator": iterator }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: GetRecords on the iterator of {shard} answered {status} {read}"
            );
            assert!(
                read["NextShardIterator"].is_string(),
                "case {case:?}: an open shard answers the iterator to read on with, got {read}"
            );
            let records = read["Records"].as_array().cloned().unwrap_or_else(|| {
                panic!(
                    "case {case:?}: GetRecords on {shard} must answer the shard's records, got \
                     {read}"
                )
            });
            if resolves_to_records {
                assert_eq!(
                    records.len(),
                    row.records,
                    "case {case:?}: the iterator must resolve to the {} records of {shard}, got {}",
                    row.records,
                    records.len()
                );
            }
        }

        // The client IS metered: a burst past the allowance is partly refused, with the modelled
        // throttling error and the sentence that class carries.
        let (shard, starting) = shards
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the stream publishes at least one shard"));
        let body = iterator_request(row, &stream, &shard, &starting);
        let burst = PUBLISHED_RATE * 4;
        let mut refused = 0usize;
        for _ in 0..burst {
            let (status, response) = kinesis(&router, "GetShardIterator", &body).await;
            if status == 200 {
                continue;
            }
            refused += 1;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the published rate's refusal at HTTP 400, got {status} \
                 with body {response}"
            );
            assert_eq!(
                error_code(&response),
                THROUGHPUT_EXCEEDED,
                "case {case:?}: expected {THROUGHPUT_EXCEEDED}, got {response}"
            );
            let says = rate_exceeded(&stream, &shard);
            assert_eq!(
                error_message(&response),
                says,
                "case {case:?}: expected the refusal to state {says:?}, got {response}"
            );
        }
        assert!(
            refused > 0,
            "case {case:?}: expected a client burst of {burst} on one shard to be partly \
             refused, got none refused"
        );

        // And with the client's allowance spent whole, the mapping reads on: it consumes the
        // shard through this service's own reader, so a client can never lock it out.
        let read_before = batches_read(&router, case, &function).await;
        put_records(&router, case, &stream, row.records).await;
        wait_for_another_batch(&router, case, &function, read_before).await;
    }
}
