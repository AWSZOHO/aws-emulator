// SPDX-License-Identifier: CC0-1.0

//! The SIZE a topic's access policy may be, and the PRINCIPALS one of its statements may
//! name, driven end-to-end over the awsQuery wire.
//!
//! The RULE asserted here: a topic access policy document larger than the published 30 KiB
//! ceiling, and a policy one of whose statements names more than the published 200 distinct
//! principals, are refused with the modelled `InvalidParameterException` (awsQuery code
//! `InvalidParameter`, HTTP 400 —
//! `smithy_query(query="operation",operation="SetTopicAttributes,CreateTopic")`) whichever
//! call carried the write, and the policy the topic already holds is left exactly as it was
//! — a refused `CreateTopic` leaving no topic at all. A statement grants to the principals
//! it NAMES, so repeated copies of one principal are the one principal: they collapse, both
//! for the cap and in the document the topic reads back.
//!
//! The rows differ along what the rule generalises over: which call carried the write (and
//! so which member frames the refusal), which side of each published bound the value lands
//! on, how the principals are spelled (one list, several principal kinds, repeats), and how
//! the document reaches the size it does.

use std::collections::HashMap;

use super::topics_subscriptions_publish::{attribute_map, Answer, Sns};

/// The status and awsQuery code SNS refuses a policy outside a published bound with.
const REFUSAL_STATUS: u16 = 400;
const REFUSAL_CODE: &str = "InvalidParameter";

/// The account every principal below belongs to — the one the emulator mints its ARNs
/// under.
const ACCOUNT: &str = "000000000000";

use service_com_amazonaws_sns_amazonsimplenotificationservice::state::topic_attributes::{
    MAX_POLICY_BYTES, MAX_PRINCIPALS_PER_STATEMENT,
};

/// The sentence SNS refuses an over-size policy with, under the member the write arrived
/// in: the `AttributeName`/`AttributeValue` pair of `SetTopicAttributes` takes the sentence
/// bare, and the `Attributes` MAP of `CreateTopic` is told which member to change.
const TOO_LARGE_NAMED: &str = "Invalid parameter: Policy is too large";
const TOO_LARGE_IN_THE_MAP: &str = "Invalid parameter: Attributes Reason: Policy is too large";

/// The sentence SNS refuses a statement naming too many principals with.
const TOO_MANY_PRINCIPALS: &str =
    "Invalid parameter: Policy statement with too many principals!";

/// Set the topic's `Policy` attribute.
async fn set_policy(sns: &Sns, topic: &str, document: &str) -> Answer {
    sns.call(
        "SetTopicAttributes",
        &[
            ("TopicArn", topic),
            ("AttributeName", "Policy"),
            ("AttributeValue", document),
        ],
    )
    .await
}

/// The attributes the topic reports.
async fn reported(sns: &Sns, topic: &str) -> HashMap<String, String> {
    attribute_map(&sns.call("GetTopicAttributes", &[("TopicArn", topic)]).await)
}

/// The `Policy` the topic reads back as.
async fn held_policy(sns: &Sns, topic: &str) -> String {
    reported(sns, topic)
        .await
        .get("Policy")
        .cloned()
        .unwrap_or_default()
}

/// A policy document of exactly `bytes` bytes: one `Allow` statement of this account, with
/// its `Sid` padded out to the length asked for.
///
/// The padding is in a member of the document rather than in extra statements, so the
/// document stays one statement naming one principal however large it is: the only bound it
/// crosses is the size one.
fn policy_of_bytes(arn: &str, bytes: usize) -> String {
    let document = |sid: &str| {
        format!(
            r#"{{"Version":"2008-10-17","Id":"size-policy","Statement":[{{"Sid":"{sid}","Effect":"Allow","Principal":{{"AWS":"{ACCOUNT}"}},"Action":"SNS:Publish","Resource":"{arn}"}}]}}"#
        )
    };
    let empty = document("");
    let padding = bytes.saturating_sub(empty.len());
    document(&"p".repeat(padding))
}

/// A policy document whose one statement names `principals` under the `AWS` principal kind,
/// each of them `spelled` by its index.
fn policy_naming(arn: &str, principals: usize, spelled: impl Fn(usize) -> String) -> String {
    let named: Vec<String> = (0..principals)
        .map(|at| format!(r#""{}""#, spelled(at)))
        .collect();
    format!(
        r#"{{"Version":"2008-10-17","Id":"principal-policy","Statement":[{{"Sid":"principals","Effect":"Allow","Principal":{{"AWS":[{}]}},"Action":"SNS:Publish","Resource":"{arn}"}}]}}"#,
        named.join(",")
    )
}

/// The same document naming ONE principal as the bare value a single principal is written
/// as: the form a statement whose repeated copies collapsed reads back in.
fn policy_naming_one(arn: &str, named: &str) -> String {
    format!(
        r#"{{"Version":"2008-10-17","Id":"principal-policy","Statement":[{{"Sid":"principals","Effect":"Allow","Principal":{{"AWS":"{named}"}},"Action":"SNS:Publish","Resource":"{arn}"}}]}}"#
    )
}

/// The ARN of a role a statement names as a principal: a principal whose text differs per
/// index, so a document can name as many DISTINCT ones as the rule is judged against.
fn principal(at: usize) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/delegate-{at}")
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

/// RULE: a topic access policy is held to the published 30 KiB ceiling — a document at the
/// ceiling is stored and one byte past it is refused — whichever call carried the write,
/// and a refused write leaves the policy the topic holds.
#[tokio::test]
async fn a_topic_policy_is_held_to_the_published_size_ceiling() {
    let sns = Sns::new();
    let arn = sns.topic("policy-size").await;
    let held = policy_of_bytes(&arn, 1_024);
    assert_eq!(
        set_policy(&sns, &arn, &held).await.status,
        200,
        "the policy the refusals are judged against must be stored"
    );

    // (case, the document's size in bytes, the refusal it answers)
    let rows: &[(&str, usize, Option<&str>)] = &[
        ("far inside the ceiling", 2_048, None),
        ("one byte under the ceiling", MAX_POLICY_BYTES - 1, None),
        ("exactly at the ceiling", MAX_POLICY_BYTES, None),
        (
            "one byte past the ceiling",
            MAX_POLICY_BYTES + 1,
            Some(TOO_LARGE_NAMED),
        ),
        (
            "a third again as large as the ceiling",
            MAX_POLICY_BYTES * 4 / 3,
            Some(TOO_LARGE_NAMED),
        ),
    ];

    let mut stored = held.clone();
    for (case, bytes, refusal) in rows {
        let document = policy_of_bytes(&arn, *bytes);
        assert_eq!(
            document.len(),
            *bytes,
            "case {case:?}: the document must be the size the row asks for"
        );
        let answer = set_policy(&sns, &arn, &document).await;
        match refusal {
            None => {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: a policy inside the ceiling must be stored, got {} / {}",
                    answer.status, answer.body
                );
                stored = document;
            }
            Some(message) => assert_refused(case, &answer, message),
        }
        assert_eq!(
            held_policy(&sns, &arn).await,
            stored,
            "case {case:?}: the topic must read back the last policy it accepted"
        );
    }
}

/// RULE: the same ceiling holds for a policy carried in a `CreateTopic` request's
/// `Attributes` map — reported under that member, since that is the member a caller of it
/// can change — and a refused create leaves NO topic behind.
#[tokio::test]
async fn a_create_carrying_an_over_size_policy_creates_nothing() {
    let sns = Sns::new();
    let arn = format!("arn:aws:sns:us-east-1:{ACCOUNT}:policy-size-create");

    // (case, the document's size in bytes, the refusal it answers)
    let rows: &[(&str, usize, Option<&str>)] = &[
        (
            "one byte past the ceiling",
            MAX_POLICY_BYTES + 1,
            Some(TOO_LARGE_IN_THE_MAP),
        ),
        (
            "twice the ceiling, well past it",
            MAX_POLICY_BYTES * 2,
            Some(TOO_LARGE_IN_THE_MAP),
        ),
        ("exactly at the ceiling", MAX_POLICY_BYTES, None),
    ];

    for (case, bytes, refusal) in rows {
        let document = policy_of_bytes(&arn, *bytes);
        let answer = sns
            .call(
                "CreateTopic",
                &[
                    ("Name", "policy-size-create"),
                    ("Attributes.entry.1.key", "Policy"),
                    ("Attributes.entry.1.value", &document),
                ],
            )
            .await;
        match refusal {
            Some(message) => {
                assert_refused(case, &answer, message);
                // Nothing was created, so the topic the create would have minted does not
                // answer a read of its attributes.
                let read = sns.call("GetTopicAttributes", &[("TopicArn", &arn)]).await;
                assert_eq!(
                    read.code(),
                    "NotFound",
                    "case {case:?}: a refused create must leave no topic, got {}",
                    read.body
                );
            }
            None => {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: a policy inside the ceiling must create the topic, got {} / {}",
                    answer.status, answer.body
                );
                assert_eq!(
                    held_policy(&sns, &arn).await,
                    document,
                    "case {case:?}: the created topic must hold the policy the create carried"
                );
            }
        }
    }
}

/// RULE: one statement names at most the published 200 DISTINCT principals; repeated copies
/// of one principal are the one principal, so they count once and the stored document names
/// it once.
#[tokio::test]
async fn a_statement_is_held_to_the_published_principal_cap() {
    let sns = Sns::new();
    let arn = sns.topic("policy-principals").await;
    let held = policy_naming(&arn, 1, principal);
    assert_eq!(
        set_policy(&sns, &arn, &held).await.status,
        200,
        "the policy the refusals are judged against must be stored"
    );

    // (case, how many principals the statement names, whether they are DISTINCT, refused)
    let rows: &[(&str, usize, bool, bool)] = &[
        ("one principal", 1, true, false),
        ("half the cap", MAX_PRINCIPALS_PER_STATEMENT / 2, true, false),
        (
            "one under the cap",
            MAX_PRINCIPALS_PER_STATEMENT - 1,
            true,
            false,
        ),
        ("exactly at the cap", MAX_PRINCIPALS_PER_STATEMENT, true, false),
        (
            "one past the cap",
            MAX_PRINCIPALS_PER_STATEMENT + 1,
            true,
            true,
        ),
        (
            "half again as many as the cap",
            MAX_PRINCIPALS_PER_STATEMENT * 3 / 2,
            true,
            true,
        ),
        (
            "one past the cap in copies of ONE principal, which collapse",
            MAX_PRINCIPALS_PER_STATEMENT + 1,
            false,
            false,
        ),
        (
            "twice the cap and one over, in copies of ONE principal",
            MAX_PRINCIPALS_PER_STATEMENT * 2 + 1,
            false,
            false,
        ),
    ];

    let mut stored = held.clone();
    for (case, principals, distinct, refused) in rows {
        let document = if *distinct {
            policy_naming(&arn, *principals, principal)
        } else {
            policy_naming(&arn, *principals, |_| principal(0))
        };
        let answer = set_policy(&sns, &arn, &document).await;
        if *refused {
            assert_refused(case, &answer, TOO_MANY_PRINCIPALS);
            assert_eq!(
                held_policy(&sns, &arn).await,
                stored,
                "case {case:?}: a refused write must leave the stored policy in place"
            );
            continue;
        }
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a statement inside the cap must be stored, got {} / {}",
            answer.status, answer.body
        );
        // What the topic KEEPS: the distinct principals the statement named, so copies of
        // one principal read back as that principal alone.
        stored = if *distinct {
            document
        } else {
            policy_naming_one(&arn, &principal(0))
        };
        assert_eq!(
            held_policy(&sns, &arn).await,
            stored,
            "case {case:?}: the topic must read back the principals the statement names, \
             each of them once"
        );
    }
}

/// RULE: the cap counts the principals of ONE statement, and counts them however the
/// statement spells them — across the principal KINDS it names, and over several
/// statements, each of which carries its own count.
#[tokio::test]
async fn the_principal_cap_is_counted_per_statement_across_the_kinds_it_names() {
    let sns = Sns::new();
    let arn = sns.topic("policy-principal-kinds").await;

    /// A document of one statement per entry of `statements`, each naming that entry's
    /// number of distinct principals, split over the `AWS` and `Service` principal kinds.
    fn document(arn: &str, statements: &[usize]) -> String {
        let rows: Vec<String> = statements
            .iter()
            .enumerate()
            .map(|(at, principals)| {
                let aws: Vec<String> = (0..principals / 2)
                    .map(|index| format!(r#""{}""#, principal(index)))
                    .collect();
                let services: Vec<String> = (principals / 2..*principals)
                    .map(|index| format!(r#""sns-{index}.amazonaws.com""#))
                    .collect();
                format!(
                    r#"{{"Sid":"statement-{at}","Effect":"Allow","Principal":{{"AWS":[{}],"Service":[{}]}},"Action":"SNS:Publish","Resource":"{arn}"}}"#,
                    aws.join(","),
                    services.join(",")
                )
            })
            .collect();
        format!(
            r#"{{"Version":"2008-10-17","Id":"kinds-policy","Statement":[{}]}}"#,
            rows.join(",")
        )
    }

    // (case, the principal count of each statement, whether the document is refused)
    let rows: &[(&str, &[usize], bool)] = &[
        (
            "one statement at the cap, split over two kinds",
            &[MAX_PRINCIPALS_PER_STATEMENT],
            false,
        ),
        (
            "one statement one past the cap, split over two kinds",
            &[MAX_PRINCIPALS_PER_STATEMENT + 1],
            true,
        ),
        (
            "two statements, each at the cap: the cap is each statement's own",
            &[MAX_PRINCIPALS_PER_STATEMENT, MAX_PRINCIPALS_PER_STATEMENT],
            false,
        ),
        (
            "two statements, the SECOND one past the cap",
            &[2, MAX_PRINCIPALS_PER_STATEMENT + 1],
            true,
        ),
    ];

    for (case, statements, refused) in rows {
        let policy = document(&arn, statements);
        let answer = set_policy(&sns, &arn, &policy).await;
        if *refused {
            assert_refused(case, &answer, TOO_MANY_PRINCIPALS);
        } else {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: every statement is inside the cap, so the document must be \
                 stored, got {} / {}",
                answer.status, answer.body
            );
        }
    }
}
