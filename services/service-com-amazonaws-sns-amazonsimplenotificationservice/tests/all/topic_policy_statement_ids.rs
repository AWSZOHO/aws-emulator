// SPDX-License-Identifier: CC0-1.0

//! Every statement of a topic's access policy has to be identified by an ID of its OWN,
//! driven end to end over the awsQuery wire.
//!
//! The RULE asserted here: a policy statement is ADDRESSED by its `Sid` — it is the label
//! a grant gives the statement it appends and the one a revoke takes back out
//! (`AddPermissionInput$Label`, `RemovePermissionInput$Label`) — so a `Policy` document two
//! of whose statements carry one identity between them is refused `400 InvalidParameter`
//! (the modelled `InvalidParameterException`,
//! `smithy_query(query="operation",operation="SetTopicAttributes,CreateTopic")`) with the
//! service's own sentence for the condition, `Every policy statement must have a unique
//! ID`, and the topic keeps the policy it held. A statement stating NO `Sid` states the
//! same absent identity as every other statement stating none, so two of those collide as
//! surely as two sharing a spelled one, while a document whose statements are each
//! identified — a single statement with no `Sid` included — is stored and reads back.
//!
//! The rows differ along what the rule generalises over: how the identity is shared (both
//! statements absent, both spelled alike, a repeat separated by an identified statement,
//! three statements two of which collide), how many statements the document carries, and
//! which call carried the write (`SetTopicAttributes`, which names the attribute, and
//! `CreateTopic`, which carries it in an `Attributes` map and so frames the sentence by
//! that member).

use super::topics_subscriptions_publish::{attribute_map, Answer, Sns};

/// The status and awsQuery code SNS refuses a policy it would not store with.
const REFUSAL_STATUS: u16 = 400;
const REFUSAL_CODE: &str = "InvalidParameter";

/// The reason SNS states for a document whose statements are not each identified.
const REASON: &str = "Every policy statement must have a unique ID";

/// One statement of a document, as the rows below spell them: the `Sid` it carries (or
/// none) and the action it allows.
fn statement(sid: Option<&str>, action: &str, topic: &str) -> String {
    let labelled = sid.map_or_else(String::new, |sid| format!(r#""Sid":"{sid}","#));
    format!(
        r#"{{{labelled}"Effect":"Allow","Principal":{{"AWS":"*"}},"Action":"SNS:{action}",
        "Resource":"{topic}"}}"#
    )
}

/// A policy document carrying `statements`.
fn policy(statements: &[String]) -> String {
    format!(
        r#"{{"Version":"2008-10-17","Statement":[{}]}}"#,
        statements.join(",")
    )
}

/// The `Policy` the topic reports.
async fn stored_policy(sns: &Sns, topic: &str) -> String {
    let answer = sns.call("GetTopicAttributes", &[("TopicArn", topic)]).await;
    assert_eq!(
        answer.status, 200,
        "GetTopicAttributes expected 200, got {} / {}",
        answer.status, answer.body
    );
    attribute_map(&answer)
        .get("Policy")
        .cloned()
        .unwrap_or_default()
}

/// Write the `Policy` attribute by name.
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

/// RULE: a document two of whose statements share one identity is refused, naming the
/// condition and nothing of the document, and the topic keeps the policy it held.
#[tokio::test]
async fn a_policy_whose_statements_share_one_identity_is_refused() {
    let sns = Sns::new();
    let topic = sns.topic("statement-ids").await;
    // The policy the topic holds before each refused write: one identified statement, so
    // a refused write is seen to leave it standing.
    let held = policy(&[statement(Some("held"), "Publish", &topic)]);
    let stored = set_policy(&sns, &topic, &held).await;
    assert_eq!(
        stored.status, 200,
        "setup: the policy the refusals are judged against must be stored, got {} / {}",
        stored.status, stored.body
    );
    let kept = stored_policy(&sns, &topic).await;

    // (case, the statements the refused document carries)
    let rows: &[(&str, Vec<String>)] = &[
        (
            "two statements carrying no Sid",
            vec![
                statement(None, "Publish", &topic),
                statement(None, "Subscribe", &topic),
            ],
        ),
        (
            "two statements carrying the same Sid",
            vec![
                statement(Some("shared"), "Publish", &topic),
                statement(Some("shared"), "Subscribe", &topic),
            ],
        ),
        (
            "a repeated Sid with an identified statement between them",
            vec![
                statement(Some("repeat"), "Publish", &topic),
                statement(Some("between"), "Subscribe", &topic),
                statement(Some("repeat"), "GetTopicAttributes", &topic),
            ],
        ),
        (
            "three statements, two of which carry no Sid",
            vec![
                statement(Some("named"), "Publish", &topic),
                statement(None, "Subscribe", &topic),
                statement(None, "GetTopicAttributes", &topic),
            ],
        ),
    ];

    for (case, statements) in rows {
        let document = policy(statements);
        let answer = set_policy(&sns, &topic, &document).await;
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
        // Given the attribute BY NAME, the sentence SNS states stands with no member
        // frame: the name is the whole input.
        let expected = format!("Invalid parameter: {REASON}");
        assert_eq!(
            answer.element("Message").as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {}",
            answer.body
        );
        let after = stored_policy(&sns, &topic).await;
        assert_eq!(
            after, kept,
            "case {case:?}: the refused write must leave the stored policy as it was, got \
             {after:?}"
        );
    }
}

/// RULE: a document whose statements are EACH identified is stored and reads back — so the
/// refusals above are the shared identity's doing and not the statement count's.
#[tokio::test]
async fn a_policy_whose_statements_are_each_identified_is_stored() {
    let sns = Sns::new();
    let topic = sns.topic("statement-ids-accepted").await;

    // (case, the statements the document carries)
    let rows: &[(&str, Vec<String>)] = &[
        (
            "one statement carrying no Sid at all",
            vec![statement(None, "Publish", &topic)],
        ),
        (
            "one statement carrying a Sid",
            vec![statement(Some("only"), "Publish", &topic)],
        ),
        (
            "two statements carrying Sids of their own",
            vec![
                statement(Some("first"), "Publish", &topic),
                statement(Some("second"), "Subscribe", &topic),
            ],
        ),
        (
            "one unlabelled statement beside identified ones",
            vec![
                statement(None, "Publish", &topic),
                statement(Some("labelled"), "Subscribe", &topic),
                statement(Some("also-labelled"), "GetTopicAttributes", &topic),
            ],
        ),
    ];

    for (case, statements) in rows {
        let document = policy(statements);
        let answer = set_policy(&sns, &topic, &document).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected the write to be stored, got {} / {}",
            answer.status, answer.body
        );
        let held = stored_policy(&sns, &topic).await;
        let held: serde_json::Value = serde_json::from_str(&held).unwrap_or_else(|error| {
            panic!("case {case:?}: the stored policy must be JSON: {error}")
        });
        assert_eq!(
            held["Statement"].as_array().map(Vec::len),
            Some(statements.len()),
            "case {case:?}: the stored policy must carry every statement, got {held}"
        );
    }
}

/// RULE: the same document is refused with the same reason when it arrives in the
/// `Attributes` MAP of a create — framed by that member, which is the one a caller of
/// `CreateTopic` has to change — and no topic is created.
#[tokio::test]
async fn a_create_carrying_such_a_policy_is_refused_and_creates_nothing() {
    let sns = Sns::new();
    // A topic this emulator does create, so the ARN the refused create would have minted
    // is known without constructing an account id here.
    let minted = sns.topic("statement-ids-on-create-probe").await;
    let name = "statement-ids-on-create";
    let would_be = minted.replace("statement-ids-on-create-probe", name);
    let document = policy(&[
        statement(None, "Publish", &would_be),
        statement(None, "Subscribe", &would_be),
    ]);
    let answer = sns
        .call(
            "CreateTopic",
            &[
                ("Name", name),
                ("Attributes.entry.1.key", "Policy"),
                ("Attributes.entry.1.value", &document),
            ],
        )
        .await;
    assert_eq!(
        answer.status, REFUSAL_STATUS,
        "the create must be refused, got {} / {}",
        answer.status, answer.body
    );
    let expected = format!("Invalid parameter: Attributes Reason: {REASON}");
    assert_eq!(
        answer.element("Message").as_deref(),
        Some(expected.as_str()),
        "the create must state the reason under the member that carried it, got {}",
        answer.body
    );
    // And nothing was created: the topic the refused create named is not there.
    let read = sns
        .call("GetTopicAttributes", &[("TopicArn", &would_be)])
        .await;
    assert_eq!(
        read.status, 404,
        "the refused create must leave no topic behind, got {} / {}",
        read.status, read.body
    );
}
