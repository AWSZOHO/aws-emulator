// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the `ResourceArn` SNS's TAGGING operations take, driven over the wire
//! through the router the emulator serves in production.
//!
//! The RULE asserted here: SNS holds tags on TOPICS alone, so a tagging operation whose
//! `ResourceArn` names anything else is refused `InvalidParameter` (HTTP 400) with the whole
//! sentence SNS words for that condition — `Invalid parameter: The given ARN is not supported
//! by tagging operations`, which names neither the member the ARN arrived in nor the ARN
//! itself — while the same tag applied to the owning TOPIC's ARN is served and reads back.
//!
//! The rows differ along what the rule generalises over: which resource the unsupported ARN
//! names (a subscription of the topic, a platform application, a device endpoint, another
//! service's resource) and which of the three tagging operations carried it.

use super::topics_subscriptions_publish::{Answer, Sns};

/// The sentence SNS refuses such a call with, spelled out here rather than read from the
/// implementation so the WORDING is what this suite pins: fixed text in full, carrying neither
/// the member the ARN arrived in nor the ARN itself.
const NOT_TAGGABLE: &str =
    "Invalid parameter: The given ARN is not supported by tagging operations";

/// The code SNS names a refusal of a parameter by, as the modelled
/// `InvalidParameterException`'s `awsQueryError` declares it.
const INVALID_PARAMETER: &str = "InvalidParameter";

/// The tag every call below writes, reads or removes.
const TAG_KEY: &str = "team";
const TAG_VALUE: &str = "payments";

/// One tagging operation, with the parameters it carries beside its `ResourceArn`.
type Tagging = (&'static str, &'static [(&'static str, &'static str)]);

/// Every operation of this service whose input is a `ResourceArn` and a tag set.
///
/// Source: the operations whose input carries `ResourceArn` beside `Tags` or `TagKeys`
/// (`smithy_query(query="digest")`) — the three that read or write a resource's tags.
const TAGGING: &[Tagging] = &[
    (
        "TagResource",
        &[("Tags.member.1.Key", TAG_KEY), ("Tags.member.1.Value", TAG_VALUE)],
    ),
    ("UntagResource", &[("TagKeys.member.1", TAG_KEY)]),
    ("ListTagsForResource", &[]),
];

/// One tagging call against `resource`.
async fn tagging(sns: &Sns, operation: &str, extra: &[(&str, &str)], resource: &str) -> Answer {
    let mut params: Vec<(&str, &str)> = vec![("ResourceArn", resource)];
    params.extend(extra.iter().copied());
    sns.call(operation, &params).await
}

/// Each tagging operation refuses an ARN that names no topic with SNS's own sentence, and
/// serves the same tag on the topic that owns the resource the refused ARN named.
#[tokio::test]
async fn a_tagging_operation_takes_a_topic_arn_and_no_other_resource() {
    let sns = Sns::new();
    let topic = sns.topic("tagging-resource-arn").await;

    // A real subscription of that topic, so the refused ARN names a resource the account
    // actually holds: the refusal is about the KIND of resource, not about its absence.
    let subscribed = sns
        .call(
            "Subscribe",
            &[
                ("TopicArn", &topic),
                ("Protocol", "sqs"),
                (
                    "Endpoint",
                    "arn:aws:sqs:us-east-1:000000000000:tagging-resource-arn",
                ),
                ("ReturnSubscriptionArn", "true"),
            ],
        )
        .await;
    let subscription = subscribed
        .element("SubscriptionArn")
        .unwrap_or_else(|| panic!("no SubscriptionArn in {}", subscribed.body));

    // (case, the ARN no tagging operation supports)
    let unsupported: &[(&str, String)] = &[
        ("a subscription of the topic", subscription),
        (
            "a platform application",
            "arn:aws:sns:us-east-1:000000000000:app/GCM/tagging-app".to_string(),
        ),
        (
            "a device endpoint",
            "arn:aws:sns:us-east-1:000000000000:endpoint/GCM/tagging-app/\
             22222222-2222-4222-8222-222222222222"
                .to_string(),
        ),
        (
            "another service's resource",
            "arn:aws:sqs:us-east-1:000000000000:tagging-resource-arn".to_string(),
        ),
    ];

    for (operation, extra) in TAGGING {
        for (case, resource) in unsupported {
            let answer = tagging(&sns, operation, extra, resource).await;
            assert_eq!(
                answer.status, 400,
                "case {case:?} through {operation}: expected HTTP 400, got {} / {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.code(),
                INVALID_PARAMETER,
                "case {case:?} through {operation}: expected {INVALID_PARAMETER}, got {}",
                answer.body
            );
            let message = answer.element("Message").unwrap_or_default();
            assert_eq!(
                message, NOT_TAGGABLE,
                "case {case:?} through {operation}: unexpected sentence, got {message:?}"
            );
        }

        // The control: the owning TOPIC's ARN is the resource every one of them does support.
        let answer = tagging(&sns, operation, extra, &topic).await;
        assert_eq!(
            answer.status, 200,
            "case \"the owning topic\" through {operation}: expected HTTP 200, got {} / {}",
            answer.status, answer.body
        );
    }

    // And the tag the control wrote is the one the topic reports, so the served path really
    // did write through to the record the refused ARNs could not name.
    let written = sns
        .call(
            "TagResource",
            &[
                ("ResourceArn", &topic),
                ("Tags.member.1.Key", TAG_KEY),
                ("Tags.member.1.Value", TAG_VALUE),
            ],
        )
        .await;
    assert_eq!(
        written.status, 200,
        "TagResource on the topic expected HTTP 200, got {} / {}",
        written.status, written.body
    );
    let listed = sns
        .call("ListTagsForResource", &[("ResourceArn", &topic)])
        .await;
    assert_eq!(
        (listed.element("Key"), listed.element("Value")),
        (Some(TAG_KEY.to_string()), Some(TAG_VALUE.to_string())),
        "the topic must report the tag the served call wrote, got {}",
        listed.body
    );
}
