// SPDX-License-Identifier: CC0-1.0

//! The Amazon Kinesis Data Streams resource types: which ACTIONS each of them supports, and
//! the resources this API provisions in that service's own store.
//!
//! The rule every case here holds the emulator to: **a resource type is provisioned by its
//! resource provider's handlers, so the CloudFormation registry reports the type in the class
//! that handler set puts it in — `FULLY_MUTABLE` for a provider that declares an `update`
//! handler, `IMMUTABLE` for one that declares create, read and delete without it — and Cloud
//! Control API, which acts on a resource ONLY through those handlers, refuses an action whose
//! handler the type does not declare with `UnsupportedActionException` and the sentence
//! "Resource type <TypeName> does not support <ACTION> action", while every action whose
//! handler the type DOES declare is served against the resource the OWNING service holds.**
//!
//! A registered consumer is the family's immutable member: the owning service publishes
//! `RegisterStreamConsumer`, `DescribeStreamConsumer`, `ListStreamConsumers` and
//! `DeregisterStreamConsumer` and nothing that changes a registration in place, so its
//! provider declares no `update` handler — while the data stream it reads has one, and takes
//! the very same tag patch.
//!
//! The first table spans the family, one row per type with the handler block the workspace
//! records for it (`service_common::cfn_provisioning`, the one catalogue the registry reports
//! a type's `handlers` from, so this suite cannot target a type the registry publishes
//! differently) and the provisioning class those handlers decide: the rows differ along which
//! handler is the missing one — none, no `update`, no `list` — and each is asked for all five
//! actions and for the class the registry reports it in.
//!
//! The second case is the round trip: a stream and a consumer created through this API are the
//! stream and the consumer Amazon Kinesis Data Streams' own API reports, the consumer's update
//! is refused while that service's record of it stays exactly as it was, and the same patch on
//! the parent stream applies.

use serde_json::{json, Value};

use super::emulator::{element, message, text, Emulator, SIGNING_REGION};
use super::unsupported_actions::{answer_for, assert_unsupported};

/// One row of the family table: the type, the handlers its resource provider declares (in the
/// order a provider definition schema lists them) and the provisioning class the registry
/// reports it in.
///
/// Source for each row: the owning service's own API, which is what a provider's handlers
/// call. `CreateStream`/`DescribeStreamSummary`/`ListStreams`/`DeleteStream` and the calls
/// that change a live stream give the data stream every handler, and
/// `CreateChannel`/`DescribeChannel`/`UpdateChannel`/`DeleteChannel`/`ListChannels` give the
/// delivery channel the same; `PutResourcePolicy`/`GetResourcePolicy`/`DeleteResourcePolicy`
/// give the resource policy every handler but `list`, that service publishing nothing that
/// enumerates such policies; and `RegisterStreamConsumer`/`DescribeStreamConsumer`/
/// `ListStreamConsumers`/`DeregisterStreamConsumer` give the registered consumer every handler
/// but `update`, that service publishing nothing that changes a registration in place.
const KINESIS_FAMILY: &[(&str, &[&str], &str)] = &[
    (
        "AWS::Kinesis::Stream",
        &["create", "read", "update", "delete", "list"],
        "FULLY_MUTABLE",
    ),
    (
        "AWS::Kinesis::Channel",
        &["create", "read", "update", "delete", "list"],
        "FULLY_MUTABLE",
    ),
    (
        "AWS::Kinesis::ResourcePolicy",
        &["create", "read", "update", "delete"],
        "FULLY_MUTABLE",
    ),
    (
        "AWS::Kinesis::StreamConsumer",
        &["create", "read", "delete", "list"],
        "IMMUTABLE",
    ),
];

/// The handler each action of this service calls, with the action word a refusal names it by.
const ACTIONS: &[(&str, &str)] = &[
    ("create", "CREATE"),
    ("read", "READ"),
    ("update", "UPDATE"),
    ("delete", "DELETE"),
    ("list", "LIST"),
];

#[tokio::test]
async fn each_kinesis_type_is_reported_and_gated_by_the_handlers_its_provider_declares() {
    let emulator = Emulator::with_cloudformation();

    for (type_name, handlers, provisioning) in KINESIS_FAMILY {
        // The handler block the workspace records for the type is the one both answers are
        // decided from, so the row states it rather than reading it off the code under test.
        let recorded = ::service_common::cfn_provisioning::declared_handlers(type_name)
            .unwrap_or_default();
        assert_eq!(
            recorded, *handlers,
            "case {type_name:?}: expected the handler block {handlers:?}, got {recorded:?}"
        );

        // What the REGISTRY reports: the provisioning class those handlers put the type in.
        let described = emulator
            .cfn_ok(
                "DescribeType",
                &[("Type", "RESOURCE"), ("TypeName", type_name)],
            )
            .await;
        let reported = element(&described, "ProvisioningType");
        assert_eq!(
            reported, *provisioning,
            "case {type_name:?}: expected ProvisioningType {provisioning:?}, got {reported:?} \
             from {described:?}"
        );

        // ...and what CLOUD CONTROL API does with each action: the one whose handler the type
        // does not declare is refused, and every other one reaches the type's handler.
        for (handler, action) in ACTIONS {
            let case = format!("{type_name} ({action})");
            let (status, body) = answer_for(&emulator, type_name, action).await;
            if handlers.contains(handler) {
                assert!(
                    !super::emulator::code(&body).contains("UnsupportedActionException"),
                    "case {case:?}: the type declares the {handler} handler, so the action must \
                     not be refused as unsupported, got {body:?}"
                );
            } else {
                assert_unsupported(status, &body, type_name, action, &case);
            }
        }
    }
}

/// The patch both halves of the round trip below carry: the one tag assignment the stream
/// takes and the consumer's update is refused for.
fn tag_patch() -> Value {
    json!([{ "op": "add", "path": "/Tags", "value": [{ "Key": "owner", "Value": "sim2real" }] }])
}

/// The two types the round trip below drives, published here because the cases around it name
/// them too.
const STREAM: &str = "AWS::Kinesis::Stream";
const CONSUMER: &str = "AWS::Kinesis::StreamConsumer";

#[tokio::test]
async fn a_stream_model_naming_no_stream_is_named_and_a_registration_states_both_its_values() {
    let emulator = Emulator::with_kinesis();

    // A model that names no stream: the property that carries this type's identifier is
    // optional in its schema, so the name is the provider's to pick — and the stream the
    // OWNING service then holds answers to it.
    let identifier = emulator
        .provision(STREAM, &json!({ "StreamModeDetails": { "StreamMode": "ON_DEMAND" } }))
        .await;
    let model = emulator.properties(STREAM, &identifier).await;
    assert_eq!(
        text(&model, "Name"),
        identifier,
        "case \"a model naming no stream\": expected the generated name to be the stream's own, \
         got {model:?}"
    );
    let summary = emulator
        .kinesis_ok("DescribeStreamSummary", json!({ "StreamName": identifier }))
        .await;
    assert_eq!(
        text(&summary["StreamDescriptionSummary"], "StreamName"),
        identifier,
        "case \"a model naming no stream\": expected Amazon Kinesis Data Streams to hold the \
         stream under the generated name, got {summary:?}"
    );

    // A registration is the pair of a consumer name and the stream it reads, both of which its
    // schema declares required: a model carrying either alone describes no registration, and
    // the front door says which key is missing.
    let rows: &[(&str, Value, &str)] = &[
        (
            "a registration naming no consumer",
            json!({ "StreamARN": engine::emulator_arn("kinesis", SIGNING_REGION, "stream/s") }),
            "ConsumerName",
        ),
        (
            "a registration naming no stream",
            json!({ "ConsumerName": "nameless-stream-consumer" }),
            "StreamARN",
        ),
        (
            "a registration carrying neither",
            json!({ "Tags": [] }),
            "ConsumerName",
        ),
    ];
    for (case, desired, missing) in rows {
        let (status, body) = emulator.create(CONSUMER, desired, None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert_eq!(
            message(&body),
            format!("Model validation failed (#: required key [{missing}] not found)"),
            "case {case:?}: unexpected wording"
        );
    }

    // And a name outside the domain the owning service publishes for a stream's name — 1 to 128
    // characters of letters, digits and `_`, `.`, `-` — is refused by the handler, which is
    // what keeps this API from holding a stream that service's own API could not.
    let long_name = "n".repeat(129);
    let unnamed: &[(&str, &str)] = &[
        ("a name carrying a space", "not a stream name"),
        ("a name carrying a colon", "stream:one"),
        ("a name one character past the longest admitted", &long_name),
    ];
    for (case, name) in unnamed {
        let accepted = emulator
            .create_ok(STREAM, &json!({ "Name": name, "ShardCount": 1 }), None)
            .await;
        let event = emulator.terminal(&text(&accepted, "RequestToken")).await;
        assert_eq!(
            text(&event, "OperationStatus"),
            "FAILED",
            "case {case:?}: expected the handler to refuse the name, got {event:?}"
        );
        assert_eq!(
            text(&event, "StatusMessage"),
            "Name must be 1 to 128 characters of letters, digits, '_', '.' and '-'",
            "case {case:?}: unexpected wording"
        );
    }
}

#[tokio::test]
async fn a_consumer_is_registered_with_kinesis_and_its_update_is_refused_while_the_stream_takes_it()
{
    let emulator = Emulator::with_kinesis();
    let stream_type = STREAM;
    let consumer_type = CONSUMER;
    let stream_name = "cc-kinesis-data-stream";
    let consumer_name = "cc-kinesis-consumer";

    // The data stream, created through this API: its identifier is the name every Kinesis
    // operation addresses a stream by.
    let identifier = emulator
        .provision(stream_type, &json!({ "Name": stream_name, "ShardCount": 1 }))
        .await;
    assert_eq!(
        identifier, stream_name,
        "case \"a created data stream\": expected the stream's name to identify it, got \
         {identifier:?}"
    );
    let model = emulator.properties(stream_type, &identifier).await;
    let stream_arn = text(&model, "Arn");

    // It is the stream the OWNING service holds: its own read reports it under the ARN this
    // API reported, so the resource exists where resources of the type live.
    let summary = emulator
        .kinesis_ok(
            "DescribeStreamSummary",
            json!({ "StreamName": stream_name }),
        )
        .await;
    let described = &summary["StreamDescriptionSummary"];
    assert_eq!(
        text(described, "StreamARN"),
        stream_arn,
        "case \"a created data stream\": expected Amazon Kinesis Data Streams to hold the \
         stream under the ARN this API reported, got {summary:?}"
    );

    // The consumer registered with it, created through this API: its identifier is the ARN
    // the owning service generates for a registration.
    let consumer_arn = emulator
        .provision(
            consumer_type,
            &json!({ "ConsumerName": consumer_name, "StreamARN": stream_arn }),
        )
        .await;
    assert!(
        consumer_arn.starts_with(&format!("{stream_arn}/consumer/{consumer_name}:")),
        "case \"a registered consumer\": expected the ARN of a consumer of this stream, got \
         {consumer_arn:?}"
    );

    // ...and it is the consumer the OWNING service holds, reported by its own read.
    let registered = emulator
        .kinesis_ok(
            "DescribeStreamConsumer",
            json!({ "ConsumerARN": consumer_arn }),
        )
        .await;
    let description = registered["ConsumerDescription"].clone();
    let before = registration(&description);
    for (member, expected) in [
        ("ConsumerName", consumer_name),
        ("ConsumerARN", consumer_arn.as_str()),
        ("StreamARN", stream_arn.as_str()),
    ] {
        assert_eq!(
            text(&description, member),
            expected,
            "case \"a registered consumer\": expected {member} to be {expected:?}, got \
             {description:?}"
        );
    }

    // The consumer's UPDATE is refused as an action its type does not support — decided from
    // the type's handler block, before the identifier or the patch is resolved.
    let (status, refused) = emulator
        .update(consumer_type, &consumer_arn, &tag_patch(), None)
        .await;
    assert_unsupported(
        status,
        &refused,
        consumer_type,
        "UPDATE",
        "a patch of a registered consumer",
    );

    // ...and the owning service's record of the consumer is exactly what it was: a refused
    // action changes nothing in the store the resource lives in.
    let after = registration(
        &emulator
            .kinesis_ok(
                "DescribeStreamConsumer",
                json!({ "ConsumerARN": consumer_arn }),
            )
            .await["ConsumerDescription"],
    );
    assert_eq!(
        after, before,
        "case \"a refused patch of a registered consumer\": expected Amazon Kinesis Data \
         Streams to hold the consumer unchanged, got {after:?}"
    );
    let tags = tags_of(&emulator, &consumer_arn).await;
    assert!(
        tags.is_empty(),
        "case \"a refused patch of a registered consumer\": expected the consumer to carry no \
         tag, got {tags:?}"
    );

    // The SAME patch on the parent stream applies: that type's provider declares an update
    // handler, and the tag it assigns is the tag the owning service then reports.
    let (status, patched) = emulator
        .update(stream_type, &identifier, &tag_patch(), None)
        .await;
    assert_eq!(
        status, 200,
        "case \"a patch of the parent stream\": expected HTTP 200, got {status} with body \
         {patched:?}"
    );
    let settled = emulator
        .settled(&text(&super::emulator::progress(&patched), "RequestToken"))
        .await;
    assert_eq!(
        text(&settled, "Identifier"),
        identifier,
        "case \"a patch of the parent stream\": expected the request to name the stream, got \
         {settled:?}"
    );
    let reported = tags_of(&emulator, &stream_arn).await;
    assert_eq!(
        reported,
        vec![("owner".to_string(), "sim2real".to_string())],
        "case \"a patch of the parent stream\": expected Amazon Kinesis Data Streams to report \
         the assigned tag, got {reported:?}"
    );

    // And the consumer the stream carries is still the one it carried, tagless: the patch that
    // applied to the stream did not reach the registration.
    let still = registration(
        &emulator
            .kinesis_ok(
                "DescribeStreamConsumer",
                json!({ "ConsumerARN": consumer_arn }),
            )
            .await["ConsumerDescription"],
    );
    assert_eq!(
        still, before,
        "case \"the consumer beside a patched stream\": expected the registration to be \
         unchanged, got {still:?}"
    );
    let tags = tags_of(&emulator, &consumer_arn).await;
    assert!(
        tags.is_empty(),
        "case \"the consumer beside a patched stream\": expected the consumer to carry no tag, \
         got {tags:?}"
    );
}

/// What the OWNING service's read reports about a registration itself: the consumer's name,
/// the ARN it answers to, the stream it reads and the instant it was registered at.
///
/// `ConsumerStatus` is deliberately NOT part of it: a registration starts `CREATING` and the
/// clock owes it `ACTIVE`, so a case about whether a registration CHANGED compares what the
/// registration is rather than where that transition has got to.
fn registration(description: &Value) -> Vec<(&'static str, String)> {
    [
        "ConsumerName",
        "ConsumerARN",
        "StreamARN",
        "ConsumerCreationTimestamp",
    ]
    .into_iter()
    .map(|member| (member, description[member].to_string()))
    .collect()
}

/// The tags the OWNING service reports for one of its resources, by the ARN that service keys
/// it under — a data stream's or a registered consumer's alike, which is what its own
/// `ListTagsForResource` takes.
async fn tags_of(emulator: &Emulator, resource_arn: &str) -> Vec<(String, String)> {
    let listed = emulator
        .kinesis_ok(
            "ListTagsForResource",
            json!({ "ResourceARN": resource_arn }),
        )
        .await;
    listed["Tags"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|tag| (text(tag, "Key"), text(tag, "Value")))
        .collect()
}
