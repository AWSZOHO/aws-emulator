// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a `ShardId` the stream it addresses does not hold — through
//! EVERY operation addressed by one, end to end over the wire.
//!
//! THE RULE: a request naming a shard that is no shard of the stream it addresses is refused
//! with the modelled `ResourceNotFoundException` (HTTP 400) and the sentence this service
//! words that condition with. The pull reader (`GetShardIterator`) SEARCHES the resolved
//! stream's shard map and states `Could not find shard <shardId> in stream <streamName> under
//! account <accountId>.` for every shard id that map does not carry; the push reader
//! (`SubscribeToShard`) states that same search sentence only for a shard id written in no
//! form this service mints, and states `Shard <shardId> in stream <streamName> under account
//! <accountId> does not exist` for one written in the minted form (`shardId-` and twelve
//! digits) that the consumer's own stream does not carry; every other operation addressed by a
//! shard id (the reshards `SplitShard` and `MergeShards`, and a stream this account and region
//! hold nothing for) states that subject-first sentence, with NO trailing period. Either
//! sentence is fixed text whose variable parts come from the request and from the emulator's
//! own state — the shard id the request named, the name of the stream the request resolved,
//! and the account the caller speaks for. The request asked for a SHARD, so that is what the
//! refusal is worded at, whether the shard is missing because the stream holds no such entry
//! or because this account and region hold no such stream at all.
//!
//! The rows span what the rule generalises over: which OPERATION is addressed by the shard
//! id (`GetShardIterator`, `SubscribeToShard`, `SplitShard`, `MergeShards`), which SHARD id
//! is asked for (one of a shape this service mints but the map does not carry, one of another
//! stream's map, one of no shape it mints at all, and one at each end of the length range the
//! model admits), which IDENTIFIER resolved the stream the shard is searched for in
//! (`StreamName`, `StreamARN`, or both), which NAME that resolved stream carries, and whether
//! the stream the request addresses is one this account holds.
//!
//! The sentence is read from the crate's own statement of it
//! (`state::shard_not_found_message`) as well as written out here, so neither can drift from
//! the other. Every wait POLLS for the condition it waits on.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_kinesis_kinesis_20131202::state::{
    could_not_find_shard_message, push_reader_shard_not_found_message, shard_not_found_message,
    SHARD_ITERATOR_TYPE_TRIM_HORIZON, STREAM_ACTIVE,
};

use crate::stream_tags::{
    error_code, error_message, minted_shard_form, stream_arn, Emulator, REGION,
};

/// How long a poll loop keeps looking before it gives up. Generous: the transition is owed by
/// the emulator's clock, and nothing here measures how long it took.
const DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll loop waits between two looks.
const BETWEEN_LOOKS: Duration = Duration::from_millis(25);

/// The shortest and longest `ShardId` the model admits, from its own `@length` constraint
/// (`smithy_query(query="shape", shape="com.amazonaws.kinesis#ShardId")` -> len 1..128,
/// pattern `^[a-zA-Z0-9_.-]+$`).
const SHARD_ID_MIN_LENGTH: usize = 1;

/// The upper bound of that same range.
const SHARD_ID_MAX_LENGTH: usize = 128;

/// The longest `StreamName` the model admits, from its own `@length` constraint
/// (`smithy_query(query="shape", shape="com.amazonaws.kinesis#StreamName")` -> len 1..128,
/// pattern `^[a-zA-Z0-9_.-]+$`).
const STREAM_NAME_MAX_LENGTH: usize = 128;

/// The error code this service answers a value the MODEL's own constraints refuse with, which
/// is what a shard id OUTSIDE that range gets instead of any shard search.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The shard id of the shard at `index` of a stream's map, as this service mints them.
fn shard_id(index: usize) -> String {
    format!("shardId-{index:012}")
}

/// Create `name` with `shards` shards and look until the `CREATING` -> `ACTIVE` transition
/// the clock owes it has happened. Answers the stream's ARN.
async fn active_stream(emulator: &Emulator, name: &str, shards: i64) -> String {
    emulator
        .ok(
            name,
            "CreateStream",
            &json!({ "StreamName": name, "ShardCount": shards }),
        )
        .await;
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, body) = emulator
            .call("DescribeStreamSummary", &json!({ "StreamName": name }))
            .await;
        if status == 200
            && body["StreamDescriptionSummary"]["StreamStatus"] == json!(STREAM_ACTIVE)
        {
            return stream_arn(REGION, name);
        }
        assert!(
            Instant::now() < deadline,
            "{name:?} never reached {STREAM_ACTIVE}: last answer {status} with {body}"
        );
        tokio::time::sleep(BETWEEN_LOOKS).await;
    }
}

/// Register a consumer on `stream_arn` and look until it is `ACTIVE`, the state a
/// subscription needs it in. Answers its `ConsumerARN`.
async fn active_consumer(emulator: &Emulator, stream_arn: &str, name: &str) -> String {
    let registered = emulator
        .ok(
            name,
            "RegisterStreamConsumer",
            &json!({ "StreamARN": stream_arn, "ConsumerName": name }),
        )
        .await;
    let consumer_arn = registered["Consumer"]["ConsumerARN"]
        .as_str()
        .unwrap_or_else(|| panic!("RegisterStreamConsumer answers a ConsumerARN, got {registered}"))
        .to_string();
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, body) = emulator
            .call(
                "DescribeStreamConsumer",
                &json!({ "ConsumerARN": consumer_arn }),
            )
            .await;
        if status == 200 && body["ConsumerDescription"]["ConsumerStatus"] == json!("ACTIVE") {
            return consumer_arn;
        }
        assert!(
            Instant::now() < deadline,
            "the consumer {name:?} never became ACTIVE: last answer {status} with {body}"
        );
        tokio::time::sleep(BETWEEN_LOOKS).await;
    }
}

/// The request each operation addresses `shard` of `stream` with. Every member beside the
/// shard id is one the operation needs in order to REACH the shard lookup.
fn request(operation: &str, stream: &str, consumer_arn: &str, shard: &str) -> Value {
    match operation {
        "GetShardIterator" => json!({
            "StreamName": stream,
            "ShardId": shard,
            "ShardIteratorType": SHARD_ITERATOR_TYPE_TRIM_HORIZON,
        }),
        "SubscribeToShard" => json!({
            "ConsumerARN": consumer_arn,
            "ShardId": shard,
            "StartingPosition": { "Type": "TRIM_HORIZON" },
        }),
        "SplitShard" => json!({
            "StreamName": stream,
            "ShardToSplit": shard,
            // A hash key inside the 128-bit key space, so the split is refused for the
            // shard it names rather than for the key.
            "NewStartingHashKey": "1024",
        }),
        _ => json!({
            "StreamName": stream,
            "ShardToMerge": shard,
            "AdjacentShardToMerge": shard_id(1),
        }),
    }
}

/// Assert `operation` refused `shard` of `stream` with the modelled not-found and the
/// sentence `expected`.
fn assert_refused_with(case: &str, answer: &(u16, Value), expected: &str) {
    let (status, body) = answer;
    assert_eq!(
        *status, 400,
        "case {case}: expected the modelled client refusal, got {status} with {body}"
    );
    assert_eq!(
        error_code(body),
        "ResourceNotFoundException",
        "case {case}: expected the modelled not-found, got {body}"
    );
    assert_eq!(
        error_message(body),
        expected,
        "case {case}: expected the message {expected:?}, got {:?}",
        error_message(body)
    );
}

/// Assert `operation` refused `shard` of `stream` with the modelled not-found and the
/// sentence this service words at the SHARD.
fn assert_refused(case: &str, answer: &(u16, Value), stream: &str, shard: &str) {
    let expected = format!(
        "Shard {shard} in stream {stream} under account {} does not exist",
        engine::EMULATOR_ACCOUNT_ID
    );
    assert_refused_with(case, answer, &expected);
    assert_eq!(
        error_message(&answer.1),
        shard_not_found_message(shard, stream),
        "case {case}: the crate's own sentence is the one the wire carries"
    );
}

/// Assert a reader that SEARCHES a resolved stream's shard map refused `shard` with the
/// sentence that search is worded with.
fn assert_shard_search_failed(case: &str, answer: &(u16, Value), stream: &str, shard: &str) {
    let expected = format!(
        "Could not find shard {shard} in stream {stream} under account {}.",
        engine::EMULATOR_ACCOUNT_ID
    );
    assert_refused_with(case, answer, &expected);
    assert_eq!(
        error_message(&answer.1),
        could_not_find_shard_message(shard, stream),
        "case {case}: the crate's own sentence is the one the wire carries"
    );
    // The two sentences of this class are DISTINCT: the search sentence is not the one the
    // operations that are not searching a resolved map state about a shard.
    assert_ne!(
        error_message(&answer.1),
        shard_not_found_message(shard, stream),
        "case {case}: expected this operation's own sentence, got the other one"
    );
}

/// Assert the PUSH reader refused `shard` with the sentence its FORM selects: a shard id of
/// the minted form is stated at the shard, one of any other form as the search of the resolved
/// map that came up empty.
fn assert_push_reader_refused(case: &str, answer: &(u16, Value), stream: &str, shard: &str) {
    if minted_shard_form(shard) {
        assert_refused(case, answer, stream, shard);
    } else {
        assert_shard_search_failed(case, answer, stream, shard);
    }
}

/// Which identifier a request addresses the stream it reads a shard of by: the operation's own
/// doc publishes both — "you must use either the StreamARN or the StreamName parameter, or
/// both".
#[derive(Clone, Copy, Debug)]
enum StreamAddress {
    Name,
    Arn,
    Both,
}

impl StreamAddress {
    /// The members that address the stream `name` (whose ARN is `arn`) this way.
    fn members(self, name: &str, arn: &str) -> Value {
        match self {
            StreamAddress::Name => json!({ "StreamName": name }),
            StreamAddress::Arn => json!({ "StreamARN": arn }),
            StreamAddress::Both => json!({ "StreamName": name, "StreamARN": arn }),
        }
    }
}

/// A `GetShardIterator` request for `shard` of the stream `name`, addressed the given way.
fn iterator_request(address: StreamAddress, name: &str, arn: &str, shard: &str) -> Value {
    let mut body = address.members(name, arn);
    body["ShardId"] = json!(shard);
    body["ShardIteratorType"] = json!(SHARD_ITERATOR_TYPE_TRIM_HORIZON);
    body
}

/// Shard ids no stream's map carries, spanning the forms the model's `ShardId` admits: one of
/// the shape this service mints, both ends of the published length range, one written only
/// with the punctuation the pattern allows, and one in mixed case.
fn absent_shard_ids() -> Vec<(String, String)> {
    vec![
        (
            "a shard id of the shape this service mints".to_string(),
            shard_id(4321),
        ),
        (
            format!("a shard id of {SHARD_ID_MIN_LENGTH} character"),
            "s".repeat(SHARD_ID_MIN_LENGTH),
        ),
        (
            format!("a shard id of {SHARD_ID_MAX_LENGTH} characters"),
            "s".repeat(SHARD_ID_MAX_LENGTH),
        ),
        (
            "a shard id of only the punctuation the pattern admits".to_string(),
            "_.-".to_string(),
        ),
        (
            "a mixed-case shard id".to_string(),
            "ShardId-Zz09".to_string(),
        ),
    ]
}

/// RULE: every operation addressed by a `ShardId` refuses a shard the stream it addresses
/// does not hold with the sentence its own class of refusal carries, whichever shard id it is.
#[tokio::test]
async fn every_operation_addressed_by_a_shard_id_states_one_sentence() {
    let emulator = Emulator::new();
    // The stream the requests address, and a SECOND stream whose map carries a shard the
    // first one's does not — the recorded case's shape.
    let stream = "absent-shard-own";
    let other = "absent-shard-other";
    let arn = active_stream(&emulator, stream, 2).await;
    active_stream(&emulator, other, 4).await;
    let consumer_arn = active_consumer(&emulator, &arn, "absent-shard-consumer").await;

    // Each row: the shard id asked for.
    let shards = [
        (
            "a shard id of the shape this service mints that the map does not carry",
            shard_id(99),
        ),
        (
            "a shard only the other stream's map carries",
            shard_id(3),
        ),
        ("a shard id of no shape this service mints", "shard-9".to_string()),
        ("the first shard id of a wider map", shard_id(7)),
    ];
    for (case, shard) in &shards {
        for operation in ["SplitShard", "MergeShards"] {
            let answer = emulator
                .call(operation, &request(operation, stream, &consumer_arn, shard))
                .await;
            assert_refused(
                &format!("{case} through {operation}"),
                &answer,
                stream,
                shard,
            );
        }

        // The pull reader words the search of the resolved stream's shard map that came up
        // empty with the sentence that search carries, whichever shard id was asked for; the
        // push reader words it by the FORM of the id, which is the contract recorded for it.
        let answer = emulator
            .call(
                "GetShardIterator",
                &request("GetShardIterator", stream, &consumer_arn, shard),
            )
            .await;
        assert_shard_search_failed(
            &format!("{case} through GetShardIterator"),
            &answer,
            stream,
            shard,
        );

        let answer = emulator
            .call(
                "SubscribeToShard",
                &request("SubscribeToShard", stream, &consumer_arn, shard),
            )
            .await;
        assert_push_reader_refused(
            &format!("{case} through SubscribeToShard"),
            &answer,
            stream,
            shard,
        );
    }

    // And the shard the stream DOES hold is still served through the same operation, so the
    // refusal is about the shard asked for rather than about the operation.
    let served = emulator
        .call(
            "GetShardIterator",
            &request(
                "GetShardIterator",
                stream,
                &consumer_arn,
                &shard_id(0),
            ),
        )
        .await;
    assert_eq!(
        served.0, 200,
        "the shard the stream holds is still served, got {} with {:?}",
        served.0, served.1
    );
}

/// Every position a subscription can name, with the member that supplies it, from the model's
/// own enum (`smithy_query(query="shape", shape="com.amazonaws.kinesis#ShardIteratorType")` ->
/// `AT_SEQUENCE_NUMBER`, `AFTER_SEQUENCE_NUMBER`, `TRIM_HORIZON`, `LATEST`, `AT_TIMESTAMP`).
/// The shard a request addresses is resolved BEFORE the position inside it, so each of these
/// reaches the shard search.
fn starting_positions() -> Vec<(&'static str, Value)> {
    vec![
        ("TRIM_HORIZON", json!({ "Type": "TRIM_HORIZON" })),
        ("LATEST", json!({ "Type": "LATEST" })),
        (
            "AT_SEQUENCE_NUMBER",
            json!({ "Type": "AT_SEQUENCE_NUMBER", "SequenceNumber": "1" }),
        ),
        (
            "AFTER_SEQUENCE_NUMBER",
            json!({ "Type": "AFTER_SEQUENCE_NUMBER", "SequenceNumber": "1" }),
        ),
        (
            "AT_TIMESTAMP",
            json!({ "Type": "AT_TIMESTAMP", "Timestamp": 0 }),
        ),
    ]
}

/// RULE at the PUSH reader: `SubscribeToShard` refuses a `ShardId` the stream its
/// `ConsumerARN` resolves to does not hold with the sentence the FORM of that shard id selects
/// — `Shard <shardId> in stream <streamName> under account <accountId> does not exist`, with
/// no trailing period, for an id written in the form this service mints shard ids in, and
/// `Could not find shard <shardId> in stream <streamName> under account <accountId>.` for an
/// id written in any other form — and never the other one of the two.
///
/// The rows span what the rule generalises over: which FORM the absent shard id takes (the
/// shape this service mints, both ends of the published length range, only the punctuation the
/// pattern admits, mixed case, and one only a WIDER stream's map carries — the recorded case's
/// shape) and which POSITION the request asks to read from, since the shard is resolved before
/// the position inside it is.
#[tokio::test]
async fn the_push_reader_words_an_absent_shard_by_the_form_it_was_asked_for() {
    let emulator = Emulator::new();
    // The consumer's own stream, and a WIDER one whose map therefore carries shard ids the
    // consumer's stream does not.
    let stream = "absent-shard-push-own";
    let other = "absent-shard-push-other";
    let arn = active_stream(&emulator, stream, 1).await;
    active_stream(&emulator, other, 3).await;
    let consumer_arn = active_consumer(&emulator, &arn, "absent-shard-push-consumer").await;

    let mut shards = absent_shard_ids();
    shards.push((
        "a shard only the wider stream's map carries".to_string(),
        shard_id(2),
    ));

    for (shape, shard) in &shards {
        for (named, position) in starting_positions() {
            let case = format!("{shape}, read from {named}");
            let answer = emulator
                .call(
                    "SubscribeToShard",
                    &json!({
                        "ConsumerARN": consumer_arn,
                        "ShardId": shard,
                        "StartingPosition": position,
                    }),
                )
                .await;
            assert_push_reader_refused(&case, &answer, stream, shard);

            // The two sentences of this class are told apart by their ENDING as well as by
            // their opening clause: only the search sentence carries a terminating period.
            let message = error_message(&answer.1);
            assert_eq!(
                message.ends_with('.'),
                !minted_shard_form(shard),
                "case {case}: only the search sentence ends in a period, got {message:?}"
            );
        }
    }

    // The positive control: the shard the consumer's own stream DOES hold is still served
    // through the same operation, so the refusals above are about the shard asked for rather
    // than about the operation.
    let (status, _headers, _body) = emulator
        .call_raw(
            "SubscribeToShard",
            &json!({
                "ConsumerARN": consumer_arn,
                "ShardId": shard_id(0),
                "StartingPosition": { "Type": "TRIM_HORIZON" },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "the shard the consumer's own stream holds is still subscribed, got {status}"
    );
}

/// RULE at the PUSH reader, stated on the two input classes side by side: two requests that
/// differ in NOTHING but the form of the `ShardId` they name are refused with the two
/// different sentences of this class — the one written in the minted form at the shard, with
/// no terminating period, and the one written in any other form as the search that came up
/// empty — and both refusals leave the consumer exactly as it was: still readable under the
/// same `ConsumerARN`, still `ACTIVE`, and still able to subscribe to a shard its own stream
/// holds.
///
/// The minted-form rows span where such an id comes from: one another stream's map carries,
/// one the stream's own map once carried positions past, and one nothing laid down anywhere.
#[tokio::test]
async fn the_push_reader_words_each_input_class_of_an_unknown_shard_with_its_own_sentence() {
    let emulator = Emulator::new();
    let stream = "absent-shard-classes-own";
    let other = "absent-shard-classes-other";
    let arn = active_stream(&emulator, stream, 1).await;
    active_stream(&emulator, other, 3).await;
    let consumer_arn = active_consumer(&emulator, &arn, "absent-shard-classes-consumer").await;
    let account = engine::EMULATOR_ACCOUNT_ID;

    // (case, the shard id the request names, the sentence the refusal must carry). The
    // sentences are written out here rather than borrowed from the crate, so the wording
    // itself is what these cases pin.
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a minted shard id only the wider stream's map carries",
            shard_id(2),
            format!("Shard {} in stream {stream} under account {account} does not exist", shard_id(2)),
        ),
        (
            "a minted shard id one past the consumer's own map",
            shard_id(1),
            format!("Shard {} in stream {stream} under account {account} does not exist", shard_id(1)),
        ),
        (
            "a minted shard id nothing laid down anywhere",
            shard_id(7654),
            format!("Shard {} in stream {stream} under account {account} does not exist", shard_id(7654)),
        ),
        (
            "a bare word, of no form this service mints",
            "shard-2".to_string(),
            format!("Could not find shard shard-2 in stream {stream} under account {account}."),
        ),
        (
            "the minted prefix with an index of another width",
            "shardId-0000002".to_string(),
            format!(
                "Could not find shard shardId-0000002 in stream {stream} under account \
                 {account}."
            ),
        ),
        (
            "the minted prefix with an index that is not digits",
            "shardId-00000000000x".to_string(),
            format!(
                "Could not find shard shardId-00000000000x in stream {stream} under account \
                 {account}."
            ),
        ),
    ];

    for (case, shard, sentence) in &rows {
        let answer = emulator
            .call(
                "SubscribeToShard",
                &json!({
                    "ConsumerARN": consumer_arn,
                    "ShardId": shard,
                    "StartingPosition": { "Type": "TRIM_HORIZON" },
                }),
            )
            .await;
        assert_refused_with(case, &answer, sentence);
        // And it is the sentence the crate itself states for this input class, so neither can
        // drift from the other.
        assert_eq!(
            error_message(&answer.1),
            push_reader_shard_not_found_message(shard, stream),
            "case {case}: the crate's own sentence is the one the wire carries"
        );

        // The refusal established nothing and released nothing.
        let described = emulator
            .call(
                "DescribeStreamConsumer",
                &json!({ "ConsumerARN": consumer_arn }),
            )
            .await;
        assert_eq!(
            described.1["ConsumerDescription"]["ConsumerARN"],
            json!(consumer_arn),
            "case {case}: a refused subscription leaves the ConsumerARN as it was, got {}",
            described.1
        );
        assert_eq!(
            described.1["ConsumerDescription"]["ConsumerStatus"],
            json!("ACTIVE"),
            "case {case}: a refused subscription leaves the consumer ACTIVE, got {}",
            described.1
        );
    }

    // The two sentences really are different sentences, and the shard the consumer's own
    // stream holds is still subscribed after every one of those refusals.
    let minted = rows[0].2.clone();
    let searched = rows[3].2.clone();
    assert_ne!(
        minted, searched,
        "the two input classes of an unknown shard are worded differently"
    );
    let (status, _headers, _body) = emulator
        .call_raw(
            "SubscribeToShard",
            &json!({
                "ConsumerARN": consumer_arn,
                "ShardId": shard_id(0),
                "StartingPosition": { "Type": "TRIM_HORIZON" },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "the shard the consumer's own stream holds is still subscribed, got {status}"
    );
}

/// RULE, the other half: a shard of a stream this account and region do not hold AT ALL is
/// the same sentence — the request asked for a shard, so the refusal is worded at the shard.
#[tokio::test]
async fn a_shard_of_a_stream_nothing_holds_states_the_same_sentence() {
    let emulator = Emulator::new();
    let absent = "absent-shard-no-such-stream";
    for (case, shard) in [
        ("the first shard id", shard_id(0)),
        ("a shard id far into the map", shard_id(42)),
    ] {
        let answer = emulator
            .call(
                "GetShardIterator",
                &request("GetShardIterator", absent, "", &shard),
            )
            .await;
        assert_refused(case, &answer, absent, &shard);
    }
}

/// RULE, applied to the variable parts of `GetShardIterator`'s own sentence: the shard id it
/// states is the one the request carried, VERBATIM and whatever form it takes, and the stream
/// it states is the resolved stream's NAME whichever identifier addressed it — so a request
/// that reaches the stream by its ARN alone still reads the name back out of the refusal.
#[tokio::test]
async fn the_search_sentence_states_the_requested_shard_and_the_resolved_streams_name() {
    let emulator = Emulator::new();
    let stream = "absent-shard-addressed";
    let arn = active_stream(&emulator, stream, 1).await;

    for (addressing, address) in [
        ("by StreamName", StreamAddress::Name),
        ("by StreamARN", StreamAddress::Arn),
        ("by both identifiers", StreamAddress::Both),
    ] {
        for (shape, shard) in absent_shard_ids() {
            let answer = emulator
                .call(
                    "GetShardIterator",
                    &iterator_request(address, stream, &arn, &shard),
                )
                .await;
            assert_shard_search_failed(
                &format!("{shape}, addressed {addressing}"),
                &answer,
                stream,
                &shard,
            );
        }

        // And the shard the stream DOES hold is served through the same addressing, so the
        // refusal is about the shard asked for and not about how the stream was named.
        let case = format!("the shard the map carries, addressed {addressing}");
        let served = emulator
            .call(
                "GetShardIterator",
                &iterator_request(address, stream, &arn, &shard_id(0)),
            )
            .await;
        assert_eq!(
            served.0, 200,
            "case {case}: expected the iterator to be handed out, got {} with {}",
            served.0, served.1
        );
    }
}

/// Stream names spanning the forms `StreamName` admits (source: `smithy_query(query="shape",
/// shape="com.amazonaws.kinesis#StreamName")` -> len 1..128, pattern `^[a-zA-Z0-9_.-]+$`):
/// one written with every punctuation character that pattern admits, one in mixed case with
/// digits, and one at the published maximum length.
fn stream_names() -> Vec<(String, String)> {
    let longest = {
        let prefix = "absent-shard-max-";
        format!("{prefix}{}", "n".repeat(STREAM_NAME_MAX_LENGTH - prefix.len()))
    };
    vec![
        (
            "a name written with the punctuation the pattern admits".to_string(),
            "absent-shard.named_1-9".to_string(),
        ),
        (
            "a mixed-case name with digits".to_string(),
            "AbsentShardNamed09".to_string(),
        ),
        (
            format!("a name of {STREAM_NAME_MAX_LENGTH} characters"),
            longest,
        ),
    ]
}

/// RULE, applied to the variable parts of the PUSH reader's own sentence: `SubscribeToShard`
/// carries no stream identifier, so the stream its search sentence states is the one its
/// `ConsumerARN` resolved — by NAME, whatever form that name takes, never the ARN the
/// subscription reached it through — beside the `ShardId` the request carried verbatim and the
/// account the caller speaks for.
///
/// The rows differ along the NAME the resolved stream carries (every form the model's
/// `StreamName` admits) and along the FORM of the absent shard id, since the sentence is built
/// from both.
#[tokio::test]
async fn the_push_readers_sentence_names_the_consumers_own_stream_and_this_account() {
    let emulator = Emulator::new();
    // Shard ids that name no shard of any stream here, in the forms the model's `ShardId`
    // admits: the class the push reader searches its resolved stream's map for in vain.
    let absent = [
        (
            format!("a shard id of {SHARD_ID_MAX_LENGTH} characters"),
            "s".repeat(SHARD_ID_MAX_LENGTH),
        ),
        (
            "a shard id of only the punctuation the pattern admits".to_string(),
            "_.-".to_string(),
        ),
    ];

    for (named, stream) in stream_names() {
        let arn = active_stream(&emulator, &stream, 1).await;
        let consumer_arn = active_consumer(&emulator, &arn, "push-sentence-probe").await;
        for (shape, shard) in &absent {
            let case = format!("{shape} against {named}");
            let answer = emulator
                .call(
                    "SubscribeToShard",
                    &json!({
                        "ConsumerARN": consumer_arn,
                        "ShardId": shard,
                        "StartingPosition": { "Type": "TRIM_HORIZON" },
                    }),
                )
                .await;
            assert_shard_search_failed(&case, &answer, &stream, shard);

            // The stream is stated by NAME: the ARN the ConsumerARN extends is not what a
            // client reads back out of the refusal.
            let message = error_message(&answer.1);
            assert!(
                !message.contains(&arn),
                "case {case}: the sentence names the resolved stream, not its ARN, got \
                 {message:?}"
            );
        }
    }
}

/// RULE at the published bounds: a shard id INSIDE the model's length range is searched for
/// and stated back by the search sentence, and one PAST that range is no shard id at all — the
/// model's own constraint refuses it before any shard map is searched, so a client sees the
/// constraint refusal rather than this operation's sentence.
#[tokio::test]
async fn a_shard_id_past_the_published_length_is_refused_before_the_search() {
    let emulator = Emulator::new();
    let stream = "absent-shard-lengths";
    let arn = active_stream(&emulator, stream, 1).await;

    // Both ends of the range and a length inside it: every one of them reaches the search.
    for length in [
        SHARD_ID_MIN_LENGTH,
        SHARD_ID_MAX_LENGTH / 2,
        SHARD_ID_MAX_LENGTH,
    ] {
        let shard = "s".repeat(length);
        let answer = emulator
            .call(
                "GetShardIterator",
                &iterator_request(StreamAddress::Name, stream, &arn, &shard),
            )
            .await;
        assert_shard_search_failed(
            &format!("an absent shard id of {length} characters"),
            &answer,
            stream,
            &shard,
        );
    }

    // One character past the upper bound, and well past it.
    for overshoot in [1usize, 97] {
        let shard = "s".repeat(SHARD_ID_MAX_LENGTH + overshoot);
        let case = format!("a shard id of {} characters", shard.len());
        let (status, body) = emulator
            .call(
                "GetShardIterator",
                &iterator_request(StreamAddress::Name, stream, &arn, &shard),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected the constraint refusal, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            VALIDATION_EXCEPTION,
            "case {case}: expected {VALIDATION_EXCEPTION}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            format!(
                "1 validation error detected: Value '{shard}' at 'shardId' failed to satisfy \
                 constraint: Member must have length less than or equal to \
                 {SHARD_ID_MAX_LENGTH}"
            ),
            "case {case}: expected the length clause, got {:?}",
            error_message(&body)
        );
    }
}
