// SPDX-License-Identifier: CC0-1.0

//! The VALUE half of a boundary constraint refusal's clause about a COLLECTION member, end
//! to end over HTTP.
//!
//! The wire harness is the pool lifecycle suite's
//! ([`crate::kinesis_video_stream_pool_lifecycle`]): one `MultiServiceRouter` with this
//! service mounted on one shared engine, so every assertion here is about the emulator's HTTP
//! behaviour rather than an internal helper.
//!
//! The RULE pinned here, one level above the recorded cases (one list on one operation):
//!
//! > A clause of a boundary constraint refusal about a member whose own `@length` a
//! > COLLECTION broke states that collection as the request carried it — `Value
//! > '<the collection>' at '<member path>' failed to satisfy constraint: <requirement>` —
//! > rendered as a list renders (`[<element>, …]`, `[]` when it is empty), with a STRUCTURE
//! > element printed under its shape's name over the members that shape declares
//! > (`<Shape>(<member>=<value>, …)`, in declaration order and in the model's lowerCamel
//! > spelling). The envelope, the member path and the requirement are the framework's, and a
//! > clause about a scalar member is untouched.
//!
//! The rows span what the rule generalises over: WHICH collection member of the service broke
//! its bound (a list of structures, a list of strings, the tagging API's own `tags`), WHICH
//! end of the `@length` it broke (the minimum, with the empty collection that breaks it, and
//! the maximum, one element past it), the OPERATION it arrived on, and how many elements the
//! refused collection carried.

use serde_json::{json, Value};

use crate::kinesis_video_stream_pool_lifecycle::{Emulator, Response, ACCOUNT, REGION};

/// The routes the rows drive, from `smithy_query(query="digest")`.
const STREAM_PIPELINES: &str = "/sdk-media-stream-pipelines";
const TAG_RESOURCE: &str = "/tags?operation=tag-resource";
const UNTAG_RESOURCE: &str = "/tags?operation=untag-resource";
const POOLS: &str = "/media-pipeline-kinesis-video-stream-pools";

/// The wire error-shape name restJson1 resolves from `x-amzn-errortype` for a boundary
/// refusal.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The most elements `TagList` and `TagKeyList` admit
/// (`smithy_query(query="shape",shape="TagList,TagKeyList")` — `@length` 1..200).
const MAX_TAGS: usize = 200;

/// The most elements `MediaStreamSinkList` admits
/// (`smithy_query(query="operation",operation="CreateMediaStreamPipeline")` — `Sinks`
/// `@length` 1..2).
const MAX_SINKS: usize = 2;

/// The requirement half of a `@length` clause, as the framework words both ends of one.
fn at_least(bound: usize) -> String {
    format!("Member must have length greater than or equal to {bound}")
}

fn at_most(bound: usize) -> String {
    format!("Member must have length less than or equal to {bound}")
}

/// AWS's envelope over the clauses of one refusal.
fn envelope(clauses: &[String]) -> String {
    match clauses {
        [single] => format!("1 validation error detected: {single}"),
        many => format!(
            "{} validation errors detected: {}",
            many.len(),
            many.join("; ")
        ),
    }
}

/// The clause a violation is stated with: the submitted value, the member's wire path and the
/// requirement it broke.
fn clause(value: &str, member: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{member}' failed to satisfy constraint: {requirement}")
}

/// The `message` of an error answer, whichever casing the layer that produced it spells.
fn message_of(response: &Response) -> String {
    response
        .body
        .pointer("/message")
        .or_else(|| response.body.pointer("/Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Assert `response` is the boundary's refusal and hand back its message.
fn boundary_message(case: &str, response: &Response) -> String {
    assert_eq!(
        response.status, 400,
        "case {case:?}: expected 400, got {} body {:?}",
        response.status, response.body
    );
    assert_eq!(
        response.error_code(),
        VALIDATION_EXCEPTION,
        "case {case:?}: expected the boundary's error code, got {:?}",
        response.body
    );
    message_of(response)
}

/// A list as a clause renders it: the elements in order, comma-separated, in brackets.
fn rendered_list(elements: &[String]) -> String {
    format!("[{}]", elements.join(", "))
}

/// A Kinesis Video Stream pool ARN of this account, which is what a media stream sink names
/// (`MediaStreamSink$SinkArn`, target `Arn`).
fn pool_arn(name: &str) -> String {
    format!(
        "arn:aws:chime:{REGION}:{ACCOUNT}:media-pipeline-kinesis-video-stream-pool/{name}"
    )
}

/// A media pipeline ARN of this account, which is what a tagging call addresses.
fn pipeline_arn() -> String {
    format!("arn:aws:chime:{REGION}:{ACCOUNT}:media-pipeline/8f14e45f-ceea-467a-9ba1-3d1e2b3c4d5e")
}

/// One `MediaStreamSink` as the request sends it.
fn sink(index: usize) -> Value {
    json!({
        "SinkArn": pool_arn(&format!("pool-{index}")),
        "SinkType": "KinesisVideoStreamPool",
        "ReservedStreamCapacity": index + 1,
        "MediaStreamType": "IndividualAudio",
    })
}

/// The same sink as a clause prints it: the shape's name over the members `MediaStreamSink`
/// declares, in declaration order and in their lowerCamel wire spelling
/// (`smithy_query(query="shape",shape="MediaStreamSink")` — `SinkArn`, `SinkType`,
/// `ReservedStreamCapacity`, `MediaStreamType`).
fn rendered_sink(index: usize) -> String {
    format!(
        "MediaStreamSink(sinkArn={}, sinkType=KinesisVideoStreamPool, \
         reservedStreamCapacity={}, mediaStreamType=IndividualAudio)",
        pool_arn(&format!("pool-{index}")),
        index + 1
    )
}

/// A `CreateMediaStreamPipeline` body carrying `sinks`, otherwise valid: one source naming a
/// meeting of this account, which is the smallest source list the model admits.
fn stream_pipeline(sinks: Vec<Value>) -> Value {
    json!({
        "Sources": [{
            "SourceType": "ChimeSdkMeeting",
            "SourceArn": format!(
                "arn:aws:chime:{REGION}:{ACCOUNT}:meeting/f8c3de3d-1fea-4d7c-a8b0-29f63c4c3454"
            ),
        }],
        "Sinks": sinks,
    })
}

/// RULE: a clause about a list of STRUCTURES quotes the list the request carried, each
/// element printed under its shape's name — at both ends of the member's `@length`, and
/// whatever the list holds.
#[tokio::test]
async fn a_structure_lists_clause_quotes_the_submitted_list() {
    let emulator = Emulator::new();

    // One element past the published maximum: the smallest request that bound refuses.
    let over: Vec<Value> = (0..=MAX_SINKS).map(sink).collect();
    let rendered: Vec<String> = (0..=MAX_SINKS).map(rendered_sink).collect();
    let case = "one sink past the maximum";
    let refused = emulator
        .call("POST", STREAM_PIPELINES, Some(stream_pipeline(over)))
        .await;
    let message = boundary_message(case, &refused);
    assert_eq!(
        message,
        envelope(&[clause(
            &rendered_list(&rendered),
            "sinks",
            &at_most(MAX_SINKS)
        )]),
        "case {case:?}: expected the submitted sinks quoted, got {message:?}"
    );

    // The other end of the same bound: the empty list that breaks the minimum renders `[]`.
    let case = "no sink at all";
    let refused = emulator
        .call("POST", STREAM_PIPELINES, Some(stream_pipeline(Vec::new())))
        .await;
    let message = boundary_message(case, &refused);
    assert_eq!(
        message,
        envelope(&[clause("[]", "sinks", &at_least(1))]),
        "case {case:?}: expected the empty list quoted, got {message:?}"
    );

    // And the lengths the bound admits are served, so the rendering changed nothing about
    // which requests are refused. The pool the sinks name has to exist for the create to be
    // served, so each row names a pool this emulator holds.
    for count in 1..=MAX_SINKS {
        let mut sinks: Vec<Value> = Vec::new();
        for index in 0..count {
            let name = format!("admitted-{count}-{index}");
            let created = emulator
                .call(
                    "POST",
                    POOLS,
                    Some(json!({
                        "PoolName": name,
                        "StreamConfiguration": { "Region": REGION, "DataRetentionInHours": 2 },
                    })),
                )
                .await;
            let arn = created.str_at("/KinesisVideoStreamPoolConfiguration/PoolArn");
            assert!(
                !arn.is_empty(),
                "case setup: expected a created pool to carry an ARN, got {:?}",
                created.body
            );
            sinks.push(json!({
                "SinkArn": arn,
                "SinkType": "KinesisVideoStreamPool",
                "ReservedStreamCapacity": 1,
                "MediaStreamType": "IndividualAudio",
            }));
        }
        let case = format!("{count} sinks, inside the bound");
        let served = emulator
            .call("POST", STREAM_PIPELINES, Some(stream_pipeline(sinks)))
            .await;
        assert_ne!(
            served.status, 400,
            "case {case:?}: a sink list inside the bound must not be refused at the boundary, \
             got {} body {:?}",
            served.status, served.body
        );
    }
}

/// RULE (the tagging API's own collections): the same value half is stated for the tag list a
/// tagging call carries and for the key list the removal direction carries — the shared
/// routes every resource of this family is tagged through.
#[tokio::test]
async fn a_tagging_calls_collection_clause_quotes_the_submitted_collection() {
    let emulator = Emulator::new();
    let arn = pipeline_arn();

    // The empty tag list, which breaks the `@length` minimum: the recorded case, and the one
    // collection whose rendering is settled by its size alone.
    let case = "an empty tag list";
    let refused = emulator
        .call(
            "POST",
            TAG_RESOURCE,
            Some(json!({ "ResourceARN": arn, "Tags": [] })),
        )
        .await;
    let message = boundary_message(case, &refused);
    assert_eq!(
        message,
        envelope(&[clause("[]", "tags", &at_least(1))]),
        "case {case:?}: expected the empty list quoted, got {message:?}"
    );

    // One tag past the published maximum, which is the other end of the same bound: the
    // clause quotes every element, each printed under `Tag`'s own members
    // (`smithy_query(query="shape",shape="Tag")` — `Key`, `Value`).
    let pairs: Vec<(String, String)> = (0..=MAX_TAGS)
        .map(|index| (format!("k{index:03}"), format!("v{index:03}")))
        .collect();
    let tags: Vec<Value> = pairs
        .iter()
        .map(|(key, value)| json!({ "Key": key, "Value": value }))
        .collect();
    let rendered: Vec<String> = pairs
        .iter()
        .map(|(key, value)| format!("Tag(key={key}, value={value})"))
        .collect();
    let case = "one tag past the maximum";
    let refused = emulator
        .call(
            "POST",
            TAG_RESOURCE,
            Some(json!({ "ResourceARN": arn, "Tags": tags })),
        )
        .await;
    let message = boundary_message(case, &refused);
    assert_eq!(
        message,
        envelope(&[clause(
            &rendered_list(&rendered),
            "tags",
            &at_most(MAX_TAGS)
        )]),
        "case {case:?}: expected the submitted tags quoted, got {message:?}"
    );

    // The removal direction, whose collection holds STRINGS rather than structures: the
    // elements are the keys themselves.
    let case = "an empty key list";
    let refused = emulator
        .call(
            "POST",
            UNTAG_RESOURCE,
            Some(json!({ "ResourceARN": arn, "TagKeys": [] })),
        )
        .await;
    let message = boundary_message(case, &refused);
    assert_eq!(
        message,
        envelope(&[clause("[]", "tagKeys", &at_least(1))]),
        "case {case:?}: expected the empty list quoted, got {message:?}"
    );

    let keys: Vec<String> = (0..=MAX_TAGS).map(|index| format!("k{index:03}")).collect();
    let case = "one key past the maximum";
    let refused = emulator
        .call(
            "POST",
            UNTAG_RESOURCE,
            Some(json!({ "ResourceARN": arn, "TagKeys": keys.clone() })),
        )
        .await;
    let message = boundary_message(case, &refused);
    assert_eq!(
        message,
        envelope(&[clause(
            &rendered_list(&keys),
            "tagKeys",
            &at_most(MAX_TAGS)
        )]),
        "case {case:?}: expected the submitted keys quoted, got {message:?}"
    );
}

/// RULE (what the rendering is NOT): the clause states the collection and never the
/// validating walk's own size summary of it, and a clause about a SCALAR member beside it is
/// untouched — both halves asserted on one request that breaks a collection bound and a
/// scalar constraint at once.
#[tokio::test]
async fn the_clause_states_the_collection_and_leaves_a_scalar_clause_alone() {
    let emulator = Emulator::new();
    let case = "an empty tag list beside an ARN outside its expression";
    let refused = emulator
        .call(
            "POST",
            TAG_RESOURCE,
            Some(json!({ "ResourceARN": "not an arn", "Tags": [] })),
        )
        .await;
    let message = boundary_message(case, &refused);
    assert!(
        message.starts_with("2 validation errors detected: "),
        "case {case:?}: expected AWS's plural envelope, got {message:?}"
    );
    for stated in [
        clause("[]", "tags", &at_least(1)),
        clause(
            "not an arn",
            "resourceARN",
            r"Member must satisfy regular expression pattern: ^arn[\/\:\-\_\.a-zA-Z0-9]+$",
        ),
    ] {
        assert!(
            message.contains(&stated),
            "case {case:?}: expected the clause {stated:?}, got {message:?}"
        );
    }
    for summary in ["0 items", "0 entries", "Value at 'tags'"] {
        assert!(
            !message.contains(summary),
            "case {case:?}: expected no trace of the walk's own {summary:?}, got {message:?}"
        );
    }
}
