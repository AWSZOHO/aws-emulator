// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a group-scoped WRITE states when the request carries a member value this
//! service can never accept AND names a group the account does not hold, over the awsQuery
//! wire.
//!
//! The RULE under test: the values a request carries are weighed against the rules that are
//! about the REQUEST — a value no account state could make valid, whatever the store holds —
//! BEFORE the Auto Scaling group another member names is resolved, so the call is refused
//! for the member whose value is illegal rather than for the group. A caller sent to a
//! provisioning path for a group they never asked about would create it and submit the same
//! unacceptable value again; the member's own sentence is what tells them which value to
//! correct.
//!
//! The table spans what the rule generalises over: the operation (both notification-
//! configuration writers' sibling, the hook writer, both scaling-process writers and both
//! metrics-collection writers), the member it refuses (an Amazon SNS topic ARN, an event
//! type, a lifecycle transition, a scaling-process name, a metric name and a metric
//! granularity), and the KIND of rule the value breaks (a form a cross-service reference has
//! to take, and a value set this service publishes a catalog of). Each row is driven twice —
//! against a group the account HOLDS and against one it does not — and the refusal must be
//! the same one both times, which is the rule stated as an invariant rather than as a
//! message.
//!
//! Each row carries two controls, so no row can pass by refusing everything or by refusing
//! nothing: the same request with every member LEGAL is served on the held group, and on the
//! absent group it is refused with a sentence that NAMES that group — the absent-group check
//! still runs, it just runs second.

use smithy_server_runtime::MultiServiceRouter;

use crate::delete_notification_configuration::{topic_arn, TEST_NOTIFICATION};
use crate::lifecycle_hooks::create_group;
use crate::support::{borrowed, new_engine, p, query, router_with, tag_value, xml_unescape};

/// The error code this service answers every problem with a request's arguments under.
const VALIDATION_ERROR: &str = "ValidationError";

/// The group the account HOLDS, and the name it holds no group under. Neither name appears
/// in any member value below, so an assertion on whether a refusal NAMES a group cannot be
/// satisfied by a member value echoed back.
const HELD_GROUP: &str = "member-order-held";
const ABSENT_GROUP: &str = "member-order-never-created";

/// A legal lifecycle transition, from the catalog `DescribeLifecycleHookTypes` publishes
/// (`smithy_query(query="doc", shape="PutLifecycleHookType", member="LifecycleTransition")`),
/// and one outside it.
const TRANSITION: &str = "autoscaling:EC2_INSTANCE_LAUNCHING";
const UNKNOWN_TRANSITION: &str = "autoscaling:EC2_INSTANCE_REBOOTING";

/// A legal group metric and granularity, from the catalog
/// `DescribeMetricCollectionTypes` publishes, and values outside each of them.
const METRIC: &str = "GroupMinSize";
const UNKNOWN_METRIC: &str = "GroupNoSuchSeries";
const GRANULARITY: &str = "1Minute";
const UNKNOWN_GRANULARITY: &str = "5Minute";

/// A legal scaling process, from the catalog `DescribeScalingProcessTypes` publishes, and
/// two values outside it.
const PROCESS: &str = "Launch";
const UNKNOWN_PROCESS: &str = "Launches";
const MISCASED_PROCESS: &str = "launch";

/// An event type outside the catalog `DescribeAutoScalingNotificationTypes` publishes.
const UNKNOWN_NOTIFICATION_TYPE: &str = "autoscaling:EC2_INSTANCE_REBOOT";

/// A `TopicARN` that is no ARN at all.
const MALFORMED_TOPIC: &str = "not-an-arn";

/// The whole message a request whose `TopicARN` names no Amazon SNS topic is refused with:
/// the fixed prefix and the value the request carried, written out here rather than taken
/// from the service's own builder.
fn invalid_topic_arn_message(value: &str) -> String {
    format!("Invalid TopicARN: {value}")
}

/// The whole message a request naming an event type outside this service's own catalog is
/// refused with: the value in double quotes and the fixed sentence naming the member class,
/// written out here for the same reason.
fn invalid_notification_type_message(value: &str) -> String {
    format!("\"{value}\" is not a valid Notification Type.")
}

/// One row: the operation, the members it carries beside `AutoScalingGroupName` with one
/// value the service can never accept, the same members with every value LEGAL, and the
/// whole refusal where this suite states it.
struct Row {
    case: &'static str,
    action: &'static str,
    illegal: Vec<(String, String)>,
    legal: Vec<(String, String)>,
    /// The whole message, for the rows whose sentence carries no catalog this service
    /// publishes; `None` where the sentence enumerates such a catalog, which the suite that
    /// owns that operation pins — this suite is about WHICH refusal is stated, not about the
    /// catalog inside it.
    expected: Option<String>,
}

/// The notification configuration a legal write of it carries.
fn legal_notification_members() -> Vec<(String, String)> {
    vec![
        p("TopicARN", topic_arn("member-order-topic")),
        p("NotificationTypes.member.1", TEST_NOTIFICATION),
    ]
}

/// Every row of the table.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a TopicARN that is no Amazon SNS topic ARN",
            action: "PutNotificationConfiguration",
            illegal: vec![
                p("TopicARN", MALFORMED_TOPIC),
                p("NotificationTypes.member.1", TEST_NOTIFICATION),
            ],
            legal: legal_notification_members(),
            expected: Some(invalid_topic_arn_message(MALFORMED_TOPIC)),
        },
        Row {
            case: "an event type outside the published catalog",
            action: "PutNotificationConfiguration",
            illegal: vec![
                p("TopicARN", topic_arn("member-order-topic")),
                p("NotificationTypes.member.1", UNKNOWN_NOTIFICATION_TYPE),
            ],
            legal: legal_notification_members(),
            expected: Some(invalid_notification_type_message(
                UNKNOWN_NOTIFICATION_TYPE,
            )),
        },
        Row {
            case: "a lifecycle transition outside the published catalog",
            action: "PutLifecycleHook",
            illegal: vec![
                p("LifecycleHookName", "member-order-hook"),
                p("LifecycleTransition", UNKNOWN_TRANSITION),
            ],
            legal: vec![
                p("LifecycleHookName", "member-order-hook"),
                p("LifecycleTransition", TRANSITION),
            ],
            expected: None,
        },
        Row {
            case: "a scaling process outside the published catalog",
            action: "SuspendProcesses",
            illegal: vec![p("ScalingProcesses.member.1", UNKNOWN_PROCESS)],
            legal: vec![p("ScalingProcesses.member.1", PROCESS)],
            expected: None,
        },
        Row {
            case: "a published scaling process spelled in another case",
            action: "ResumeProcesses",
            illegal: vec![p("ScalingProcesses.member.1", MISCASED_PROCESS)],
            legal: vec![p("ScalingProcesses.member.1", PROCESS)],
            expected: None,
        },
        Row {
            case: "a metric outside the published catalog",
            action: "EnableMetricsCollection",
            illegal: vec![
                p("Granularity", GRANULARITY),
                p("Metrics.member.1", UNKNOWN_METRIC),
            ],
            legal: vec![
                p("Granularity", GRANULARITY),
                p("Metrics.member.1", METRIC),
            ],
            expected: None,
        },
        Row {
            case: "a granularity the service does not aggregate at",
            action: "EnableMetricsCollection",
            illegal: vec![
                p("Granularity", UNKNOWN_GRANULARITY),
                p("Metrics.member.1", METRIC),
            ],
            legal: vec![
                p("Granularity", GRANULARITY),
                p("Metrics.member.1", METRIC),
            ],
            expected: None,
        },
        Row {
            case: "a metric outside the published catalog, on the call that stops collecting",
            action: "DisableMetricsCollection",
            illegal: vec![p("Metrics.member.1", UNKNOWN_METRIC)],
            legal: vec![p("Metrics.member.1", METRIC)],
            expected: None,
        },
    ]
}

/// Post one group-scoped call and answer its status, wire error code and unescaped message.
async fn answer(
    router: &MultiServiceRouter,
    action: &str,
    group: &str,
    members: &[(String, String)],
) -> (u16, String, String) {
    let mut params = vec![p("AutoScalingGroupName", group)];
    params.extend(members.iter().cloned());
    let (status, body) = query(router, action, &borrowed(&params)).await;
    (
        status,
        tag_value(&body, "Code"),
        xml_unescape(&tag_value(&body, "Message")),
    )
}

#[tokio::test]
async fn an_illegal_member_is_refused_before_the_group_is_resolved() {
    let router = router_with(new_engine());
    create_group(&router, HELD_GROUP).await;

    for row in rows() {
        let case = format!("{} with {}", row.action, row.case);

        // The group the account HOLDS: the member's own refusal, which is what makes the
        // answer below a statement about ORDER rather than about a check that never runs.
        let (status, code, held_message) =
            answer(&router, row.action, HELD_GROUP, &row.illegal).await;
        assert_eq!(
            (status, code.as_str()),
            (400, VALIDATION_ERROR),
            "case {case:?}: expected HTTP 400 {VALIDATION_ERROR:?} on the held group, got \
             {status} {code:?} with {held_message:?}"
        );
        if let Some(expected) = row.expected.as_deref() {
            assert_eq!(
                held_message, expected,
                "case {case:?}: expected the message {expected:?} on the held group, got \
                 {held_message:?}"
            );
        }
        assert!(
            !held_message.contains(HELD_GROUP),
            "case {case:?}: the member's refusal states the member, not the group, got \
             {held_message:?}"
        );

        // And the group it does NOT hold: the SAME refusal, because the member is weighed
        // first.
        let (status, code, absent_message) =
            answer(&router, row.action, ABSENT_GROUP, &row.illegal).await;
        assert_eq!(
            (status, code.as_str(), absent_message.as_str()),
            (400, VALIDATION_ERROR, held_message.as_str()),
            "case {case:?}: expected the member's own refusal {held_message:?} for the absent \
             group too, got {status} {code:?} with {absent_message:?}"
        );
        assert!(
            !absent_message.contains(ABSENT_GROUP),
            "case {case:?}: a request that was never legal must not report the group it named, \
             got {absent_message:?}"
        );

        // The controls: every member legal is SERVED on the held group, and on the absent
        // group is refused with a sentence that names that group.
        let (status, code, message) = answer(&router, row.action, HELD_GROUP, &row.legal).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the legal request must be served on the held group, got {status} \
             {code:?} with {message:?}"
        );
        let (status, code, message) = answer(&router, row.action, ABSENT_GROUP, &row.legal).await;
        assert_eq!(
            (status, code.as_str()),
            (400, VALIDATION_ERROR),
            "case {case:?}: the legal request must be refused for the absent group, got \
             {status} {code:?} with {message:?}"
        );
        assert!(
            message.contains(ABSENT_GROUP),
            "case {case:?}: the absent-group refusal names the group the request asked for, \
             got {message:?}"
        );
    }
}
