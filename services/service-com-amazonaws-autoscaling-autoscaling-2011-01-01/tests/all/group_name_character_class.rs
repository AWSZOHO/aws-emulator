// SPDX-License-Identifier: CC0-1.0

//! WHICH `AutoScalingGroupName` this service admits, over the awsQuery wire.
//!
//! RULE: the constraints the model declares for a member are the WHOLE admission rule for its
//! value, and they are applied to the REQUEST — so every value the member's `@length` and
//! `@pattern` admit is accepted (and, on a create, names a group the account then addresses
//! under that exact name), and every value they exclude is refused with HTTP 400
//! `ValidationError` and the one validation-error template, before any state is resolved.
//! Nothing narrower is applied: `AutoScalingGroupName` targets `XmlStringMaxLen255`
//! (`@length(1..255)` over the printable range of XML), which admits the space, the tab, the
//! carriage return, the line feed, punctuation, letters outside ASCII and the planes above the
//! Basic Multilingual Plane — all of which the service accepts on a create and reports back.
//!
//! The tables span what the rule generalises over: WHICH character of the class the value is
//! built from and where in the value it sits, WHICH operation's group-name member carries it,
//! and — for a refusal — whether the account holds the group the refused name is spelled from
//! at all.

use crate::support::{
    borrowed, group_exists, new_engine, p, pattern_error, query, router_with, tag_value,
    tag_values, xml_unescape, XML_STRING_PATTERN,
};

/// The error code Amazon EC2 Auto Scaling answers a refusal of a request's arguments with.
/// Spelled out here rather than imported, so a wrong constant in the implementation cannot
/// make a row pass.
const VALIDATION_ERROR: &str = "ValidationError";

/// The member path a clause about the group name is stated at, lower-camel as the wire names
/// the member that failed.
const GROUP_NAME_MEMBER: &str = "autoScalingGroupName";

/// The longest a group name may be, from the member's own modelled bound
/// (`smithy_query(query="operation",operation="CreateAutoScalingGroup")` ->
/// `AutoScalingGroupName` target `XmlStringMaxLen255`, `@length(min:1,max:255)`).
const LONGEST_GROUP_NAME: usize = 255;

/// The group the refusal rows spell their names from, and the hook, policy, action and
/// instance a request names beside it.
const GROUP: &str = "asg-name-class";
const HOOK: &str = "launch-wait";
const POLICY: &str = "scale-out";
const SCHEDULED_ACTION: &str = "at-midnight";
const INSTANCE: &str = "i-0123456789abcdef0";
const LOAD_BALANCER: &str = "web-elb";

/// The launch template of this harness every create launches from.
const LAUNCH_TEMPLATE: (&str, &str) = ("LaunchTemplate.LaunchTemplateName", "lt-1");

/// The members one operation carries BESIDE the group name: every member its model declares
/// required, so a refused request has exactly one validation error to state — the group name's.
///
/// The ten operations are the ones whose group-name member a recorded request reaches on this
/// service's write and read paths; the rule is the member's, so each of them states the same
/// clause.
fn doors() -> Vec<(&'static str, Vec<(String, String)>)> {
    vec![
        (
            "AttachLoadBalancers",
            vec![p("LoadBalancerNames.member.1", LOAD_BALANCER)],
        ),
        ("AttachInstances", vec![p("InstanceIds.member.1", INSTANCE)]),
        (
            "BatchPutScheduledUpdateGroupAction",
            vec![p(
                "ScheduledUpdateGroupActions.member.1.ScheduledActionName",
                SCHEDULED_ACTION,
            )],
        ),
        (
            "DeleteLifecycleHook",
            vec![p("LifecycleHookName", HOOK)],
        ),
        ("DeletePolicy", vec![p("PolicyName", POLICY)]),
        (
            "DeleteScheduledAction",
            vec![p("ScheduledActionName", SCHEDULED_ACTION)],
        ),
        ("DeleteWarmPool", Vec::new()),
        ("DescribeScheduledActions", Vec::new()),
        ("PutLifecycleHook", vec![p("LifecycleHookName", HOOK)]),
        (
            "SetInstanceProtection",
            vec![
                p("InstanceIds.member.1", INSTANCE),
                p("ProtectedFromScaleIn", "true"),
            ],
        ),
    ]
}

/// The request parameters a create of the group `name` carries.
fn create_params(name: &str) -> Vec<(String, String)> {
    vec![
        p("AutoScalingGroupName", name),
        p(LAUNCH_TEMPLATE.0, LAUNCH_TEMPLATE.1),
        p("MinSize", "0"),
        p("MaxSize", "1"),
        p("DesiredCapacity", "0"),
        p("AvailabilityZones.member.1", "us-west-2a"),
    ]
}

/// RULE: every value the member's modelled character class and bound admit names a group a
/// create STORES, and the account addresses the group under that exact name afterwards.
///
/// The rows span the class the model declares: its first character, the three control
/// characters it names one by one, punctuation, a letter outside ASCII, the last character of
/// its first range and the first of its second, a character of a plane above the Basic
/// Multilingual Plane (which the class writes as the UTF-16 surrogate-pair range), and both
/// ends of the member's own length bound.
#[tokio::test]
async fn every_name_the_modelled_class_admits_is_stored_and_addressable() {
    let router = router_with(new_engine());
    // (case, the name the create states)
    let rows: Vec<(&str, String)> = vec![
        ("letters, digits and separators", "asg-plain.1_a".to_string()),
        (
            "an embedded space, the first character of the class",
            "asg two words".to_string(),
        ),
        ("a trailing tab, which the class names", "asg-tab\t".to_string()),
        (
            "an embedded carriage return, which the class names",
            "asg\rreturn".to_string(),
        ),
        (
            "an embedded line feed, which the class names",
            "asg\nfeed".to_string(),
        ),
        // The colon is in the class, and the one documented sentence that singles it out is
        // the same sentence that also confines the name to ASCII 33..126 — which the recorded
        // create contradicts by accepting a space and a control character. One rule is applied
        // here, the member's own, so the colon is admitted with the rest of the class rather
        // than carved out of it by half of a sentence the service does not apply.
        (
            "punctuation inside the class, the colon included",
            "asg:1;2,3#4/5".to_string(),
        ),
        ("a letter outside ASCII", "asg-\u{e9}".to_string()),
        (
            "the last character of the class's first range",
            format!("asg-{}", '\u{d7ff}'),
        ),
        (
            "the first character of the class's second range",
            format!("asg-{}", '\u{e000}'),
        ),
        (
            "a character of a plane above the Basic Multilingual Plane",
            format!("asg-{}", '\u{1f600}'),
        ),
        ("the shortest the member's bound admits", "a".to_string()),
        (
            "the longest the member's bound admits",
            "g".repeat(LONGEST_GROUP_NAME),
        ),
    ];
    for (case, name) in rows {
        let params = create_params(&name);
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "case {case:?} ({name:?}): expected the create accepted with 200, got {status} with \
             {body:?}"
        );
        assert!(
            group_exists(&router, &name).await,
            "case {case:?} ({name:?}): expected the account to address the group under that \
             exact name"
        );
    }
}

/// RULE: a value outside the member's character class is refused before any state is resolved,
/// with the one validation-error template naming the member and printing the class without its
/// anchor pair — and stating no value, which the answer's own document could not carry.
///
/// The rows span the kind of character that put the value outside the class, where in the value
/// it sat, which operation's group-name member carried it, and whether the account holds the
/// group whose name the row spells — the state the rule says is irrelevant.
#[tokio::test]
async fn a_name_outside_the_modelled_class_is_refused_before_any_lookup() {
    let expected = pattern_error(GROUP_NAME_MEMBER, XML_STRING_PATTERN);
    // (case, the character outside the class)
    let outside: [(&str, char); 3] = [
        ("a C0 control character", '\u{1}'),
        ("the bell character", '\u{7}'),
        ("a noncharacter past the class's second range", '\u{fffe}'),
    ];
    // (case, whether the account holds the group the names are spelled from)
    for (account, holds_the_group) in [
        ("an account holding no group at all", false),
        ("an account holding the group the names are spelled from", true),
    ] {
        let router = router_with(new_engine());
        if holds_the_group {
            let params = create_params(GROUP);
            let (status, body) =
                query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
            assert_eq!(
                status, 200,
                "creating {GROUP:?} must succeed, got {status} with {body:?}"
            );
        }
        for (what, character) in outside {
            for (place, name) in [
                ("leading", format!("{character}{GROUP}")),
                ("inside", format!("asg{character}group")),
                ("trailing", format!("{GROUP}{character}")),
            ] {
                for (action, members) in doors() {
                    let case = format!("{what} {place} in the name {action} reads, on {account}");
                    let mut params = members;
                    params.push(p("AutoScalingGroupName", name.clone()));
                    let (status, body) = query(&router, action, &borrowed(&params)).await;
                    let message = xml_unescape(&tag_value(&body, "Message"));
                    assert_eq!(
                        (status, tag_value(&body, "Code").as_str(), message.as_str()),
                        (400, VALIDATION_ERROR, expected.as_str()),
                        "case {case:?}: expected a 400 {VALIDATION_ERROR} stating {expected:?}, \
                         got {status} with {message:?}"
                    );
                }
            }
        }
    }
}

/// RULE: the member's own BOUND is the other half of that admission rule — one character past
/// the longest it admits is refused with a clause naming the same member and that bound, and
/// no group is stored under it.
///
/// The rows differ in how far past the bound the value reaches, so the refusal is not keyed to
/// one width.
#[tokio::test]
async fn a_name_past_the_modelled_bound_is_refused_and_stores_nothing() {
    let router = router_with(new_engine());
    // (case, the name's length)
    for (case, length) in [
        ("one character past the bound", LONGEST_GROUP_NAME + 1),
        ("far past the bound", LONGEST_GROUP_NAME * 2),
    ] {
        let name = "g".repeat(length);
        let params = create_params(&name);
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
        let message = xml_unescape(&tag_value(&body, "Message"));
        assert_eq!(
            (status, tag_value(&body, "Code").as_str()),
            (400, VALIDATION_ERROR),
            "case {case:?} ({length} characters): expected a 400 {VALIDATION_ERROR}, got {status} \
             with {message:?}"
        );
        assert!(
            message.contains(GROUP_NAME_MEMBER)
                && message.contains(&format!(
                    "length less than or equal to {LONGEST_GROUP_NAME}"
                )),
            "case {case:?}: expected the clause to name {GROUP_NAME_MEMBER:?} and the bound \
             {LONGEST_GROUP_NAME}, got {message:?}"
        );
        assert!(
            !reported_group_names(&router).await.contains(&name),
            "case {case:?}: a refused create must store no group"
        );
    }
}

/// Every group name the account reports, read with no filter — a name past the member's bound
/// cannot be used as a filter value, because the filter's own elements carry the same bound.
async fn reported_group_names(router: &::smithy_server_runtime::MultiServiceRouter) -> Vec<String> {
    let (status, body) = query(router, "DescribeAutoScalingGroups", &[]).await;
    assert_eq!(
        status, 200,
        "DescribeAutoScalingGroups expected 200, got {status} with {body:?}"
    );
    tag_values(&body, "AutoScalingGroupName")
}
