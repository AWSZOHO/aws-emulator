// SPDX-License-Identifier: CC0-1.0

//! The launch source a SUCCEEDED instance refresh leaves its group launching from.
//!
//! RULE under test: a group launches from exactly ONE source — a launch configuration, a
//! top-level launch template or a mixed instances policy, which `AutoScalingGroup` carries as
//! alternatives and which every writer of the group refuses to be given together
//! (`smithy_query(query="operation",operation="UpdateAutoScalingGroup")`: "to update this
//! parameter, specify a launch template or a launch configuration, not both") — so whichever
//! write sets one of them clears the other two. A refresh's desired configuration is such a
//! write: "once the instance refresh succeeds, Amazon EC2 Auto Scaling updates the settings of
//! the Auto Scaling group to reflect the new desired configuration"
//! (`smithy_query(query="doc",shape="StartInstanceRefreshType",member="DesiredConfiguration")`),
//! so a group a refresh moved onto a mixed instances policy reports that policy and NO
//! top-level launch template, and one it moved onto a top-level launch template reports that
//! template and NO mixed instances policy.
//!
//! The rows span what the rule generalises over: WHICH source the group launched from before
//! the refresh and WHICH one the desired configuration moved it to — the two directions
//! between the two sources a launch template can be named under.
//!
//! Auto Scaling and Amazon EC2 are mounted on ONE engine and driven over their own wire
//! protocols, so the templates these groups launch from are the account's own. Nothing here
//! sleeps for a span: every wait looks again until the condition it needs holds.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;

use crate::support::{
    borrowed, element_body, element_or_absent, emulator, p, query, seed_subnets, tag_value,
    tag_values,
};

/// The two launch templates the groups of this suite launch from: the one a group is created
/// with and the one its refresh moves it to.
const FIRST_TEMPLATE: &str = "lt-refresh-one-source-first";
const NEXT_TEMPLATE: &str = "lt-refresh-one-source-next";

/// The instance type a mixed instances policy's one override states. Any type is a valid
/// `InstanceType`; which types exist is not what this suite is about.
const OVERRIDE_TYPE: &str = "t3.small";

/// A BACKSTOP for every wait, not a schedule: nothing in the emulator sleeps for a due
/// instant, so each wait looks again until the condition it needs holds.
const DEADLINE: Duration = Duration::from_secs(90);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// WHICH source a group launches from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// The group's own top-level `LaunchTemplate`.
    TopLevelTemplate,
    /// A `MixedInstancesPolicy` naming the same template and one override.
    MixedInstancesPolicy,
}

impl Source {
    /// The request members that state this source, under `prefix` — the group's own members
    /// for a create, and `DesiredConfiguration.` for a refresh.
    fn members(self, prefix: &str, template: &str) -> Vec<(String, String)> {
        match self {
            Self::TopLevelTemplate => vec![p(
                &format!("{prefix}LaunchTemplate.LaunchTemplateName"),
                template,
            )],
            Self::MixedInstancesPolicy => vec![
                p(
                    &format!(
                        "{prefix}MixedInstancesPolicy.LaunchTemplate.LaunchTemplateSpecification\
                         .LaunchTemplateName"
                    ),
                    template,
                ),
                p(
                    &format!(
                        "{prefix}MixedInstancesPolicy.LaunchTemplate.Overrides.member.1\
                         .InstanceType"
                    ),
                    OVERRIDE_TYPE,
                ),
            ],
        }
    }
}

/// One row of the table: the source the group is created with, and the one its refresh's
/// desired configuration moves it to.
struct Row {
    case: &'static str,
    created_with: Source,
    refreshed_onto: Source,
}

const ROWS: &[Row] = &[
    Row {
        case: "a group launching from a top-level template, refreshed onto a mixed instances \
               policy",
        created_with: Source::TopLevelTemplate,
        refreshed_onto: Source::MixedInstancesPolicy,
    },
    Row {
        case: "a group launching from a mixed instances policy, refreshed onto a top-level \
               template",
        created_with: Source::MixedInstancesPolicy,
        refreshed_onto: Source::TopLevelTemplate,
    },
];

/// One emulator with Auto Scaling and Amazon EC2 on one engine, the two launch templates the
/// rows move between and one subnet to place into.
async fn fixture() -> (MultiServiceRouter, String) {
    let (router, engine) = emulator();
    crate::support::create_launch_template(&router, FIRST_TEMPLATE).await;
    crate::support::create_launch_template(&router, NEXT_TEMPLATE).await;
    let subnet = seed_subnets(&engine, 1)
        .first()
        .expect("one seeded subnet")
        .id
        .clone();
    (router, subnet)
}

/// The `DescribeAutoScalingGroups` answer for one group.
///
/// The whole answer rather than a slice of it: a mixed instances policy's overrides are
/// themselves `<member>` entries, so the group cannot be cut out of the document by its own
/// member boundaries — and the request names ONE group, so what the answer carries is that
/// group's.
async fn described(router: &MultiServiceRouter, case: &str, group: &str) -> String {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the group {group:?} must be readable, got {status} with {body:?}"
    );
    assert!(
        body.contains(group),
        "case {case:?}: the answer must report the group {group:?}, got {body}"
    );
    body
}

/// Whether the group reports a TOP-LEVEL `LaunchTemplate` member of its own.
///
/// Two other members of the answer carry a `LaunchTemplate` of their own — a mixed instances
/// policy names the template its overrides launch from, and every INSTANCE of the group
/// reports the template it was launched from — so the group's own member is read with those
/// two bodies taken out: the question is which source the GROUP names, not whether the
/// document mentions a launch template anywhere.
fn names_a_top_level_template(reported: &str) -> bool {
    let mut outside = reported.to_string();
    for nesting in ["MixedInstancesPolicy", "Instances"] {
        if let Some(body) = element_body(reported, nesting) {
            if !body.is_empty() {
                outside = outside.replace(body, "");
            }
        }
    }
    element_or_absent(&outside, "LaunchTemplate").is_some()
}

/// The `Status` the newest refresh of the group reports.
async fn refresh_status(router: &MultiServiceRouter, case: &str, group: &str) -> String {
    let (status, body) = query(
        router,
        "DescribeInstanceRefreshes",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the refreshes of {group:?} must be readable, got {status} with {body:?}"
    );
    tag_values(&body, "Status")
        .first()
        .cloned()
        .unwrap_or_default()
}

/// Every row: the refresh leaves the group launching from the source its desired configuration
/// named, and from that source ALONE.
async fn the_one_source_rule_holds_for(index: usize, row: &Row) {
    let (router, subnet) = fixture().await;
    let case = row.case;
    let group = format!("asg-refresh-one-source-{index}");

    let mut params = vec![
        p("AutoScalingGroupName", group.clone()),
        p("MinSize", "0"),
        p("MaxSize", "3"),
        p("DesiredCapacity", "1"),
        p("VPCZoneIdentifier", subnet),
    ];    params.extend(row.created_with.members("", FIRST_TEMPLATE));
    let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the group must be created, got {status} with {body:?}"
    );

    // The group launches from the source it was created with, and from that source alone.
    let before = described(&router, case, &group).await;
    assert_eq!(
        names_a_top_level_template(&before),
        row.created_with == Source::TopLevelTemplate,
        "case {case:?}: the created group names the top-level template exactly when it was \
         created with one, got {before}"
    );
    assert_eq!(
        element_or_absent(&before, "MixedInstancesPolicy").is_some(),
        row.created_with == Source::MixedInstancesPolicy,
        "case {case:?}: the created group names the mixed instances policy exactly when it was \
         created with one, got {before}"
    );

    // The group serves its capacity before the refresh replaces it, so the refresh has an
    // instance to replace.
    let deadline = Instant::now() + DEADLINE;
    loop {
        let reported = described(&router, case, &group).await;
        if tag_values(&reported, "LifecycleState") == vec!["InService".to_string()] {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the group must serve the capacity it was created with, last saw \
             {reported}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }

    let mut refresh = vec![p("AutoScalingGroupName", group.clone())];
    refresh.extend(
        row.refreshed_onto
            .members("DesiredConfiguration.", NEXT_TEMPLATE),
    );
    let (status, body) = query(&router, "StartInstanceRefresh", &borrowed(&refresh)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartInstanceRefresh must be served, got {status} with {body:?}"
    );

    // The refresh succeeds, which is when its desired configuration reaches the group.
    let deadline = Instant::now() + DEADLINE;
    loop {
        let status = refresh_status(&router, case, &group).await;
        if status == autoscaling::state::REFRESH_SUCCESSFUL {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the refresh to succeed, last saw {status:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }

    // The group now launches from the source the desired configuration named — and from that
    // source ALONE: the one it was launching from before is gone.
    let after = described(&router, case, &group).await;
    assert_eq!(
        names_a_top_level_template(&after),
        row.refreshed_onto == Source::TopLevelTemplate,
        "case {case:?}: the refreshed group names the top-level template exactly when the \
         desired configuration did, got {after}"
    );
    assert_eq!(
        element_or_absent(&after, "MixedInstancesPolicy").is_some(),
        row.refreshed_onto == Source::MixedInstancesPolicy,
        "case {case:?}: the refreshed group names the mixed instances policy exactly when the \
         desired configuration did, got {after}"
    );
    // And it is the template the desired configuration named that the group launches from, so
    // the source was replaced rather than merely renamed.
    let named = match row.refreshed_onto {
        Source::TopLevelTemplate => tag_value(&after, "LaunchTemplateName"),
        Source::MixedInstancesPolicy => tag_value(
            element_body(&after, "MixedInstancesPolicy").unwrap_or_default(),
            "LaunchTemplateName",
        ),
    };
    assert_eq!(
        named, NEXT_TEMPLATE,
        "case {case:?}: the group must launch from the template the refresh moved it to, got \
         {after}"
    );
}

#[tokio::test]
async fn a_refresh_onto_a_mixed_instances_policy_clears_the_top_level_template() {
    the_one_source_rule_holds_for(0, &ROWS[0]).await;
}

#[tokio::test]
async fn a_refresh_onto_a_top_level_template_clears_the_mixed_instances_policy() {
    the_one_source_rule_holds_for(1, &ROWS[1]).await;
}
