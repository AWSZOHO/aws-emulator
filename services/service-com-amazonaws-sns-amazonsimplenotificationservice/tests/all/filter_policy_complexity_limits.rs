// SPDX-License-Identifier: CC0-1.0

//! The COMPLEXITY limits a subscription filter policy is held to, driven end-to-end over
//! the awsQuery wire.
//!
//! The RULE asserted here: a stored `FilterPolicy` decides, for the life of the
//! subscription, which messages its endpoint receives, so a policy whose matching cost is
//! past one of the published complexity limits is refused at the WRITE — the modelled
//! `InvalidParameterException` (awsQuery code `InvalidParameter`, HTTP 400 —
//! `smithy_query(query="operation",operation="SetSubscriptionAttributes")`) — and the
//! policy the subscription holds is left standing. Three limits, each a factor of what
//! matching costs:
//!
//! * a pattern carries at most three wildcards;
//! * the policy scores at most 100 wildcard-complexity points, a property scoring the
//!   wildcards its patterns carry multiplied by how many patterns it lists;
//! * the policy comes to at most 150 value combinations, a property's conditions counting
//!   once per nesting level of the path that leads to them.
//!
//! The rows differ along what each rule generalises over: how many wildcards sit in one
//! pattern and where, how the patterns are spread over properties, whether a pattern is
//! negated or nested, how deep a property sits, and which side of each bound the policy
//! lands on.

use super::filter_policy_grammar_refusals::{set_policy, stored_policy};
use super::topics_subscriptions_publish::{Answer, Sns};
use super::validation_rules::subscribe_queue;

/// The status and awsQuery code SNS refuses a policy past a complexity limit with.
const REFUSAL_STATUS: u16 = 400;
const REFUSAL_CODE: &str = "InvalidParameter";

/// A queue a subscription of this suite delivers to.
const QUEUE: &str = "arn:aws:sqs:us-east-1:000000000000:complexity-queue";

/// The policy a subscription of this suite holds before each refused write, so a refusal is
/// seen to leave the stored policy standing.
const HELD: &str = r#"{"kind":["alert"]}"#;

/// The two sentences SNS states for the wildcard limits: the score of the whole policy, and
/// the wildcards of one pattern.
const COMPLEXITY_TOO_HIGH: &str = "Invalid parameter: Wildcard complexity too high";
const PATTERN_TOO_COMPLEX: &str = "Invalid parameter: Wildcard complexity too high: pattern \
                                   exceeds maximum allowed wildcards";

/// The sentence SNS states for a policy past the combination limit.
const TOO_COMPLEX: &str = "Invalid parameter: FilterPolicy: Filter policy is too complex";

/// A subscription of `topic` holding [`HELD`], with its ARN.
async fn given_subscription(sns: &Sns, topic: &str) -> String {
    let subscribed = subscribe_queue(sns, topic, QUEUE, &[]).await;
    let arn = subscribed
        .element("SubscriptionArn")
        .unwrap_or_else(|| panic!("no SubscriptionArn in {}", subscribed.body));
    assert_eq!(
        set_policy(sns, &arn, HELD).await.status,
        200,
        "the policy the refusals are judged against must be stored"
    );
    arn
}

/// Assert `answer` is the refusal SNS states for the condition, with its whole sentence.
fn assert_refused(case: &str, answer: &Answer, message: &str) {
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
    assert_eq!(
        answer.element("Message").as_deref(),
        Some(message),
        "case {case:?}: expected the service's own sentence, got {}",
        answer.body
    );
}

/// Write `policy` and assert the outcome the row asks for, with the stored policy read back
/// either way: what a refused write leaves is the policy that was there.
async fn assert_write(sns: &Sns, case: &str, subscription: &str, policy: &str, refusal: Option<&str>) {
    let answer = set_policy(sns, subscription, policy).await;
    match refusal {
        None => {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: a policy inside every limit must be stored, got {} / {}",
                answer.status, answer.body
            );
            assert_eq!(
                stored_policy(sns, subscription).await.as_deref(),
                Some(policy),
                "case {case:?}: an accepted policy must read back as it was written"
            );
            // Put the held policy back, so the next refused row is judged against it.
            assert_eq!(
                set_policy(sns, subscription, HELD).await.status,
                200,
                "case {case:?}: restoring the held policy must be served"
            );
        }
        Some(message) => {
            assert_refused(case, &answer, message);
            assert_eq!(
                stored_policy(sns, subscription).await.as_deref(),
                Some(HELD),
                "case {case:?}: a refused write must leave the stored policy as it was"
            );
        }
    }
}

/// A property whose conditions are `count` `wildcard` patterns, each carrying `wildcards`
/// wildcards.
fn wildcard_property(name: &str, count: usize, wildcards: usize) -> String {
    let patterns: Vec<String> = (0..count)
        .map(|at| {
            let runs: String = (0..wildcards).map(|run| format!("*{run}")).collect();
            format!(r#"{{"wildcard":"v{at}{runs}"}}"#)
        })
        .collect();
    format!(r#""{name}":[{}]"#, patterns.join(","))
}

/// A policy of the properties `properties`.
fn policy_of(properties: &[String]) -> String {
    format!("{{{}}}", properties.join(","))
}

/// RULE: a filter policy scores the wildcards its patterns carry multiplied by how many
/// patterns each property lists, summed over properties, and at most 100 points are stored.
#[tokio::test]
async fn wildcard_complexity_is_capped_at_the_published_points() {
    let sns = Sns::new();
    let topic = sns.topic("wildcard-complexity").await;
    let subscription = given_subscription(&sns, &topic).await;

    // (case, the properties the policy names, the refusal it answers)
    let rows: &[(&str, Vec<String>, Option<&str>)] = &[
        (
            "one single-wildcard pattern: one point",
            vec![wildcard_property("a", 1, 1)],
            None,
        ),
        (
            "ten single-wildcard patterns on one property: exactly 100 points",
            vec![wildcard_property("a", 10, 1)],
            None,
        ),
        (
            "eleven single-wildcard patterns on one property: 121 points",
            vec![wildcard_property("a", 11, 1)],
            Some(COMPLEXITY_TOO_HIGH),
        ),
        (
            "six and eight single-wildcard patterns over two properties: 36 + 64 points",
            vec![wildcard_property("a", 6, 1), wildcard_property("b", 8, 1)],
            None,
        ),
        (
            "seven and eight over two properties: 49 + 64 points",
            vec![wildcard_property("a", 7, 1), wildcard_property("b", 8, 1)],
            Some(COMPLEXITY_TOO_HIGH),
        ),
        (
            "ten points on one property beside one on another: 100 + 1 points",
            vec![wildcard_property("a", 10, 1), wildcard_property("b", 1, 1)],
            Some(COMPLEXITY_TOO_HIGH),
        ),
        (
            "five two-wildcard patterns: ten wildcards times five patterns",
            vec![wildcard_property("a", 5, 2)],
            None,
        ),
        (
            "eight two-wildcard patterns: sixteen wildcards times eight patterns",
            vec![wildcard_property("a", 8, 2)],
            Some(COMPLEXITY_TOO_HIGH),
        ),
        (
            "a property of many conditions that carry NO wildcard at all scores nothing",
            vec![format!(
                r#""a":[{}]"#,
                (0..40)
                    .map(|at| format!(r#""v-{at}""#))
                    .collect::<Vec<String>>()
                    .join(",")
            )],
            None,
        ),
        (
            "eleven NEGATED single-wildcard patterns score as the patterns they negate",
            vec![format!(
                r#""a":[{}]"#,
                (0..11)
                    .map(|at| format!(r#"{{"anything-but":{{"wildcard":"v{at}*"}}}}"#))
                    .collect::<Vec<String>>()
                    .join(",")
            )],
            Some(COMPLEXITY_TOO_HIGH),
        ),
        (
            "eleven patterns under a `$or` branch score as the branch's own property",
            vec![format!(
                r#""$or":[{{{}}},{{"b":["only"]}}]"#,
                wildcard_property("a", 11, 1)
            )],
            Some(COMPLEXITY_TOO_HIGH),
        ),
    ];

    for (case, properties, refusal) in rows {
        let policy = policy_of(properties);
        assert_write(&sns, case, &subscription, &policy, *refusal).await;
    }
}

/// RULE: one pattern carries at most three wildcards — the pattern limit, stated with the
/// clause that says which of the two wildcard limits was crossed — wherever that pattern
/// sits in the document.
#[tokio::test]
async fn a_pattern_carries_at_most_three_wildcards() {
    let sns = Sns::new();
    let topic = sns.topic("wildcard-count").await;
    let subscription = given_subscription(&sns, &topic).await;

    // (case, the one condition the policy's property lists, the refusal it answers)
    let rows: &[(&str, &str, Option<&str>)] = &[
        ("no wildcard at all", r#"{"wildcard":"img.png"}"#, None),
        ("one wildcard", r#"{"wildcard":"img-*.png"}"#, None),
        ("two wildcards", r#"{"wildcard":"img-*-v*.png"}"#, None),
        (
            "three wildcards, the most a pattern may carry",
            r#"{"wildcard":"img-*-v*.p*g"}"#,
            None,
        ),
        (
            "four wildcards",
            r#"{"wildcard":"img-*-v*.p*g*"}"#,
            Some(PATTERN_TOO_COMPLEX),
        ),
        (
            "a wildcard before every character of a short pattern",
            r#"{"wildcard":"*a*b*c*d"}"#,
            Some(PATTERN_TOO_COMPLEX),
        ),
        (
            "four wildcards in a NEGATED pattern",
            r#"{"anything-but":{"wildcard":"img-*-v*.p*g*"}}"#,
            Some(PATTERN_TOO_COMPLEX),
        ),
        (
            "three wildcards in a negated pattern",
            r#"{"anything-but":{"wildcard":"img-*-v*.p*g"}}"#,
            None,
        ),
    ];

    for (case, condition, refusal) in rows {
        let policy = format!(r#"{{"file":[{condition}]}}"#);
        assert_write(&sns, case, &subscription, &policy, *refusal).await;
    }
}

/// RULE: a policy comes to at most 150 value combinations, a property's conditions counting
/// once per nesting level of the path that leads to them — so nesting multiplies what the
/// same values come to.
#[tokio::test]
async fn value_combinations_are_capped_counting_nesting_levels() {
    let sns = Sns::new();
    let topic = sns.topic("combination-levels").await;
    let subscription = given_subscription(&sns, &topic).await;
    // A policy that matches a property INSIDE a property is only meaningful against the
    // message body, so the scope is written first and the nested rows are judged under it.
    assert_eq!(
        sns.call(
            "SetSubscriptionAttributes",
            &[
                ("SubscriptionArn", &subscription),
                ("AttributeName", "FilterPolicyScope"),
                ("AttributeValue", "MessageBody"),
            ],
        )
        .await
        .status,
        200,
        "the body scope must be stored before a nested policy is written"
    );

    /// A policy whose one leaf property holds `values` values, `levels` property names deep.
    fn nested(levels: usize, values: usize) -> String {
        let leaf: Vec<String> = (0..values).map(|at| format!(r#""v-{at}""#)).collect();
        let mut document = format!(r#""leaf":[{}]"#, leaf.join(","));
        for level in 1..levels {
            document = format!(r#""level-{level}":{{{document}}}"#);
        }
        format!("{{{document}}}")
    }

    // (case, the policy, the refusal it answers)
    let rows: &[(&str, String, Option<&str>)] = &[
        ("150 values at one level: exactly the cap", nested(1, 150), None),
        (
            "151 values at one level: one past the cap",
            nested(1, 151),
            Some(TOO_COMPLEX),
        ),
        (
            "75 values two levels deep: the same 150 combinations",
            nested(2, 75),
            None,
        ),
        (
            "76 values two levels deep: 152 combinations",
            nested(2, 76),
            Some(TOO_COMPLEX),
        ),
        (
            "50 values three levels deep: exactly the cap again",
            nested(3, 50),
            None,
        ),
        (
            "51 values three levels deep: 153 combinations",
            nested(3, 51),
            Some(TOO_COMPLEX),
        ),
        (
            "30 values five levels deep: the cap at the deepest level a policy nests to",
            nested(5, 30),
            None,
        ),
        (
            "31 values five levels deep: 155 combinations",
            nested(5, 31),
            Some(TOO_COMPLEX),
        ),
    ];

    for (case, policy, refusal) in rows {
        assert_write(&sns, case, &subscription, policy, *refusal).await;
    }
}
