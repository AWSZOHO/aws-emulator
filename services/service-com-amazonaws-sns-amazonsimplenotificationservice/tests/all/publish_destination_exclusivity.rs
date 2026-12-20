// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the destination a publish names: exactly one of them.
//!
//! The RULE asserted here: "If you don't specify a value for the TargetArn parameter, you
//! must specify a value for the PhoneNumber or TopicArn parameters" (`PublishInput$TargetArn`)
//! — the destination members are mutually exclusive, so a publish naming a topic through
//! either member is served, and a publish naming more than one destination is refused with
//! `InvalidParameter` (HTTP 400) and the sentence SNS states for that condition, which names
//! the two destination members the REQUEST carried and no value from it.
//!
//! The rows differ along what the rule generalises over: which member carried the topic, which
//! second destination member was named beside it, and how many of the three the request
//! carried.

use super::topics_subscriptions_publish::{Answer, Sns};

/// The sentence a publish naming more than one destination is refused with: the two members
/// the request carried, in the order `PublishInput` declares its three alternative
/// destinations (`TopicArn`, `TargetArn`, `PhoneNumber` —
/// `smithy_query(query="operation", operation="Publish")`). Every other word of it is fixed
/// for this condition.
fn both_destinations_refusal(first: &str, second: &str) -> String {
    format!(
        "Invalid parameter: {first} Reason: Both {first} and {second} specified. Use only one \
         or the other."
    )
}

/// A phone number in the form SNS documents for the member, which no row below reaches
/// delivery for: each is refused for naming a second destination beside it.
const PHONE_NUMBER: &str = "+15555550142";

/// The sentence a publish naming NO destination is refused with.
const NO_DESTINATION_REFUSAL: &str =
    "Invalid parameter: TopicArn or TargetArn Reason: no value for required parameter";

/// Publish with the destination members given, answering the call.
async fn publish(sns: &Sns, destinations: &[(&str, &str)]) -> Answer {
    let mut params: Vec<(&str, &str)> = destinations.to_vec();
    params.push(("Message", "a message"));
    sns.call("Publish", &params).await
}

/// One row of the destination table: the case, the destination members the publish names,
/// and the refusal the call must answer (`None` when it must be served).
type DestinationCase<'a> = (&'a str, &'a [(&'a str, &'a str)], Option<String>);

/// A publish naming ONE destination is served, whichever member carried it; a publish naming
/// two is refused with the service's sentence for that condition, naming the two members it
/// carried.
#[tokio::test]
async fn a_publish_names_exactly_one_destination() {
    let sns = Sns::new();
    let topic = sns.topic("destination-topic").await;
    let other = sns.topic("destination-other-topic").await;

    // (case, the destination members named, the refusal the call must answer — `None` when it
    //  must be served)
    let rows: &[DestinationCase<'_>] = &[
        (
            "a topic named by TopicArn",
            &[("TopicArn", topic.as_str())],
            None,
        ),
        (
            // "a message to a mobile platform endpoint (when you specify the TargetArn)"
            // (`Publish`) — a topic's ARN is a target too, and is served like one.
            "the same topic named by TargetArn",
            &[("TargetArn", topic.as_str())],
            None,
        ),
        (
            "one topic named by both members",
            &[("TopicArn", topic.as_str()), ("TargetArn", topic.as_str())],
            Some(both_destinations_refusal("TopicArn", "TargetArn")),
        ),
        (
            "two different topics, one per member",
            &[("TopicArn", topic.as_str()), ("TargetArn", other.as_str())],
            Some(both_destinations_refusal("TopicArn", "TargetArn")),
        ),
        (
            "a topic and a phone number",
            &[("TopicArn", topic.as_str()), ("PhoneNumber", PHONE_NUMBER)],
            Some(both_destinations_refusal("TopicArn", "PhoneNumber")),
        ),
        (
            "a target and a phone number",
            &[("TargetArn", topic.as_str()), ("PhoneNumber", PHONE_NUMBER)],
            Some(both_destinations_refusal("TargetArn", "PhoneNumber")),
        ),
        (
            "all three destinations at once",
            &[
                ("TopicArn", topic.as_str()),
                ("TargetArn", other.as_str()),
                ("PhoneNumber", PHONE_NUMBER),
            ],
            Some(both_destinations_refusal("TopicArn", "TargetArn")),
        ),
        (
            "no destination at all",
            &[],
            Some(NO_DESTINATION_REFUSAL.to_string()),
        ),
    ];

    for (case, destinations, refusal) in rows {
        let answer = publish(&sns, destinations).await;
        match refusal {
            None => {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: expected the publish to be served, got {} / {}",
                    answer.status, answer.body
                );
                let message_id = answer.element("MessageId").unwrap_or_default();
                assert!(
                    !message_id.is_empty(),
                    "case {case:?}: a served publish answers the id of the message it saved, \
                     got {}",
                    answer.body
                );
            }
            Some(expected) => {
                assert_eq!(
                    answer.status, 400,
                    "case {case:?}: expected HTTP 400, got {} / {}",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.code(),
                    "InvalidParameter",
                    "case {case:?}: expected the code InvalidParameter, got {}",
                    answer.body
                );
                let message = answer.element("Message").unwrap_or_default();
                assert_eq!(
                    &message, expected,
                    "case {case:?}: expected the message {expected:?}, got {message:?}"
                );
            }
        }
    }
}
