// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the tracing mode in the attribute map a topic READ projects, driven
//! over the wire through the router the emulator serves in production.
//!
//! The RULE asserted here: `GetTopicAttributes` projects the attributes SNS computes for the
//! topic beside the ones its owner WROTE, so a configurable attribute nobody wrote is no entry
//! of that map at all — the documented default describes how the topic is run, not a key the
//! read answers. SNS states exactly that of the other two configurable attributes
//! (`smithy_query(query="doc",shape="GetTopicAttributesResponse",member="Attributes")`: "Amazon
//! SNS returns this attribute only if you explicitly set it" of `MaximumMessageSize`, and "if
//! the API response does not include the `SignatureVersion` attribute, it means that the
//! `SignatureVersion` for the topic has value 1"), and the recorded attribute map of a topic
//! nobody configured a mode for carries no `TracingConfig` entry either.
//!
//! The default is still the mode the topic HOLDS: a re-create naming it asks for the topic this
//! one already is, which is what the idempotence row below pins.
//!
//! What a topic does with a mode it was GIVEN — either kind taking either documented mode, and
//! a value outside them refused — is `topic_tracing_mode_on_either_kind.rs`; the rows here
//! differ along what this rule generalises over: the kind of topic, how the topic came to carry
//! no written mode (never written, written then cleared), the call that created it, and the
//! other configurable attributes SNS answers nothing for until they are set.

use service_com_amazonaws_sns_amazonsimplenotificationservice::state::topic_attributes::{
    TRACING_CONFIG_ACTIVE, TRACING_CONFIG_ATTRIBUTE, TRACING_CONFIG_PASS_THROUGH,
};

use super::topics_subscriptions_publish::{attribute_map, Sns};

/// The attribute under test, the mode SNS documents as its default, and the other mode, in the
/// service's own spelling.
const TRACING_CONFIG: &str = TRACING_CONFIG_ATTRIBUTE;
const PASS_THROUGH: &str = TRACING_CONFIG_PASS_THROUGH;
const ACTIVE: &str = TRACING_CONFIG_ACTIVE;

/// The code SNS names a refusal of a parameter by.
const INVALID_PARAMETER: &str = "InvalidParameter";

/// The sentence SNS refuses a re-create that asks for a topic the account already holds under
/// different attributes with: the member that conflicts and the condition, with neither the
/// attribute's name nor either value in it.
const TOPIC_ALREADY_EXISTS: &str =
    "Invalid parameter: Attributes Reason: Topic already exists with different attributes";

/// One topic the rows below are read from: the case, the topic's name, and whether that name
/// names a FIFO topic.
type Subject = (&'static str, &'static str, bool);

const SUBJECTS: &[Subject] = &[
    ("a standard topic", "default-tracing-standard", false),
    ("a FIFO topic", "default-tracing-ordered.fifo", true),
];

/// The mode `topic` reports right now, or `None` when its attribute map carries no such entry.
async fn reported_mode(sns: &Sns, case: &str, topic: &str) -> Option<String> {
    let answer = sns.call("GetTopicAttributes", &[("TopicArn", topic)]).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: GetTopicAttributes expected 200, got {} / {}",
        answer.status, answer.body
    );
    attribute_map(&answer).get(TRACING_CONFIG).cloned()
}

/// A topic of either kind carries NO tracing entry before anyone writes a mode, and carries
/// none again once a written mode is cleared.
#[tokio::test]
async fn a_topic_nobody_configured_reports_no_tracing_mode_at_all() {
    let sns = Sns::new();

    for (case, name, _) in SUBJECTS {
        let arn = sns.topic(name).await;
        let held = reported_mode(&sns, case, &arn).await;
        assert_eq!(
            held, None,
            "case {case:?}: a topic with no tracing mode set must report no such entry, got \
             {held:?}"
        );

        // A written mode IS reported, so the entry reports what the topic was given and its
        // absence is about the write and not about the operation.
        let written = sns
            .call(
                "SetTopicAttributes",
                &[
                    ("TopicArn", &arn),
                    ("AttributeName", TRACING_CONFIG),
                    ("AttributeValue", ACTIVE),
                ],
            )
            .await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: writing the mode expected 200, got {} / {}",
            written.status, written.body
        );
        let held = reported_mode(&sns, case, &arn).await;
        assert_eq!(
            held.as_deref(),
            Some(ACTIVE),
            "case {case:?}: the written mode must be reported, got {held:?}"
        );

        // …and a write carrying NO value clears the attribute, which leaves the topic
        // reporting what a topic that was never given one reports.
        let cleared = sns
            .call(
                "SetTopicAttributes",
                &[("TopicArn", &arn), ("AttributeName", TRACING_CONFIG)],
            )
            .await;
        assert_eq!(
            cleared.status, 200,
            "case {case:?}: clearing the mode expected 200, got {} / {}",
            cleared.status, cleared.body
        );
        let held = reported_mode(&sns, case, &arn).await;
        assert_eq!(
            held, None,
            "case {case:?}: a cleared mode must leave no entry behind, got {held:?}"
        );
    }
}

/// The rule is the ATTRIBUTE's, not the tracing mode's: every configurable attribute SNS
/// answers nothing for until it is set is absent from the map of a topic nobody wrote it on,
/// and reported once written.
///
/// Source: `GetTopicAttributesResponse$Attributes` — "Amazon SNS returns this attribute only if
/// you explicitly set it" (`MaximumMessageSize`) and "if the API response does not include the
/// `SignatureVersion` attribute, it means that the `SignatureVersion` for the topic has value
/// 1".
#[tokio::test]
async fn a_configurable_attribute_is_reported_only_once_it_is_written() {
    let sns = Sns::new();
    // (case, attribute, the value written on the second half of the row)
    let attributes: &[(&str, &str, &str)] = &[
        ("the tracing mode", TRACING_CONFIG, ACTIVE),
        ("the message-size ceiling", "MaximumMessageSize", "2048"),
        ("the signature version", "SignatureVersion", "2"),
    ];

    for (index, (case, attribute, value)) in attributes.iter().enumerate() {
        let arn = sns.topic(&format!("unwritten-{index:02}")).await;
        let held = attribute_map(&sns.call("GetTopicAttributes", &[("TopicArn", &arn)]).await);
        assert!(
            !held.contains_key(*attribute),
            "case {case:?}: an attribute nobody wrote must be no entry of the map, got {held:?}"
        );

        let written = sns
            .call(
                "SetTopicAttributes",
                &[
                    ("TopicArn", &arn),
                    ("AttributeName", attribute),
                    ("AttributeValue", value),
                ],
            )
            .await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: writing {attribute} expected 200, got {} / {}",
            written.status, written.body
        );
        let held = attribute_map(&sns.call("GetTopicAttributes", &[("TopicArn", &arn)]).await);
        assert_eq!(
            held.get(*attribute).map(String::as_str),
            Some(*value),
            "case {case:?}: a written attribute must be reported, got {held:?}"
        );
    }
}

/// The entry follows the WRITE, not the call that performed it: a topic created with other
/// attributes carries no tracing entry, and one created with a mode spelled out carries it.
#[tokio::test]
async fn a_created_topic_reports_the_mode_its_create_wrote() {
    let sns = Sns::new();
    // (case, the attribute the create carries beside the kind, its value, the mode the topic
    // must report afterwards)
    let created_with: &[(&str, &str, &str, Option<&str>)] = &[
        ("a display name", "DisplayName", "default tracing probe", None),
        ("an encryption key id", "KmsMasterKeyId", "alias/aws/sns", None),
        // The default spelled out: the create WROTE a mode, so the topic reports it.
        (
            "the default mode itself",
            TRACING_CONFIG,
            PASS_THROUGH,
            Some(PASS_THROUGH),
        ),
        ("the other mode", TRACING_CONFIG, ACTIVE, Some(ACTIVE)),
    ];

    for (index, (case, attribute, value, expected)) in created_with.iter().enumerate() {
        for (kind, _, is_fifo) in SUBJECTS {
            let case = format!("{case} on {kind}");
            let name = format!("created-default-{index:02}-{}", if *is_fifo { "ordered.fifo" } else { "plain" });
            let mut params: Vec<(&str, &str)> = vec![("Name", &name)];
            if *is_fifo {
                params.push(("Attributes.entry.1.key", "FifoTopic"));
                params.push(("Attributes.entry.1.value", "true"));
            }
            params.push(("Attributes.entry.2.key", attribute));
            params.push(("Attributes.entry.2.value", value));
            let created = sns.call("CreateTopic", &params).await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: CreateTopic expected 200, got {} / {}",
                created.status, created.body
            );
            let arn = created
                .element("TopicArn")
                .unwrap_or_else(|| panic!("case {case:?}: no TopicArn in {}", created.body));
            let held = reported_mode(&sns, &case, &arn).await;
            assert_eq!(
                held.as_deref(),
                *expected,
                "case {case:?}: expected the tracing entry {expected:?}, got {held:?}"
            );
        }
    }
}

/// A re-create asks for what the topic already IS, and the mode a topic is RUN under is the
/// documented default until its owner writes the other one — so a re-create naming that default
/// is idempotent whether or not anyone wrote it, and one naming the other mode conflicts, with
/// the topic keeping what it held.
///
/// The rows differ in the kind of topic and in how it came to hold its mode (the default nobody
/// wrote, against a mode its owner wrote).
#[tokio::test]
async fn a_re_create_is_judged_against_the_mode_the_topic_is_run_under() {
    let sns = Sns::new();
    // (case, the mode the topic holds, whether its owner wrote it)
    let holdings: &[(&str, &str, bool)] = &[
        ("the default nobody wrote", PASS_THROUGH, false),
        ("the default its owner wrote", PASS_THROUGH, true),
        ("the other mode, written", ACTIVE, true),
    ];

    for (index, (case, holds, written)) in holdings.iter().enumerate() {
        for (kind, _, is_fifo) in SUBJECTS {
            let case = format!("{case} on {kind}");
            let stem = format!("re-created-{index:02}");
            let name = if *is_fifo {
                format!("{stem}.fifo")
            } else {
                stem
            };
            let arn = sns.topic(&name).await;
            if *written {
                let answer = sns
                    .call(
                        "SetTopicAttributes",
                        &[
                            ("TopicArn", &arn),
                            ("AttributeName", TRACING_CONFIG),
                            ("AttributeValue", holds),
                        ],
                    )
                    .await;
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: writing the mode expected 200, got {} / {}",
                    answer.status, answer.body
                );
            }

            // A re-create asking for the mode the topic is run under is the idempotent one:
            // the same ARN comes back.
            let again = sns
                .call("CreateTopic", &re_create_params(&name, *is_fifo, holds))
                .await;
            assert_eq!(
                again.status, 200,
                "case {case:?}: a re-create asking for the mode the topic holds expected 200, \
                 got {} / {}",
                again.status, again.body
            );
            assert_eq!(
                again.element("TopicArn").as_deref(),
                Some(arn.as_str()),
                "case {case:?}: the idempotent re-create must answer the same ARN, got {}",
                again.body
            );

            // …and one asking for the other mode asks for a topic this one is not.
            let other = if *holds == ACTIVE { PASS_THROUGH } else { ACTIVE };
            let conflicting = sns
                .call("CreateTopic", &re_create_params(&name, *is_fifo, other))
                .await;
            assert_eq!(
                conflicting.status, 400,
                "case {case:?}: a re-create asking for {other} expected 400, got {} / {}",
                conflicting.status, conflicting.body
            );
            assert_eq!(
                conflicting.code(),
                INVALID_PARAMETER,
                "case {case:?}: expected {INVALID_PARAMETER}, got {}",
                conflicting.body
            );
            assert_eq!(
                conflicting.element("Message").as_deref(),
                Some(TOPIC_ALREADY_EXISTS),
                "case {case:?}: unexpected sentence, got {}",
                conflicting.body
            );
            // The refused re-create left the topic as it was. The idempotent re-create above
            // asked for the mode the topic is run under and so WROTE it (a re-create applies
            // what it carries beyond the conflict check), which is why every row reports it
            // whether or not its owner had written one before.
            let held = reported_mode(&sns, &case, &arn).await;
            assert_eq!(
                held.as_deref(),
                Some(*holds),
                "case {case:?}: the refused re-create must leave the mode as it was, got \
                 {held:?}"
            );
        }
    }
}

/// The `CreateTopic` form parameters of a re-create of `name` asking for the tracing mode
/// `value`, carrying the kind the topic was created under.
fn re_create_params<'a>(name: &'a str, is_fifo: bool, value: &'a str) -> Vec<(&'a str, &'a str)> {
    let mut params: Vec<(&str, &str)> = vec![("Name", name)];
    if is_fifo {
        params.push(("Attributes.entry.1.key", "FifoTopic"));
        params.push(("Attributes.entry.1.value", "true"));
    }
    params.push(("Attributes.entry.2.key", TRACING_CONFIG));
    params.push(("Attributes.entry.2.value", value));
    params
}
