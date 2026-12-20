// SPDX-License-Identifier: CC0-1.0

//! A filter policy's `prefix` and `suffix` patterns are TEXT, and the reader states one
//! rule for both — driven end to end over the awsQuery wire.
//!
//! The RULE asserted here: an affix condition matches the start or the end of a value's
//! text ("the simple JSON object that lets your subscriber receive only a subset of
//! messages", `SubscribeInput$Attributes` doc), so its pattern is a string — or the
//! case-insensitive form of one — and a pattern that is neither is refused `400
//! InvalidParameter` (the modelled `InvalidParameterException`,
//! `smithy_query(query="operation",operation="Subscribe,SetSubscriptionAttributes")`) with
//! the rule the service states for the two affix match types TOGETHER,
//! `prefix/suffix match pattern must be a string`, followed by the reader's position in the
//! document — the reason names neither the property the condition sits under nor the
//! operand it rejected. The stored policy is left exactly as it was, and it keeps
//! filtering.
//!
//! The rows differ along what the rule generalises over: which affix match type carries the
//! pattern, the TYPE of the operand the reader stopped on (a number, a flag, a list, an
//! object, null), whether the condition stands on its own or inside the one operator the
//! grammar nests another in (`anything-but`), the property the condition sits under, and
//! the write path the document arrived through.

use super::filter_policy_grammar_refusals::{reader_sentence, set_policy, stored_policy};
use super::topics_subscriptions_publish::Sns;
use super::validation_rules::subscribe_queue;

/// The status and awsQuery code SNS refuses a filter policy it would not apply with.
const REFUSAL_STATUS: u16 = 400;
const REFUSAL_CODE: &str = "InvalidParameter";

/// The reason the reader states for an affix pattern that is not a string.
const REASON: &str = "prefix/suffix match pattern must be a string";

/// The policy a subscription of this suite holds before each refused write: a suffix
/// pattern that IS a string, so a refusal is seen to leave a working policy standing.
const HELD: &str = r#"{"kind":[{"suffix":"-alert"}]}"#;

/// The queue the control subscription of this suite delivers to.
const CONTROL_QUEUE: &str = "arn:aws:sqs:us-east-1:000000000000:affix-control";

/// The sentence the reader states for an affix fault decided on the node written `node` in
/// `document`.
///
/// The position it reports is just past as much of the node as the reader had READ: a
/// string, a list or an object is read as far as its opening character — which is what the
/// shared helper spells ([`reader_sentence`]) — and every other value is a single token, so
/// reading it at all reads the whole of it.
fn affix_sentence(document: &str, node: &str) -> String {
    if node.starts_with(['"', '{', '[']) {
        return reader_sentence(document, REASON, node);
    }
    let at = document
        .find(node)
        .unwrap_or_else(|| panic!("{node:?} is not part of {document:?}"));
    format!(
        "{REASON}\n at [Source: (String)\"{document}\"; line: 1, column: {}]",
        at + node.len() + 1
    )
}

/// RULE: an affix pattern that is not a string is refused with the affix rule and the
/// reader's own position, on either write path, and the stored policy stands.
#[tokio::test]
async fn an_affix_pattern_that_is_not_a_string_states_the_affix_rule() {
    let sns = Sns::new();
    let topic = sns.topic("affix-pattern").await;
    let subscribed =
        subscribe_queue(&sns, &topic, CONTROL_QUEUE, &[("FilterPolicy", HELD)]).await;
    assert_eq!(
        subscribed.status, 200,
        "setup: the control subscription must exist, got {} / {}",
        subscribed.status, subscribed.body
    );
    let control = subscribed
        .element("SubscriptionArn")
        .unwrap_or_else(|| panic!("setup: no SubscriptionArn in {}", subscribed.body));

    // (case, the document, the node the reader stopped on)
    let rows: &[(&str, &str, &str)] = &[
        (
            "a negated suffix whose operand is a number",
            r#"{"code":[{"anything-but":{"suffix":7}}]}"#,
            "7",
        ),
        (
            "a suffix whose operand is a number",
            r#"{"code":[{"suffix":7}]}"#,
            "7",
        ),
        (
            "a prefix whose operand is a number",
            r#"{"code":[{"prefix":7}]}"#,
            "7",
        ),
        (
            "a suffix whose operand is a flag",
            r#"{"code":[{"suffix":true}]}"#,
            "true",
        ),
        (
            "a prefix whose operand is null",
            r#"{"code":[{"prefix":null}]}"#,
            "null",
        ),
        (
            "a suffix whose operand is a list of strings",
            r#"{"code":[{"suffix":["a","b"]}]}"#,
            r#"["a","b"]"#,
        ),
        (
            "a prefix whose operand is an object naming another match type",
            r#"{"code":[{"prefix":{"wildcard":"a*"}}]}"#,
            r#"{"wildcard":"a*"}"#,
        ),
        (
            "a suffix under another property name",
            r#"{"origin":[{"suffix":0}]}"#,
            "0",
        ),
        (
            "a suffix inside a nested policy",
            r#"{"detail":{"code":[{"suffix":1}]}}"#,
            "1",
        ),
        (
            "a prefix inside one branch of the $or relationship",
            r#"{"$or":[{"kind":["alert"]},{"code":[{"prefix":2}]}]}"#,
            "2",
        ),
    ];

    for (index, (case, policy, node)) in rows.iter().enumerate() {
        let reason = affix_sentence(policy, node);

        // Given the attribute BY NAME, the reason is the whole sentence after the opening
        // clause: the name is the whole input, so there is no member to name.
        let by_name = set_policy(&sns, &control, policy).await;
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
        let expected = format!("Invalid parameter: FilterPolicy: {reason}");
        assert_eq!(
            by_name.element("Message").as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {}",
            by_name.body
        );
        let held = stored_policy(&sns, &control).await;
        assert_eq!(
            held.as_deref(),
            Some(HELD),
            "case {case:?}: a refused write must leave the stored policy as it was, got \
             {held:?}"
        );

        // Carried in the `Attributes` MAP, the same reason is framed by that member.
        let through_the_map = subscribe_queue(
            &sns,
            &topic,
            &format!("arn:aws:sqs:us-east-1:000000000000:affix-queue-{index:02}"),
            &[("FilterPolicy", policy)],
        )
        .await;
        assert_eq!(
            through_the_map.status, REFUSAL_STATUS,
            "case {case:?}: Subscribe expected HTTP {REFUSAL_STATUS}, got {} / {}",
            through_the_map.status, through_the_map.body
        );
        let expected = format!("Invalid parameter: Attributes Reason: FilterPolicy: {reason}");
        assert_eq!(
            through_the_map.element("Message").as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {}",
            through_the_map.body
        );
    }
}

/// RULE, the other side of it: the patterns an affix DOES take — a string, and the
/// case-insensitive form of one — are stored and read back, so the refusals above are the
/// operand's type and not the match type.
#[tokio::test]
async fn the_patterns_an_affix_takes_are_stored() {
    let sns = Sns::new();
    let topic = sns.topic("affix-pattern-taken").await;
    let subscribed = subscribe_queue(
        &sns,
        &topic,
        "arn:aws:sqs:us-east-1:000000000000:affix-taken",
        &[],
    )
    .await;
    assert_eq!(
        subscribed.status, 200,
        "setup: the subscription must exist, got {} / {}",
        subscribed.status, subscribed.body
    );
    let arn = subscribed
        .element("SubscriptionArn")
        .unwrap_or_else(|| panic!("setup: no SubscriptionArn in {}", subscribed.body));

    // (case, the document)
    let rows: &[(&str, &str)] = &[
        ("a suffix pattern", r#"{"code":[{"suffix":"-alert"}]}"#),
        ("a prefix pattern", r#"{"code":[{"prefix":"alert-"}]}"#),
        (
            "a case-insensitive suffix pattern",
            r#"{"code":[{"suffix":{"equals-ignore-case":"-ALERT"}}]}"#,
        ),
        (
            "a negated prefix pattern",
            r#"{"code":[{"anything-but":{"prefix":"alert-"}}]}"#,
        ),
    ];

    for (case, policy) in rows {
        let answer = set_policy(&sns, &arn, policy).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected the write to be stored, got {} / {}",
            answer.status, answer.body
        );
        let held = stored_policy(&sns, &arn).await;
        assert_eq!(
            held.as_deref(),
            Some(*policy),
            "case {case:?}: the accepted policy must read back as it was written, got {held:?}"
        );
    }
}
