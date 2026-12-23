// SPDX-License-Identifier: CC0-1.0

//! The group metrics a group publishes FOLLOW the group, so the newest datapoint of a series
//! and `DescribeAutoScalingGroups` never disagree.
//!
//! The rule under test: every datapoint of a group metric reads the group's own state at the
//! instant it stands for, and a minute is ONE aggregate — so a change to the group inside the
//! minute a series is still aggregating is part of that minute's observation. The newest
//! datapoint of `GroupInServiceInstances`, `GroupTotalInstances` and the rest of the family
//! therefore reports the membership the group itself reports, as soon as the group reports it:
//! a member the clock has taken out of the group is out of the count from the instant it left,
//! and one it has brought into service is in it, with no minute of disagreement in between and
//! no second reading blended into the minute.
//!
//! The table spans what the rule generalises over: the DIRECTION of the change (a scale-in, a
//! scale-out, a scale-in all the way to no members at all), how many members it moves, and the
//! WEIGHT each member carries — so both families are read, the one counting instances and the
//! one counting the capacity units those instances contribute.
//!
//! Each row reads the newest minute of each series exactly once, straight after the group
//! itself reports the change: the pass that reports the change is the pass that publishes it,
//! so a reader that has seen the group move has already been able to see the series move. The
//! WAITING in this suite is for the group's own condition, never for a span of the clock.
//!
//! The harness, the group creation and the series readers are the ones the suite over
//! group-metric publication states ([`crate::group_metric_publication`]), so every suite here
//! reads one definition of "the series this group published".

use std::time::Instant;

use smithy_server_runtime::MultiServiceRouter;

use crate::group_metric_publication::{
    create_group, emulator, enable_metrics, series, LOOK_AGAIN, POLL_DEADLINE,
};
use crate::support::{query, tag_value, tag_values};

/// The `LifecycleState` of a member in service, as the model's own `LifecycleState` enum
/// spells it.
const IN_SERVICE: &str = "InService";

/// The `StandardUnit` value a datapoint of a bare count carries.
const UNIT_NONE: &str = "None";

/// One row of the table: a group of `members` members, each worth `weight` capacity units,
/// whose capacity is then changed to `scaled_to` units.
struct Row {
    case: &'static str,
    /// `LaunchTemplateOverrides$WeightedCapacity` for the group's single override, or `None`
    /// for an unweighted group, whose members are worth one unit each.
    weight: Option<&'static str>,
    /// The units each member is worth, as the row's own arithmetic counts them.
    units: i32,
    /// The capacity the group is created with, in those units.
    desired: i32,
    /// The members that fulfil it.
    members: i32,
    /// The capacity the row then asks the group for.
    scaled_to: i32,
    /// The members that fulfil THAT capacity.
    settled_members: i32,
}

/// The rows: a scale-in to nothing, a scale-in that leaves members behind, a scale-out, and
/// each of them on a weighted group as well, so the capacity family is read beside the
/// instance family.
fn table() -> Vec<Row> {
    vec![
        Row {
            case: "an unweighted group scaled in to no members at all",
            weight: None,
            units: 1,
            desired: 1,
            members: 1,
            scaled_to: 0,
            settled_members: 0,
        },
        Row {
            case: "a weighted group scaled in to no members at all",
            weight: Some("2"),
            units: 2,
            desired: 4,
            members: 2,
            scaled_to: 0,
            settled_members: 0,
        },
        Row {
            case: "three members scaled in to one",
            weight: None,
            units: 1,
            desired: 3,
            members: 3,
            scaled_to: 1,
            settled_members: 1,
        },
        Row {
            case: "a weighted group scaled in from three members to two",
            weight: Some("3"),
            units: 3,
            desired: 9,
            members: 3,
            scaled_to: 6,
            settled_members: 2,
        },
        Row {
            case: "one member scaled out to three",
            weight: None,
            units: 1,
            desired: 1,
            members: 1,
            scaled_to: 3,
            settled_members: 3,
        },
        Row {
            case: "a weighted group scaled out from one member to two",
            weight: Some("2"),
            units: 2,
            desired: 2,
            members: 1,
            scaled_to: 4,
            settled_members: 2,
        },
    ]
}

/// The metrics every row reads: both halves of the in-service family, both halves of the
/// total family, the capacity the group is converging on, and the two families a settled
/// group holds nothing in.
const READ_METRICS: &[&str] = &[
    "GroupDesiredCapacity",
    "GroupInServiceInstances",
    "GroupInServiceCapacity",
    "GroupTotalInstances",
    "GroupTotalCapacity",
    "GroupTerminatingInstances",
    "GroupPendingInstances",
];

/// Look again until the group reports exactly `wanted` members and every one of them is in
/// service, and answer what `DescribeAutoScalingGroups` last read.
///
/// The CONDITION, never a fixed wait: every lifecycle move this service makes is owed on a
/// clock nothing sleeps for.
async fn settled_members(
    router: &MultiServiceRouter,
    group: &str,
    wanted: usize,
    case: &str,
) -> String {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let (status, body) = query(
            router,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", group)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeAutoScalingGroups got {status} with {body:?}"
        );
        let instances = tag_value(&body, "Instances");
        let states = tag_values(&instances, "LifecycleState");
        if states.len() == wanted && states.iter().all(|state| state == IN_SERVICE) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {wanted} member(s) in {IN_SERVICE}, the group reports \
             {states:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Look again until every series of `expected` has published a minute reading the value it
/// names: the state the group is in before the row changes it.
///
/// The CONDITION, never a fixed wait: a series publishes on a clock nothing sleeps for.
async fn published(
    router: &MultiServiceRouter,
    group: &str,
    case: &str,
    expected: &[(&str, f64)],
) {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let mut read: Vec<(&str, f64, Option<f64>)> = Vec::new();
        for (metric, value) in expected {
            let newest = series(router, group, metric)
                .await
                .values()
                .next_back()
                .map(|point| point.maximum);
            read.push((metric, *value, newest));
        }
        if read
            .iter()
            .all(|(_, value, newest)| newest.is_some_and(|newest| same(newest, *value)))
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the series never opened on {expected:?}; they read {read:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Whether two readings of a count are the same number.
///
/// The values are whole counts of instances and of capacity units carried as doubles, so they
/// are compared with a tolerance rather than bit for bit.
fn same(left: f64, right: f64) -> bool {
    (left - right).abs() < 1e-9
}

/// Ask the group for `desired` capacity, which must be accepted.
async fn set_desired_capacity(router: &MultiServiceRouter, group: &str, desired: i32, case: &str) {
    let (status, body) = query(
        router,
        "SetDesiredCapacity",
        &[
            ("AutoScalingGroupName", group),
            ("DesiredCapacity", &desired.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: SetDesiredCapacity {desired} must be accepted, got {status} with \
         {body:?}"
    );
}

/// The newest minute of every series the row reads must report the group the described group
/// reports, as soon as the group reports it.
#[tokio::test]
async fn the_newest_group_metric_reports_the_membership_the_group_reports() {
    let router = emulator();

    for (index, row) in table().into_iter().enumerate() {
        let case = row.case;
        let group = format!("asg-following-{index}");
        // Room for every capacity the row asks for, so the change itself is the only thing
        // that decides the membership.
        let max_size = row.desired.max(row.scaled_to).max(row.units * 3);
        create_group(&router, &group, row.weight, 0, max_size, row.desired).await;
        let before = usize::try_from(row.members).expect("a row's member count is not negative");
        settled_members(&router, &group, before, case).await;
        enable_metrics(&router, &group, READ_METRICS).await;

        // The series open on the state the group is in BEFORE the change, so what the
        // assertions below pin is the change reaching them rather than a series that read the
        // settled value from the start.
        let opening = [
            ("GroupDesiredCapacity", f64::from(row.desired)),
            ("GroupInServiceInstances", f64::from(row.members)),
            (
                "GroupInServiceCapacity",
                f64::from(row.members * row.units),
            ),
            ("GroupTotalInstances", f64::from(row.members)),
            ("GroupTotalCapacity", f64::from(row.members * row.units)),
        ];
        published(&router, &group, case, &opening).await;

        set_desired_capacity(&router, &group, row.scaled_to, case).await;
        let after =
            usize::try_from(row.settled_members).expect("a row's member count is not negative");
        // The group's own report of the change, polled for. Everything below is read ONCE,
        // straight after it: the pass that reported the change published it too.
        let described = settled_members(&router, &group, after, case).await;
        let instances = tag_value(&described, "Instances");
        let in_service = tag_values(&instances, "LifecycleState")
            .iter()
            .filter(|state| *state == IN_SERVICE)
            .count();
        assert_eq!(
            in_service, after,
            "case {case:?}: the described group must hold {after} member(s) in service, got \
             {in_service}"
        );

        let settled_capacity = f64::from(row.settled_members * row.units);
        let expected = [
            ("GroupDesiredCapacity", f64::from(row.scaled_to)),
            ("GroupInServiceInstances", f64::from(row.settled_members)),
            ("GroupInServiceCapacity", settled_capacity),
            ("GroupTotalInstances", f64::from(row.settled_members)),
            ("GroupTotalCapacity", settled_capacity),
            // Nothing is on its way out or in: the group has settled on the capacity the row
            // asked it for.
            ("GroupTerminatingInstances", 0.0),
            ("GroupPendingInstances", 0.0),
        ];
        assert_eq!(
            expected.len(),
            READ_METRICS.len(),
            "case {case:?}: every metric the row collects must be read"
        );
        for (metric, value) in expected {
            let points = series(&router, &group, metric).await;
            let (stamp, newest) = points
                .iter()
                .next_back()
                .map(|(stamp, point)| (*stamp, point.clone()))
                .unwrap_or_else(|| panic!("case {case:?}: the series {metric} published nothing"));
            assert!(
                same(newest.maximum, value)
                    && same(newest.minimum, value)
                    && same(newest.average, value),
                "case {case:?}: the newest minute of {metric} must read {value}, got {newest:?} \
                 at {stamp} out of {points:?}"
            );
            // ONE observation per minute: a group metric is a reading of the group, so a
            // minute that reported the group before the change and after it is the later
            // reading rather than a blend of the two.
            assert!(
                same(newest.sample_count, 1.0) && newest.unit == UNIT_NONE,
                "case {case:?}: the newest minute of {metric} must carry one unitless \
                 observation, got {newest:?}"
            );
        }

        // And the instance metric agrees with the described group itself, which is what a
        // client reconciling the two converges on.
        #[allow(clippy::cast_precision_loss)]
        let described_members = after as f64;
        let newest_total = series(&router, &group, "GroupTotalInstances")
            .await
            .values()
            .next_back()
            .map(|point| point.maximum)
            .unwrap_or_default();
        assert!(
            same(newest_total, described_members),
            "case {case:?}: GroupTotalInstances must agree with the {after} member(s) the group \
             reports, got {newest_total}"
        );
    }
}
