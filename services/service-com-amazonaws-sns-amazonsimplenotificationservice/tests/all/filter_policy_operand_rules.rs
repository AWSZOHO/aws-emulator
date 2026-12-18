// SPDX-License-Identifier: CC0-1.0

//! The OPERANDS a filter policy's `anything-but` and `numeric` conditions may carry, driven
//! end-to-end over the awsQuery wire.
//!
//! The RULE asserted here: a condition whose operand states no match the service can make is
//! refused at the WRITE — the modelled `InvalidParameterException` (awsQuery code
//! `InvalidParameter`, HTTP 400 —
//! `smithy_query(query="operation",operation="SetSubscriptionAttributes,Subscribe")`) —
//! rather than stored to match nothing in silence, and the policy the subscription holds is
//! left standing (a refused `Subscribe` leaving no subscription at all). Two operand rules:
//!
//! * an `anything-but` list excludes values of ONE type, all of them numbers or all of them
//!   strings, so a list mixing the two — or naming no value at all, which states no type —
//!   states no exclusion;
//! * a `numeric` condition states one comparison, or a RANGE: a lower bound and the upper
//!   bound that closes it, in that order, with the lower bound below the upper one.
//!
//! Each sentence carries the reader's own position: the character just past the token it
//! stopped on, in the policy as the reader holds it.
//!
//! The rows differ along what each rule generalises over: the types a list mixes and in
//! which order, the list's length, which relations a range states and in which order, how
//! many pairs it holds, and which side of the ordering its bounds land on.

use super::filter_policy_grammar_refusals::{set_policy, stored_policy};
use super::topics_subscriptions_publish::{Answer, Sns};
use super::validation_rules::subscribe_queue;

/// The status and awsQuery code SNS refuses an operand it cannot read with.
const REFUSAL_STATUS: u16 = 400;
const REFUSAL_CODE: &str = "InvalidParameter";

/// A queue a subscription of this suite delivers to.
const QUEUE: &str = "arn:aws:sqs:us-east-1:000000000000:operand-queue";

/// The policy a subscription of this suite holds before each refused write.
const HELD: &str = r#"{"kind":["alert"]}"#;

/// The reason SNS states for an `anything-but` list that is not of one type.
const MIXED_TYPES: &str = "Inside anything but list, either all values are number or \
                           string, mixed type is not supported";

/// The reason SNS states for a range whose lower bound is not below its upper one.
const INVERTED_RANGE: &str = "Bottom must be less than top";

/// The reason SNS states for a relation it DOES compare with that cannot stand where the
/// list puts it.
const BAD_RANGE_OPERATOR: &str = "Bad numeric range operator";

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

/// The 1-based column just past `node` in `document`: the character the reader stands on
/// having read the whole of that token.
///
/// The LAST occurrence is the one taken, because the token the reader stopped on is the
/// last one it read — a document spelling the same token earlier carries it more than once.
fn column_just_past(document: &str, node: &str) -> usize {
    let at = document
        .rfind(node)
        .unwrap_or_else(|| panic!("{node:?} is not part of {document:?}"));
    at + node.len() + 1
}

/// The whole sentence a write of `document` is refused with when the reader stopped having
/// read the whole of `node`: the attribute frame of a write given the attribute BY NAME,
/// the reader's own reason, and the position in the policy it stopped at.
fn refusal(document: &str, reason: &str, node: &str) -> String {
    format!(
        "Invalid parameter: FilterPolicy: {reason}\n at [Source: (String)\"{document}\"; \
         line: 1, column: {}]",
        column_just_past(document, node)
    )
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
        "case {case:?}: expected the reader's own sentence, got {}",
        answer.body
    );
}

/// Write `policy`, assert the row's outcome, and read the stored policy back either way.
async fn assert_write(sns: &Sns, case: &str, subscription: &str, policy: &str, refused: Option<&str>) {
    let answer = set_policy(sns, subscription, policy).await;
    match refused {
        None => {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: an operand the service reads must be stored, got {} / {}",
                answer.status, answer.body
            );
            assert_eq!(
                stored_policy(sns, subscription).await.as_deref(),
                Some(policy),
                "case {case:?}: an accepted policy must read back as it was written"
            );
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

/// RULE: an `anything-but` list excludes values of one type; a list mixing types, or naming
/// no value at all, is refused on the whole list.
#[tokio::test]
async fn an_anything_but_list_excludes_values_of_one_type() {
    let sns = Sns::new();
    let topic = sns.topic("anything-but-operands").await;
    let subscription = given_subscription(&sns, &topic).await;

    // (case, the list the negation excludes, whether it states one type)
    let rows: &[(&str, &str, bool)] = &[
        ("a list of strings", r#"["gold","silver"]"#, true),
        ("a list of one string", r#"["gold"]"#, true),
        ("a list of numbers", "[100,200,300]", true),
        ("a list of one number", "[100]", true),
        ("a number before a string", r#"[100,"gold"]"#, false),
        ("a string before a number", r#"["gold",100]"#, false),
        (
            "one type for a long run and then the other",
            r#"["a","b","c","d",100]"#,
            false,
        ),
        ("a list of no values at all", "[]", false),
        ("a list of flags, which is neither type", "[true,false]", false),
        ("a string beside a flag", r#"["gold",true]"#, false),
        ("a list holding a null", r#"[100,null]"#, false),
    ];

    for (case, list, of_one_type) in rows {
        let policy = format!(r#"{{"tier":[{{"anything-but":{list}}}]}}"#);
        let expected = (!of_one_type).then(|| refusal(&policy, MIXED_TYPES, list));
        assert_write(&sns, case, &subscription, &policy, expected.as_deref()).await;
    }
}

/// One row of the numeric table: the case, the relation list, and — for a list the reader
/// refuses — the reason it states with the token it stopped on.
type NumericCase<'a> = (&'a str, &'a str, Option<(String, &'a str)>);

/// RULE: a `numeric` condition states one comparison or one ORDERED range — a lower bound
/// and the upper bound that closes it — so a relation that cannot stand where the list puts
/// it is refused on that operator, and a range holding no value is refused on the whole
/// list.
#[tokio::test]
async fn a_numeric_condition_states_one_comparison_or_one_ordered_range() {
    let sns = Sns::new();
    let topic = sns.topic("numeric-operands").await;
    let subscription = given_subscription(&sns, &topic).await;

    // (case, the relation list, the reason it is refused with and the token the reader
    // stopped on — the whole list for a range that holds no value, the operator itself for
    // a relation that cannot stand where the list puts it)
    let rows: &[NumericCase] = &[
        ("an equality", r#"["=",10]"#, None),
        ("a lower bound alone", r#"[">",10]"#, None),
        ("an inclusive lower bound alone", r#"[">=",10]"#, None),
        ("an upper bound alone", r#"["<",10]"#, None),
        ("an inclusive upper bound alone", r#"["<=",10]"#, None),
        ("a range the bounds order", r#"[">",1,"<",5]"#, None),
        ("a range of inclusive bounds", r#"[">=",1,"<=",5]"#, None),
        (
            "inclusive bounds meeting at the one value they admit",
            r#"[">=",1,"<=",1]"#,
            None,
        ),
        ("a range spanning zero", r#"[">",-5,"<",5]"#, None),
        (
            "a range whose bounds are inverted",
            r#"[">",10,"<",5]"#,
            Some((INVERTED_RANGE.to_string(), r#"[">",10,"<",5]"#)),
        ),
        (
            "a range whose bounds are inverted by a hair",
            r#"[">=",5.5,"<=",5.4]"#,
            Some((INVERTED_RANGE.to_string(), r#"[">=",5.5,"<=",5.4]"#)),
        ),
        (
            "exclusive bounds meeting, so the range admits no value",
            r#"[">",5,"<",5]"#,
            Some((INVERTED_RANGE.to_string(), r#"[">",5,"<",5]"#)),
        ),
        (
            "two lower bounds",
            r#"[">",1,">=",5]"#,
            Some((format!("{BAD_RANGE_OPERATOR}: >="), r#"">=""#)),
        ),
        (
            "two upper bounds",
            r#"["<",5,"<=",9]"#,
            Some((format!("{BAD_RANGE_OPERATOR}: <="), r#""<=""#)),
        ),
        (
            "an upper bound closing an equality",
            r#"["=",1,"<",9]"#,
            Some((format!("{BAD_RANGE_OPERATOR}: <"), r#""<""#)),
        ),
        (
            "a third pair past the two a range is made of",
            r#"[">",1,"<",9,"<",20]"#,
            Some((format!("{BAD_RANGE_OPERATOR}: <"), r#""<""#)),
        ),
    ];

    for (case, relations, refused) in rows {
        let policy = format!(r#"{{"weight":[{{"numeric":{relations}}}]}}"#);
        let expected = refused
            .as_ref()
            .map(|(reason, node)| refusal(&policy, reason, node));
        assert_write(&sns, case, &subscription, &policy, expected.as_deref()).await;
    }
}

/// RULE: the same operand rules hold on `Subscribe`, where the policy arrives in the
/// `Attributes` MAP: the reason is the reader's own, reported under the member a caller of
/// that operation can change, and the refused request creates NO subscription.
#[tokio::test]
async fn the_same_operand_rules_refuse_a_subscribe_and_create_nothing() {
    let sns = Sns::new();
    let topic = sns.topic("operand-subscribe").await;

    // (case, the policy the Subscribe carries, the reason, the token the reader stopped on)
    let rows: &[(&str, &str, &str, &str)] = &[
        (
            "a range whose bounds are inverted",
            r#"{"weight":[{"numeric":[">",10,"<",5]}]}"#,
            INVERTED_RANGE,
            r#"[">",10,"<",5]"#,
        ),
        (
            "an anything-but list of mixed types",
            r#"{"tier":[{"anything-but":[100,"gold"]}]}"#,
            MIXED_TYPES,
            r#"[100,"gold"]"#,
        ),
    ];

    for (case, policy, reason, node) in rows {
        let answer = subscribe_queue(&sns, &topic, QUEUE, &[("FilterPolicy", policy)]).await;
        let expected = format!(
            "Invalid parameter: Attributes Reason: FilterPolicy: {reason}\n at [Source: \
             (String)\"{policy}\"; line: 1, column: {}]",
            column_just_past(policy, node)
        );
        assert_refused(case, &answer, &expected);
        let listed = sns
            .call("ListSubscriptionsByTopic", &[("TopicArn", &topic)])
            .await;
        assert!(
            listed.elements("SubscriptionArn").is_empty(),
            "case {case:?}: a refused Subscribe must create no subscription, got {}",
            listed.body
        );
    }
}
