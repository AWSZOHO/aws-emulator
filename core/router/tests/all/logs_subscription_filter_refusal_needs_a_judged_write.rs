// SPDX-License-Identifier: CC0-1.0

//! An authorization answer follows WHETHER A DOCUMENT IN FORCE JUDGED THE WRITE.
//!
//! RULE: `PutSubscriptionFilter` probes the wiring it configures by test-delivering one record to
//! `destinationArn` under `roleArn`, and the refusal of a configuration that write is not allowed
//! for carries the destination service's own authorization answer — the session the write is made
//! as, the action that service authorizes it under, the destination resource and the rule that
//! withheld it — only where a document in force decided it. An IMPLICIT deny is such an answer: a
//! role whose documents in force mention the write nowhere grants it nothing, and the client is sent
//! to the grant. A role whose policy set is EMPTY states nothing for anything to judge, so the same
//! role, the same stream and the same request earn the class's own sentence about the stream to
//! check instead — before a document is attached, and again after it is taken away. A document that
//! grants the write itself serves the put.
//!
//! The steps differ along the one dimension the rule turns on, the policy set in force at the
//! probe: empty, then holding a customer-managed document that grants another action of the
//! destination's own service, then empty again because that document was detached, then holding one
//! that grants the write. Nothing else about the configuration moves between them — the stream is
//! created and waited for before the first put and the role, the group and the request are the same
//! each time — so what each answer followed can only be what was in force.
//!
//! This suite needs CloudWatch Logs, IAM and Kinesis on one engine (CloudWatch Logs reaches IAM and
//! the destination over the in-process callback), which is why it lives here rather than in the
//! CloudWatch Logs crate. Its harness and its wordings are
//! `logs_subscription_filter_test_delivery_authorization.rs`'s, so the suites of this rule cannot
//! drift apart. WHICH refusal each form of document earns is graded by
//! `logs_subscription_filter_refusal_separates_grant_from_stream.rs`, what the authorization
//! answer itself says by `logs_subscription_filter_refusal_names_the_withheld_write.rs`, and when
//! the stream's own state is answered about instead by
//! `logs_subscription_probe_stream_state_sentence.rs`; this suite grades that
//! attaching and detaching a document that grants the write nothing moves the answer from the
//! stream sentence to the authorization answer and back.

use serde_json::json;

use super::logs_subscription_filter_test_delivery_authorization::{
    error_code, identity_policy, no_identity_policy_allows, not_deliverable_stream_state,
    policy_arn, role_arn, stream_arn, trust, undeliverable, Emulator, INVALID_PARAMETER, PUT_RECORD,
};

/// The case every assertion below names: one configuration, read four times.
const CASE: &str = "one configuration, before a document is attached to its role, while it is in \
                    force, after it is detached, and once the write itself is granted";

/// The row's stream, role, managed policy and log group, all named from one suffix.
const NAME: &str = "attached-then-detached";

/// The filter the configuration names, and the pattern it carries.
const FILTER: &str = "to-stream";
const PATTERN: &str = "";

/// An action of the destination's own service OTHER than the write a delivery makes: a document
/// granting it is in force and still grants the write nothing. Source: the Kinesis model's own
/// operation name, published under that service's IAM namespace.
const KINESIS_DESCRIBE: &str = "kinesis:DescribeStream";

/// The kind of stream the refusal names. Source: `PutSubscriptionFilter$destinationArn` — "An
/// Amazon Kinesis data stream".
const KINESIS: &str = "Kinesis";

/// RULE: the authorization answer follows whether a document in force judged the write, so the
/// identical put earns the stream sentence with no document on the role, the default-deny answer
/// while one granting another action is in force, and the stream sentence again once it is detached
/// — and no refusal stores a filter.
#[tokio::test]
async fn the_authorization_answer_follows_whether_a_document_in_force_judged_the_write() {
    let aws = Emulator::new();
    let stream = format!("stream-{NAME}");
    let group = format!("/aws/emulator/{NAME}");

    // The destination exists and can take a record before any put is made, so nothing below can be
    // explained by the state of the stream.
    aws.kinesis_ok(
        CASE,
        "CreateStream",
        &json!({"StreamName": &stream, "ShardCount": 1}),
    )
    .await;
    let destination = aws.await_active_stream(CASE, &stream).await;
    assert_eq!(
        destination,
        stream_arn(&stream),
        "case {CASE:?}: the stream's own ARN is derived from its name, got {destination}"
    );

    aws.iam_ok(
        CASE,
        "CreateRole",
        &[
            ("RoleName", NAME.to_string()),
            ("AssumeRolePolicyDocument", trust()),
        ],
    )
    .await;
    aws.logs_ok(CASE, "CreateLogGroup", &json!({"logGroupName": &group}))
        .await;

    let put = json!({
        "logGroupName": &group,
        "filterName": FILTER,
        "filterPattern": PATTERN,
        "destinationArn": &destination,
        "roleArn": role_arn(NAME),
    });

    // The answer a write NOTHING judged earns: the role's policy set is empty, so no document was
    // ever evaluated against the write and the client is sent to the stream to check.
    let stream_state = not_deliverable_stream_state(KINESIS);
    // The answer the destination's own service gives a write a document in force grants nowhere.
    let nothing_allows = undeliverable(
        KINESIS,
        NAME,
        PUT_RECORD,
        &destination,
        &no_identity_policy_allows(PUT_RECORD),
    );
    refused_with(
        &aws,
        "before any document is attached",
        &put,
        &group,
        &stream_state,
    )
    .await;

    // A customer-managed document, granting another action of that service, is created and
    // attached: it is now in force on the role and grants the write nothing, so the write IS judged
    // and the answer is the destination service's own.
    aws.iam_ok(
        CASE,
        "CreatePolicy",
        &[
            ("PolicyName", NAME.to_string()),
            (
                "PolicyDocument",
                identity_policy(&[("Allow", KINESIS_DESCRIBE, destination.clone())]),
            ),
        ],
    )
    .await;
    aws.iam_ok(
        CASE,
        "AttachRolePolicy",
        &[
            ("RoleName", NAME.to_string()),
            ("PolicyArn", policy_arn(NAME)),
        ],
    )
    .await;
    refused_with(
        &aws,
        "while the attached document is in force",
        &put,
        &group,
        &nothing_allows,
    )
    .await;

    // Detaching it leaves the policy set empty again, so nothing judges the write any more and the
    // identical put earns the stream sentence once more.
    aws.iam_ok(
        CASE,
        "DetachRolePolicy",
        &[
            ("RoleName", NAME.to_string()),
            ("PolicyArn", policy_arn(NAME)),
        ],
    )
    .await;
    refused_with(
        &aws,
        "after the document is detached again",
        &put,
        &group,
        &stream_state,
    )
    .await;

    // The one change that does move the answer: a document granting the write itself. The
    // identical put is then served and the group reports the configuration it was handed.
    aws.iam_ok(
        CASE,
        "PutRolePolicy",
        &[
            ("RoleName", NAME.to_string()),
            ("PolicyName", "delivery".to_string()),
            (
                "PolicyDocument",
                identity_policy(&[("Allow", PUT_RECORD, destination.clone())]),
            ),
        ],
    )
    .await;
    let (status, body) = aws.logs("PutSubscriptionFilter", &put).await;
    assert_eq!(
        status, 200,
        "case {CASE:?} (once the write itself is granted): expected the put to be served, got \
         {status} {body}"
    );
    let held = aws.held_filters(CASE, &group).await;
    assert_eq!(
        (
            held.len(),
            held.first()
                .and_then(|filter| filter["destinationArn"].as_str()),
        ),
        (1, Some(destination.as_str())),
        "case {CASE:?}: the group holds the filter the served put configured, got {held:?}"
    );
}

/// Send `put` and require it to be refused 400 `InvalidParameterException` with exactly `expected`,
/// storing no filter on `group`. `step` names which reading of the one configuration this is.
async fn refused_with(
    aws: &Emulator,
    step: &str,
    put: &serde_json::Value,
    group: &str,
    expected: &str,
) {
    let (status, body) = aws.logs("PutSubscriptionFilter", put).await;
    assert_eq!(
        (
            status,
            error_code(&body).as_str(),
            body["message"].as_str().unwrap_or_default(),
        ),
        (400, INVALID_PARAMETER, expected),
        "case {CASE:?} ({step}): expected 400 {INVALID_PARAMETER} {expected:?}, got {status} {body}"
    );
    let held = aws.held_filters(CASE, group).await;
    assert!(
        held.is_empty(),
        "case {CASE:?} ({step}): a refused put stores no filter, got {held:?}"
    );
}
