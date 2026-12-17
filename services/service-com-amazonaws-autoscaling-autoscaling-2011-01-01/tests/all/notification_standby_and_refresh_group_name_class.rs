// SPDX-License-Identifier: CC0-1.0

//! WHICH `AutoScalingGroupName` the notification, standby, scheduled-action, policy and
//! instance-refresh paths of this service admit, over the awsQuery wire.
//!
//! RULE: the constraints a model declares for an input member are rules about the REQUEST, so a
//! value outside the character class its member declares is refused — HTTP 400
//! `ValidationError`, the one validation-error template naming that member and printing the
//! class without the anchor pair a whole-value expression wraps it in — BEFORE the operation
//! resolves any state, and a value the class ADMITS reaches the handler whatever characters it
//! is built from. The rule is the MEMBER's, not the operation's: every one of these inputs
//! targets `XmlStringMaxLen255`
//! (`smithy_query(query="operation",operation="DeleteNotificationConfiguration,DescribeTrafficSources,EnterStandby,ExitStandby,PutNotificationConfiguration,BatchDeleteScheduledAction,CancelInstanceRefresh,DeleteAutoScalingGroup,PutScalingPolicy,StartInstanceRefresh")`),
//! whose class is the printable range of XML with the planes above the Basic Multilingual Plane
//! written as the UTF-16 surrogate-pair range that encodes them.
//!
//! The suites beside this one drive the same rule through the attach, lifecycle-callback and
//! filter paths; these ten doors are the ones whose group-name member the recorded requests of
//! the notification, standby, scheduled-action, policy and refresh paths reach.
//!
//! The tables span what the rule generalises over: WHICH operation's member carried the value,
//! WHICH member of that operation carried it (the group name, the topic a notification names,
//! the policy a write names, and the traffic-source type a read narrows by), WHICH character
//! put the value outside the class and where in the value it sat, and whether the account holds
//! the group the refused name is spelled from at all. Each table carries its own control, so no
//! row passes because these doors refuse everything: a name built from the characters at the
//! class's own boundaries earns no clause at all, and the read among them serves it.

use smithy_server_runtime::MultiServiceRouter;

use crate::delete_notification_configuration::{topic_arn, TEST_NOTIFICATION};
use crate::lifecycle_hooks::create_group;
use crate::support::{
    borrowed, new_engine, p, pattern_error, query, router_with, tag_value, xml_unescape,
    XML_STRING_PATTERN,
};

/// The error code Amazon EC2 Auto Scaling answers a refusal of a request's arguments with.
/// Spelled out here rather than imported, so a wrong constant in the implementation cannot make
/// a row pass.
const VALIDATION_ERROR: &str = "ValidationError";

/// The member path a clause about the group name is stated at: the wire name of the member that
/// failed, which is the request member spelled lower-camel.
const GROUP_NAME_MEMBER: &str = "autoScalingGroupName";

/// The fixed text of the requirement a pattern clause states, with neither the member nor the
/// expression: what no answer to a value the class ADMITS may carry.
const PATTERN_REQUIREMENT: &str = "Member must satisfy regular expression pattern";

/// The group the refusal rows spell their names from, and the topic, policy and scheduled
/// action a request names beside it.
const GROUP: &str = "asg-refresh-name-class";
const TOPIC_LABEL: &str = "asg-refresh-name-class-topic";
const POLICY: &str = "scale-out";
const SCHEDULED_ACTION: &str = "at-midnight";

/// One door this suite drives: the operation, and the members it carries BESIDE the member under
/// test — every member its model declares required, so a refused request has exactly one
/// validation error to state.
struct Door {
    action: &'static str,
    extra: Vec<(String, String)>,
}

/// The ten operations whose `AutoScalingGroupName` the notification, standby, scheduled-action,
/// policy and instance-refresh paths carry.
fn doors() -> Vec<Door> {
    vec![
        Door {
            action: "DeleteNotificationConfiguration",
            extra: vec![p("TopicARN", topic_arn(TOPIC_LABEL))],
        },
        Door {
            action: "PutNotificationConfiguration",
            extra: vec![
                p("TopicARN", topic_arn(TOPIC_LABEL)),
                p("NotificationTypes.member.1", TEST_NOTIFICATION),
            ],
        },
        Door {
            action: "DescribeTrafficSources",
            extra: Vec::new(),
        },
        Door {
            action: "EnterStandby",
            extra: vec![p("ShouldDecrementDesiredCapacity", "true")],
        },
        Door {
            action: "ExitStandby",
            extra: Vec::new(),
        },
        Door {
            action: "BatchDeleteScheduledAction",
            extra: vec![p("ScheduledActionNames.member.1", SCHEDULED_ACTION)],
        },
        Door {
            action: "CancelInstanceRefresh",
            extra: Vec::new(),
        },
        Door {
            action: "StartInstanceRefresh",
            extra: Vec::new(),
        },
        Door {
            action: "PutScalingPolicy",
            extra: vec![p("PolicyName", POLICY)],
        },
        // Last of the list: the control table drives every door against one stored group, and
        // this is the one that takes the group away.
        Door {
            action: "DeleteAutoScalingGroup",
            extra: Vec::new(),
        },
    ]
}

/// The characters that put a value outside the class: three the class excludes from below its
/// first range, and one past the top of its second.
const OUTSIDE_THE_CLASS: [(&str, char); 4] = [
    ("a C0 control character", '\u{1}'),
    ("the bell character", '\u{7}'),
    ("a unit separator", '\u{1F}'),
    ("a noncharacter past the class's second range", '\u{FFFE}'),
];

/// One row of the table that varies the MEMBER rather than the operation: the operation, the
/// member path a clause about that member is stated at, the request parameter it arrives on, a
/// value for it the class admits, and the other members the request carries.
struct MemberRow {
    action: &'static str,
    member: &'static str,
    key: &'static str,
    legal: String,
    extra: Vec<(String, String)>,
}

/// Post one call and answer its status, wire error code and the message a client reads.
async fn answer(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String, String) {
    let (status, body) = query(router, action, &borrowed(params)).await;
    (
        status,
        tag_value(&body, "Code"),
        xml_unescape(&tag_value(&body, "Message")),
    )
}

/// RULE: a group name outside the member's character class is refused with the one
/// validation-error template naming that member and printing the class, whatever the account
/// holds — the state the rule says is irrelevant.
///
/// The rows span the ten doors, the kind of character that put the value outside the class,
/// where in the value it sat, and whether the account holds the group the names are spelled
/// from.
#[tokio::test]
async fn a_group_name_outside_the_modelled_class_is_refused_before_any_lookup() {
    let expected = pattern_error(GROUP_NAME_MEMBER, XML_STRING_PATTERN);
    for (account, holds_the_group) in [
        ("an account holding no group at all", false),
        (
            "an account holding the group the names are spelled from",
            true,
        ),
    ] {
        let router = router_with(new_engine());
        if holds_the_group {
            create_group(&router, GROUP).await;
        }
        for (what, character) in OUTSIDE_THE_CLASS {
            for (place, name) in [
                ("leading", format!("{character}{GROUP}")),
                ("inside", format!("asg{character}group")),
                ("trailing", format!("{GROUP}{character}")),
            ] {
                for door in doors() {
                    let case =
                        format!("{what} {place} in the name {} reads, on {account}", door.action);
                    let mut params = vec![p("AutoScalingGroupName", name.clone())];
                    params.extend(door.extra);
                    let (status, code, message) = answer(&router, door.action, &params).await;
                    assert_eq!(
                        (status, code.as_str(), message.as_str()),
                        (400, VALIDATION_ERROR, expected.as_str()),
                        "case {case:?}: expected a 400 {VALIDATION_ERROR} stating {expected:?}, \
                         got {status} {code:?} with {message:?}"
                    );
                }
            }
        }
    }
}

/// RULE: the rule is the MEMBER's, so another string member of these same requests is held to
/// the same class and its clause names THAT member — the group name travelling beside it being
/// one the class admits and a group the account holds.
///
/// The rows span the members these doors carry beside the group name: the topic both
/// notification writers name, the policy the policy writer names, and the traffic-source type
/// the read narrows by.
#[tokio::test]
async fn another_string_member_of_those_requests_is_held_to_the_same_class() {
    let router = router_with(new_engine());
    create_group(&router, GROUP).await;
    let topic = topic_arn(TOPIC_LABEL);

    let rows: Vec<MemberRow> = vec![
        MemberRow {
            action: "DeleteNotificationConfiguration",
            member: "topicARN",
            key: "TopicARN",
            legal: topic.clone(),
            extra: Vec::new(),
        },
        MemberRow {
            action: "PutNotificationConfiguration",
            member: "topicARN",
            key: "TopicARN",
            legal: topic.clone(),
            extra: vec![p("NotificationTypes.member.1", TEST_NOTIFICATION)],
        },
        MemberRow {
            action: "PutScalingPolicy",
            member: "policyName",
            key: "PolicyName",
            legal: POLICY.to_string(),
            extra: Vec::new(),
        },
        MemberRow {
            action: "DescribeTrafficSources",
            member: "trafficSourceType",
            key: "TrafficSourceType",
            // The traffic-source type the read documents for an Application Load Balancer
            // target group (`smithy_query(query="doc",shape="DescribeTrafficSourcesRequest",
            // member="TrafficSourceType")`).
            legal: "elbv2".to_string(),
            extra: Vec::new(),
        },
    ];
    for MemberRow {
        action,
        member,
        key,
        legal,
        extra,
    } in rows
    {
        for (what, character) in OUTSIDE_THE_CLASS {
            let case = format!("{what} in the {member} of {action}");
            let mut params = vec![p("AutoScalingGroupName", GROUP)];
            params.extend(extra.iter().cloned());
            // The member's own value: one the class admits with one character it excludes
            // appended, so the request's only validation error is this member's.
            params.push(p(key, format!("{legal}{character}")));
            let expected = pattern_error(member, XML_STRING_PATTERN);
            let (status, code, message) = answer(&router, action, &params).await;
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (400, VALIDATION_ERROR, expected.as_str()),
                "case {case:?}: expected a 400 {VALIDATION_ERROR} stating {expected:?}, got \
                 {status} {code:?} with {message:?}"
            );
        }
    }
}

/// RULE: the other side of it — a name the class ADMITS reaches the handler, so none of these
/// doors earns a pattern clause for it however exotic the characters are, and the read among
/// them reports the group it names.
///
/// The rows span the class's own boundaries: the lowest character it names, the three whitespace
/// characters it names one by one, the top of its first range, the bottom of its second, and a
/// character of a plane above the Basic Multilingual Plane — the one the class writes as the
/// surrogate-pair range.
#[tokio::test]
async fn a_name_the_modelled_class_admits_earns_no_clause_at_any_of_those_doors() {
    let refused = pattern_error(GROUP_NAME_MEMBER, XML_STRING_PATTERN);
    // (case, the name the group is created and then addressed under)
    let admitted: [(&str, &str); 6] = [
        ("plain text", "asg-refresh-plain"),
        ("the lowest character the class names", "asg refresh space"),
        ("the three whitespace characters it names", "asg\r\n\trefresh"),
        ("the top of the class's first range", "asg-refresh-\u{D7FF}"),
        ("the bottom of the class's second range", "asg-refresh-\u{E000}"),
        (
            "a character above the Basic Multilingual Plane",
            "asg-refresh-\u{1F600}",
        ),
    ];
    for (case, name) in admitted {
        let router = router_with(new_engine());
        create_group(&router, name).await;

        // The read among these doors reports the group the admitted name addresses, which is
        // what shows such a name reaches state rather than merely escaping the clause.
        let (status, body) = query(
            &router,
            "DescribeTrafficSources",
            &[("AutoScalingGroupName", name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?} ({name:?}): expected the read to serve the group the name addresses, \
             got {status} with {body:?}"
        );

        for door in doors() {
            let mut params = vec![p("AutoScalingGroupName", name)];
            params.extend(door.extra);
            let (status, code, message) = answer(&router, door.action, &params).await;
            assert_ne!(
                message, refused,
                "case {case:?} through {}: an admitted name must earn no clause about its class, \
                 got {status} {code:?} with {message:?}",
                door.action
            );
            assert!(
                !message.contains(PATTERN_REQUIREMENT),
                "case {case:?} through {}: an admitted name must earn no pattern requirement at \
                 all, got {status} {code:?} with {message:?}",
                door.action
            );
        }
    }
}
