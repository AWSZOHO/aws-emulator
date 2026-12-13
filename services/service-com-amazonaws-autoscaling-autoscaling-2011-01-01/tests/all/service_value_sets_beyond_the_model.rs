// SPDX-License-Identifier: CC0-1.0

//! The value sets and character classes this service applies BESIDE the ones its model
//! declares, over the awsQuery wire.
//!
//! The rules under test, one per test below:
//!
//! 1. A traffic source is named by its KIND, and the kinds the service supports are the three
//!    its model documents (`smithy_query(query="doc",shape="TrafficSourceIdentifier",
//!    member="Type")`: `elb`, `elbv2`, `vpc-lattice`). A request naming any other kind is
//!    refused HTTP 400 `ValidationError` with the sentence naming the kind asked for and the
//!    set that is supported, before the group it names is resolved and without touching that
//!    group's associations.
//! 2. A `PolicyName` is the key the policy is ADDRESSED by, and the service accepts one made
//!    of ASCII printable characters alone: a name carrying anything else is refused HTTP 400
//!    `ValidationError` with the service's own sentence for that class, and no policy is
//!    minted under it — so a later read of the group's policies holds only the legally named
//!    ones. A name the modelled character class itself excludes is refused one level earlier,
//!    by the validation-error template naming the member.
//!
//! Where the service applies NOTHING beyond the class its member's shape declares, which is
//! the group name's own rule, `group_name_character_class` is the suite.
//!
//! Each table spans what its rule generalises over: the OPERATION that names the value, the
//! way the value misses the set (an unknown kind, a kind in another case, an over-long one),
//! and the class of character that put a name outside its class.

use crate::support::{
    borrowed, new_engine, p, pattern_error, query, router_with, tag_value, tag_values,
    xml_unescape, XML_STRING_PATTERN,
};

/// The error code Amazon EC2 Auto Scaling answers a refusal of a request's arguments with.
/// Spelled out here rather than imported, so a wrong constant in the implementation cannot
/// make a row pass.
const VALIDATION_ERROR: &str = "ValidationError";

/// The group every row of these tables reads or writes.
const GROUP: &str = "asg-value-sets";

/// The launch template that group launches from, one the harness already put in the account's
/// own Amazon EC2 store.
const TEMPLATE: &str = "lt-1";

/// The whole sentence the service refuses a traffic source of an unsupported kind with: the
/// kind the request asked for, then the supported set. Written out here rather than taken from
/// the implementation, so a wrong sentence there cannot make a row pass.
fn unsupported_traffic_source_message(requested: &str) -> String {
    format!(
        "Setting {requested} as traffic sources is currently not supported. Supported sources \
         are [elb, elbv2, vpc-lattice]. Provide a supported traffic source in your request and \
         try again."
    )
}

/// The whole sentence the service refuses a `PolicyName` outside the ASCII printable block
/// with — fixed text, carrying the apostrophe AWS writes it with (U+2019).
const POLICY_NAME_CLASS_MESSAGE: &str =
    "The PolicyName may only contain ASCII printable characters. Please select a different \
     name which doesn\u{2019}t contain special characters.";

/// An emulator holding `GROUP`, with no capacity so the suite's subject stays the request
/// rules.
async fn seeded() -> ::smithy_server_runtime::MultiServiceRouter {
    let router = router_with(new_engine());
    let (status, body) = query(
        &router,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", GROUP),
            ("LaunchTemplate.LaunchTemplateName", TEMPLATE),
            ("MinSize", "0"),
            ("MaxSize", "1"),
            ("DesiredCapacity", "0"),
            ("AvailabilityZones.member.1", "us-west-2a"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the group these tables read must be created, got {status}: {body}"
    );
    router
}

/// Assert `body` is a refusal at HTTP 400 carrying `code` and exactly `message`.
fn assert_refusal(case: &str, status: u16, body: &str, code: &str, message: &str) {
    let answered_code = tag_value(body, "Code");
    let answered_message = xml_unescape(&tag_value(body, "Message"));
    assert_eq!(
        (status, answered_code.as_str(), answered_message.as_str()),
        (400, code, message),
        "case {case:?}: expected a 400 {code} stating {message:?}, got {status} \
         {answered_code:?} with {answered_message:?}"
    );
}

/// RULE 1: a traffic source of a kind the service does not support is refused, naming the kind
/// asked for and the supported set, wherever the kind is named.
#[tokio::test]
async fn a_traffic_source_kind_outside_the_supported_set_is_refused() {
    let router = seeded().await;

    let over_long = format!("elbv2{}", "x".repeat(200));
    // (case, the kind the request names)
    let unsupported: [(&str, String); 6] = [
        ("a kind nothing documents", "alb".to_string()),
        ("a version past the supported one", "elbv3".to_string()),
        ("a supported kind in another case", "ELB".to_string()),
        (
            "a supported kind with something appended",
            over_long.clone(),
        ),
        ("a kind that is a single character", "e".to_string()),
        (
            "a kind at the top of the member's own length range",
            "k".repeat(255),
        ),
    ];
    for (case, kind) in unsupported {
        // The read names ONE kind to narrow its results; the two writes name a kind per
        // traffic source, beside the identifier it qualifies.
        let requests: [(&str, Vec<(String, String)>); 3] = [
            (
                "DescribeTrafficSources",
                vec![
                    p("AutoScalingGroupName", GROUP),
                    p("TrafficSourceType", kind.clone()),
                ],
            ),
            (
                "AttachTrafficSources",
                vec![
                    p("AutoScalingGroupName", GROUP),
                    p("TrafficSources.member.1.Identifier", "my-load-balancer"),
                    p("TrafficSources.member.1.Type", kind.clone()),
                ],
            ),
            (
                "DetachTrafficSources",
                vec![
                    p("AutoScalingGroupName", GROUP),
                    p("TrafficSources.member.1.Identifier", "my-load-balancer"),
                    p("TrafficSources.member.1.Type", kind.clone()),
                ],
            ),
        ];
        for (action, params) in requests {
            let (status, body) = query(&router, action, &borrowed(&params)).await;
            assert_refusal(
                &format!("{case} through {action}"),
                status,
                &body,
                VALIDATION_ERROR,
                &unsupported_traffic_source_message(&kind),
            );
        }
    }

    // The control: each supported kind is served by the read, so no row above passed because
    // the operations refuse every kind — and the refused attaches left the group associated
    // with nothing.
    for kind in ["elb", "elbv2", "vpc-lattice"] {
        let (status, body) = query(
            &router,
            "DescribeTrafficSources",
            &[("AutoScalingGroupName", GROUP), ("TrafficSourceType", kind)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {kind:?}: a supported kind must be served, got {status}: {body}"
        );
        assert!(
            tag_values(&body, "Identifier").is_empty(),
            "case {kind:?}: the refused attaches must have associated nothing, got {body}"
        );
    }
}

/// RULE 2: a `PolicyName` outside the ASCII printable block is refused and mints no policy,
/// while one inside it is created and reads back.
#[tokio::test]
async fn a_policy_name_outside_ascii_printable_mints_no_policy() {
    let router = seeded().await;

    /// The members a simple scaling policy carries beside its name.
    fn policy_members(name: &str) -> Vec<(String, String)> {
        vec![
            p("AutoScalingGroupName", GROUP),
            p("PolicyName", name),
            p("PolicyType", "SimpleScaling"),
            p("AdjustmentType", "ChangeInCapacity"),
            p("ScalingAdjustment", "1"),
        ]
    }

    // The name the account DOES hold at the end, which every refused put must leave alone:
    // ASCII printable, spanning the punctuation and the space that block admits.
    let legal = "policy name/1_2-3.4+5";
    let (status, body) = query(&router, "PutScalingPolicy", &borrowed(&policy_members(legal))).await;
    assert_eq!(
        status, 200,
        "an ASCII printable policy name must be served, got {status}: {body}"
    );
    let arn = tag_value(&body, "PolicyARN");
    assert!(
        arn.ends_with(legal),
        "the minted ARN must end in the name the request submitted, got {arn:?}"
    );

    // (case, the name the put carries, the refusal it earns)
    let rows: [(&str, String, String); 7] = [
        (
            "a letter outside ASCII",
            "polic\u{e9}".to_string(),
            POLICY_NAME_CLASS_MESSAGE.to_string(),
        ),
        (
            "a no-break space, which no ASCII block holds",
            "policy\u{a0}name".to_string(),
            POLICY_NAME_CLASS_MESSAGE.to_string(),
        ),
        (
            "a character above the Basic Multilingual Plane",
            "policy\u{1F600}".to_string(),
            POLICY_NAME_CLASS_MESSAGE.to_string(),
        ),
        (
            "one character past the top of the ASCII printable block",
            "policy\u{7F}".to_string(),
            POLICY_NAME_CLASS_MESSAGE.to_string(),
        ),
        (
            "a full-width letter",
            "polic\u{FF59}".to_string(),
            POLICY_NAME_CLASS_MESSAGE.to_string(),
        ),
        // A name the MODELLED class excludes is refused one level earlier, by the member's own
        // expression, so the clause names the member instead.
        (
            "a C0 control character, which the modelled class excludes",
            "policy\u{1}".to_string(),
            pattern_error("policyName", XML_STRING_PATTERN),
        ),
        (
            "a noncharacter the modelled class excludes",
            "policy\u{FFFE}".to_string(),
            pattern_error("policyName", XML_STRING_PATTERN),
        ),
    ];
    for (case, name, expected) in rows {
        let (status, body) =
            query(&router, "PutScalingPolicy", &borrowed(&policy_members(&name))).await;
        assert_refusal(case, status, &body, VALIDATION_ERROR, &expected);
    }

    // Not one of the refused puts minted a policy: the group holds the legally named one
    // alone.
    let (status, body) = query(
        &router,
        "DescribePolicies",
        &[("AutoScalingGroupName", GROUP)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribePolicies must answer 200, got {status}: {body}"
    );
    assert_eq!(
        tag_values(&body, "PolicyName"),
        vec![legal.to_string()],
        "the group must hold only the legally named policy, got {body}"
    );
}
