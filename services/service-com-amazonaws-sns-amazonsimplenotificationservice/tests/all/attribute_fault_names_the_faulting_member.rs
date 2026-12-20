// SPDX-License-Identifier: CC0-1.0

//! A refusal of an attribute's value names the ATTRIBUTE that is at fault, under the
//! request member that carried it — driven end to end over the awsQuery wire.
//!
//! The RULE asserted here: when a request member's value is outside the domain the service
//! documents for it, the `400 InvalidParameter` sentence names THAT member — the attribute
//! and its own reason — framed by the input member the value arrived in: a value carried in
//! an `Attributes` MAP is reported under `Attributes Reason: `, because that map is the
//! member a caller has to change, while a value given BY NAME needs no such frame. Two
//! consequences the rows below drive:
//!
//! * A member whose rule is derived from ANOTHER member's value is not judged while that
//!   value is itself unreadable: a `CreateTopic` whose `FifoTopic` is neither of the two
//!   words a flag takes is refused for that attribute rather than for the topic name the
//!   kind would have been checked against, and no topic is created
//!   (`smithy_query(query="operation",operation="CreateTopic")` — `Name` and `Attributes`
//!   are separate members, and the kind is read out of the map).
//! * A policy document that READS is faulted on the member it leaves out, naming that
//!   member, rather than on the value as a whole
//!   (`smithy_query(query="operation",operation="Subscribe,SetSubscriptionAttributes")`).
//!
//! The rows differ along what the rule generalises over: the value the flag was given, the
//! form of the topic name the create carried beside it, which attribute of a subscription
//! is at fault, and which of the two write paths carried the write.

use super::topics_subscriptions_publish::{attribute_map, Sns};
use super::validation_rules::subscribe_queue;

/// The status and awsQuery code every refusal below takes.
const REFUSAL_STATUS: u16 = 400;
const REFUSAL_CODE: &str = "InvalidParameter";

/// The attribute a topic's kind is asked for under.
const FIFO_TOPIC: &str = "FifoTopic";

/// The attribute a subscription's dead-letter queue is named under.
const REDRIVE_POLICY: &str = "RedrivePolicy";

/// The member of a redrive policy that names the dead-letter queue.
const DEAD_LETTER_TARGET_ARN: &str = "deadLetterTargetArn";

/// Create a topic whose `Attributes` map carries one entry.
async fn create_topic_with(sns: &Sns, name: &str, attribute: (&str, &str)) -> super::topics_subscriptions_publish::Answer {
    sns.call(
        "CreateTopic",
        &[
            ("Name", name),
            ("Attributes.entry.1.key", attribute.0),
            ("Attributes.entry.1.value", attribute.1),
        ],
    )
    .await
}

/// RULE: a `FifoTopic` that is neither of the two words a flag takes is refused by naming
/// THAT attribute, whatever the topic's name looks like, and no topic is created.
#[tokio::test]
async fn a_create_whose_kind_flag_is_no_flag_blames_the_attribute_and_creates_nothing() {
    let sns = Sns::new();
    // The values a flag does NOT take: a word of its own, the two digits a client might
    // send for one, a quoted literal, a word with punctuation, and the empty value — a
    // flag is no policy document, so an empty value removes nothing and names no word.
    let values = ["yes", "no", "1", "0", "\"true\"", "true.", "maybe", ""];
    // A FIFO topic's name ends in `.fifo` and a standard topic's does not, and the name
    // rule is judged against the KIND the flag names: neither form of the name is at
    // fault when the flag names no kind at all.
    let names: &[(&str, &str)] = &[
        ("a name carrying the FIFO suffix", "kind-flag-{index:02}.fifo"),
        ("a name carrying no suffix", "kind-flag-{index:02}"),
    ];

    for (index, value) in values.iter().enumerate() {
        for (name_case, pattern) in names {
            let name = pattern.replace("{index:02}", &format!("{index:02}"));
            let case = format!("{FIFO_TOPIC} of {value:?} with {name_case}");
            let answer = create_topic_with(&sns, &name, (FIFO_TOPIC, value)).await;
            assert_eq!(
                answer.status, REFUSAL_STATUS,
                "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {} / {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.code(),
                REFUSAL_CODE,
                "case {case:?}: expected the {REFUSAL_CODE} code, got {}",
                answer.body
            );
            // The create carried the attribute in its `Attributes` MAP, so the sentence
            // names that member, then the attribute, then the value it would not take.
            let expected = format!(
                "Invalid parameter: Attributes Reason: {FIFO_TOPIC}: Invalid value [{value}]. \
                 Must be true or false."
            );
            assert_eq!(
                answer.element("Message").as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {}",
                answer.body
            );
            // Nothing was created: the refused create left no topic to read.
            assert!(
                !sns.call("ListTopics", &[])
                    .await
                    .elements("TopicArn")
                    .iter()
                    .any(|arn| arn.ends_with(&format!(":{name}"))),
                "case {case:?}: the refused create must leave no topic behind"
            );
        }
    }
}

/// RULE, the other side of it: the two words a flag DOES take are accepted in any case, and
/// the topic they create is of the kind the flag named — so the refusals above are the
/// value's doing and not the attribute's.
#[tokio::test]
async fn the_words_a_kind_flag_takes_create_a_topic_of_that_kind() {
    let sns = Sns::new();
    // (case, the value, the suffix the name carries, whether the topic is a FIFO one)
    let rows: &[(&str, &str, &str, bool)] = &[
        ("the flag turned on", "true", ".fifo", true),
        ("the flag turned on in upper case", "TRUE", ".fifo", true),
        ("the flag turned on in mixed case", "True", ".fifo", true),
        ("the flag turned off", "false", "", false),
        ("the flag turned off in upper case", "FALSE", "", false),
    ];

    for (index, (case, value, suffix, is_fifo)) in rows.iter().enumerate() {
        let name = format!("kind-flag-taken-{index:02}{suffix}");
        let answer = create_topic_with(&sns, &name, (FIFO_TOPIC, value)).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected the create to be served, got {} / {}",
            answer.status, answer.body
        );
        let arn = answer
            .element("TopicArn")
            .unwrap_or_else(|| panic!("case {case:?}: no TopicArn in {}", answer.body));
        // The KIND the flag named is the kind the stored topic is, whichever case the
        // create spelled the word in.
        let stored = sns.state();
        let stored = stored.lock();
        let topic = stored
            .topics
            .get(&arn)
            .unwrap_or_else(|| panic!("case {case:?}: the topic must be stored"));
        assert_eq!(
            topic.is_fifo, *is_fifo,
            "case {case:?}: expected the topic's kind to be {is_fifo}, got {}",
            topic.is_fifo
        );
    }
}

/// RULE: a fault in a subscription attribute's value is reported under the member the value
/// arrived in — the `Attributes` map of `Subscribe`, or the attribute `SetSubscriptionAttributes`
/// was given by name — and a policy document that reads is faulted on the member it leaves
/// out. The subscription keeps the dead-letter queue it held.
#[tokio::test]
async fn a_subscription_attribute_fault_is_reported_under_the_member_it_arrived_in() {
    let sns = Sns::new();
    let topic = sns.topic("redrive-member-frame").await;
    let endpoint = "arn:aws:sqs:us-east-1:000000000000:redrive-member-frame";
    let held = r#"{"deadLetterTargetArn":"arn:aws:sqs:us-east-1:000000000000:held-dlq"}"#;
    let subscribed = subscribe_queue(&sns, &topic, endpoint, &[(REDRIVE_POLICY, held)]).await;
    assert_eq!(
        subscribed.status, 200,
        "setup: the subscription the refusals are judged against must exist, got {} / {}",
        subscribed.status, subscribed.body
    );
    let arn = subscribed
        .element("SubscriptionArn")
        .unwrap_or_else(|| panic!("setup: no SubscriptionArn in {}", subscribed.body));

    // (case, the document written, the reason the service states for it)
    let rows: &[(&str, String, String)] = &[
        (
            "a dead-letter target that is an SNS topic rather than a queue",
            format!(r#"{{"{DEAD_LETTER_TARGET_ARN}":"{topic}"}}"#),
            format!("{REDRIVE_POLICY}: {DEAD_LETTER_TARGET_ARN} must be a SQS queue"),
        ),
        (
            "a dead-letter target that names no AWS resource at all",
            format!(r#"{{"{DEAD_LETTER_TARGET_ARN}":"a-queue"}}"#),
            format!("{REDRIVE_POLICY}: {DEAD_LETTER_TARGET_ARN} must be a SQS queue"),
        ),
        (
            "a document stating no dead-letter target",
            "{}".to_string(),
            format!("{REDRIVE_POLICY}: Missing {DEAD_LETTER_TARGET_ARN} attribute"),
        ),
        (
            "a document stating another member only",
            r#"{"maxReceiveCount":"5"}"#.to_string(),
            format!("{REDRIVE_POLICY}: Missing {DEAD_LETTER_TARGET_ARN} attribute"),
        ),
    ];

    for (index, (case, document, reason)) in rows.iter().enumerate() {
        // Given the attribute BY NAME, the reason is the whole sentence after the opening
        // clause: the name is the whole input, so there is no member to name.
        let by_name = sns
            .call(
                "SetSubscriptionAttributes",
                &[
                    ("SubscriptionArn", &arn),
                    ("AttributeName", REDRIVE_POLICY),
                    ("AttributeValue", document),
                ],
            )
            .await;
        assert_eq!(
            by_name.status, REFUSAL_STATUS,
            "case {case:?}: SetSubscriptionAttributes expected HTTP {REFUSAL_STATUS}, got {} / {}",
            by_name.status, by_name.body
        );
        assert_eq!(
            by_name.code(),
            REFUSAL_CODE,
            "case {case:?}: expected the {REFUSAL_CODE} code, got {}",
            by_name.body
        );
        let expected = format!("Invalid parameter: {reason}");
        assert_eq!(
            by_name.element("Message").as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {}",
            by_name.body
        );

        // Carried in the `Attributes` MAP of a subscribe, the same reason is framed by that
        // member: it is the member a caller of `Subscribe` has to change.
        let through_the_map = subscribe_queue(
            &sns,
            &topic,
            &format!("arn:aws:sqs:us-east-1:000000000000:redrive-frame-{index:02}"),
            &[(REDRIVE_POLICY, document)],
        )
        .await;
        assert_eq!(
            through_the_map.status, REFUSAL_STATUS,
            "case {case:?}: Subscribe expected HTTP {REFUSAL_STATUS}, got {} / {}",
            through_the_map.status, through_the_map.body
        );
        let expected = format!("Invalid parameter: Attributes Reason: {reason}");
        assert_eq!(
            through_the_map.element("Message").as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {}",
            through_the_map.body
        );

        // Neither refusal disturbed the dead-letter queue the subscription holds.
        let reported = attribute_map(
            &sns.call("GetSubscriptionAttributes", &[("SubscriptionArn", &arn)])
                .await,
        );
        assert_eq!(
            reported.get(REDRIVE_POLICY).map(String::as_str),
            Some(held),
            "case {case:?}: the refused writes must leave the stored policy as it was, got \
             {reported:?}"
        );
    }
}
