// SPDX-License-Identifier: CC0-1.0

//! What a `LaunchInstances` request MEANS on a group with a mixed instances policy: the units
//! its `RequestedCapacity` is counted in, and the market its policy has to resolve to.
//!
//! THE RULES:
//!
//! * `RequestedCapacity` is "the number of instances to launch. Although this value can exceed
//!   100 for instance weights, the actual instance count is limited to 100 instances per launch"
//!   (`smithy_query(query="doc",shape="LaunchInstancesRequest",member="RequestedCapacity")`), so
//!   on a group whose overrides weight its instance types the capacity asked for is in that
//!   group's own capacity UNITS: the launch places the fewest instances whose weights reach it —
//!   "Amazon EC2 Auto Scaling launches instances until the desired capacity is totally
//!   fulfilled, even if this results in an overage"
//!   (`LaunchTemplateOverrides$WeightedCapacity`) — and the group's desired capacity rises by
//!   the units those instances provide.
//! * The answer reports the market each collection of instances was bought on
//!   (`InstanceCollection$MarketType`), so the group's policy has to resolve to ONE market for a
//!   launch to be made through this API at all: a distribution whose
//!   `OnDemandPercentageAboveBaseCapacity` is neither 0 nor 100 splits the capacity above its
//!   base over both markets and is refused.
//!
//! The first table's rows differ along the WEIGHT an override states (none, and three weights)
//! and along the capacity asked for (one the weight divides, one it overshoots, and one below a
//! single instance's weight), so nothing can be keyed to an unweighted group or to a capacity
//! that happens to divide. The second table's rows differ along the percentage the distribution
//! states, including both values that name one market, the absent member that takes the
//! documented default, and three values that name a split — and the rows the service must
//! ACCEPT are in the same table, so it cannot pass by refusing everything.
//!
//! Every row is driven over the wire against Auto Scaling and Amazon EC2 on ONE engine, and
//! reads the group back, so what is asserted is the state a client is given.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    borrowed, create_launch_template, emulator, p, query, seed_subnets, tag_value, tag_values,
    xml_unescape,
};

/// The launch template every group here launches from.
const TEMPLATE: &str = "lt-launch-units";

/// The instance type every override here names: ONE type, so a row's weight is the only thing
/// that decides what one instance contributes.
const INSTANCE_TYPE: &str = "t3.micro";

/// The ceiling every group here is created with, in capacity units: far above every capacity the
/// rows ask for, so the only bound a row exercises is its own.
const MAX_SIZE: i32 = 20;

/// The wire code every refusal here carries.
const VALIDATION_ERROR: &str = "ValidationError";

/// How long a case waits for the instances a launch placed to be reported before calling it a
/// failure, and how long one look waits before looking again.
const DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The wire code and the unescaped message of one refusal.
fn refusal(body: &str) -> (String, String) {
    (
        tag_value(body, "Code"),
        xml_unescape(&tag_value(body, "Message")),
    )
}

/// Create one group whose mixed instances policy overrides [`INSTANCE_TYPE`], carrying the
/// `weight` and the `InstancesDistribution` members a row states, and assert the create
/// succeeded.
async fn create_group(
    router: &MultiServiceRouter,
    name: &str,
    subnet: &str,
    weight: Option<&str>,
    distribution: &[(&str, &str)],
) {
    let mut params = vec![
        p("AutoScalingGroupName", name),
        p(
            "MixedInstancesPolicy.LaunchTemplate.LaunchTemplateSpecification.LaunchTemplateName",
            TEMPLATE,
        ),
        p(
            "MixedInstancesPolicy.LaunchTemplate.Overrides.member.1.InstanceType",
            INSTANCE_TYPE,
        ),
        p("MinSize", "0"),
        p("MaxSize", MAX_SIZE.to_string()),
        p("DesiredCapacity", "0"),
        p("VPCZoneIdentifier", subnet),
    ];
    if let Some(weight) = weight {
        params.push(p(
            "MixedInstancesPolicy.LaunchTemplate.Overrides.member.1.WeightedCapacity",
            weight,
        ));
    }
    for (member, value) in distribution {
        params.push(p(
            &format!("MixedInstancesPolicy.InstancesDistribution.{member}"),
            *value,
        ));
    }
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "creating {name:?}: expected HTTP 200, got {status} with {body:?}"
    );
}

/// Ask `group` to launch `capacity` units into `subnet`.
async fn launch(
    router: &MultiServiceRouter,
    group: &str,
    subnet: &str,
    capacity: i32,
    token: &str,
) -> (u16, String) {
    let params = vec![
        p("AutoScalingGroupName", group),
        p("RequestedCapacity", capacity.to_string()),
        p("ClientToken", token),
        p("SubnetIds.member.1", subnet),
    ];
    query(router, "LaunchInstances", &borrowed(&params)).await
}

/// What one read of the group reports: the instance ids it holds and its `DesiredCapacity`.
async fn reported(router: &MultiServiceRouter, group: &str) -> (Vec<String>, String) {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeAutoScalingGroups for {group} expected HTTP 200, got {status} with {body:?}"
    );
    let mut ids = tag_values(&tag_value(&body, "Instances"), "InstanceId");
    ids.sort();
    (ids, tag_value(&body, "DesiredCapacity"))
}

/// Look again until the group reports `wanted` instances, and answer what it then reports.
async fn settled(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    wanted: usize,
) -> (Vec<String>, String) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (ids, desired) = reported(router, group).await;
        if ids.len() == wanted {
            return (ids, desired);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: group {group} never reported {wanted} instance(s); last read {ids:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One row of the weighting table.
struct Weighted {
    case: &'static str,
    /// The `WeightedCapacity` the group's single override carries, or `None` for an override that
    /// states none — whose instances are worth one unit each.
    weight: Option<&'static str>,
    /// The capacity the launch asks for, in the group's own units.
    requested: i32,
    /// How many instances that capacity takes.
    instances: usize,
    /// The `DesiredCapacity` the group is left reporting: the units those instances provide.
    desired: i32,
}

/// A launch's `RequestedCapacity` is counted in the group's own capacity units.
#[tokio::test]
async fn requested_capacity_is_counted_in_the_groups_capacity_units() {
    let rows = [
        Weighted {
            case: "an override that states no weight: a unit is an instance",
            weight: None,
            requested: 2,
            instances: 2,
            desired: 2,
        },
        Weighted {
            case: "two units of a type weighted two",
            weight: Some("2"),
            requested: 2,
            instances: 1,
            desired: 2,
        },
        Weighted {
            case: "four units of a type weighted two",
            weight: Some("2"),
            requested: 4,
            instances: 2,
            desired: 4,
        },
        Weighted {
            case: "three units of a type weighted two: the last instance overshoots",
            weight: Some("2"),
            requested: 3,
            instances: 2,
            desired: 4,
        },
        Weighted {
            case: "a capacity below one instance's weight",
            weight: Some("3"),
            requested: 2,
            instances: 1,
            desired: 3,
        },
        Weighted {
            case: "ten units of a type weighted five",
            weight: Some("5"),
            requested: 10,
            instances: 2,
            desired: 10,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        // One engine per row, so the instances a row reads are its own.
        let (router, engine) = emulator();
        let subnet = seed_subnets(&engine, 1)
            .first()
            .expect("one seeded subnet")
            .clone();
        create_launch_template(&router, TEMPLATE).await;

        let name = format!("asg-launch-units-{index}");
        create_group(&router, &name, &subnet.id, row.weight, &[]).await;

        let (status, body) = launch(
            &router,
            &name,
            &subnet.id,
            row.requested,
            &format!("units-{index}"),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: LaunchInstances expected HTTP 200, got {status} with {body:?}"
        );

        let (ids, desired) = settled(&router, case, &name, row.instances).await;
        assert_eq!(
            ids.len(),
            row.instances,
            "case {case:?}: expected {} instance(s) for {} unit(s), got {ids:?}",
            row.instances,
            row.requested
        );
        assert_eq!(
            desired,
            row.desired.to_string(),
            "case {case:?}: expected the group to report {} capacity unit(s), got {desired:?}",
            row.desired
        );
    }
}

/// One row of the market table.
struct Market {
    case: &'static str,
    /// The `InstancesDistribution` members the policy states.
    distribution: &'static [(&'static str, &'static str)],
    /// Whether the launch is refused.
    refused: bool,
}

/// The sentence a launch on a policy that spans both markets is refused with: fixed text,
/// carrying nothing of the request or of the group. Written out here rather than read from a
/// constant of the crate under test.
const BOTH_MARKETS_MESSAGE: &str =
    "Your MixedInstancesPolicy must use a single market option in order to use this API 0 your \
     OnDemandPercentageAboveBaseCapacity must be either 0 or 100";

/// A launch is made only on a group whose policy resolves to ONE market, and a policy that
/// splits its capacity above the base over both is refused with nothing launched.
#[tokio::test]
async fn a_policy_spanning_both_markets_refuses_the_launch() {
    let rows = [
        Market {
            case: "a policy stating no percentage: the documented default of 100",
            distribution: &[],
            refused: false,
        },
        Market {
            case: "all On-Demand above the base",
            distribution: &[("OnDemandPercentageAboveBaseCapacity", "100")],
            refused: false,
        },
        Market {
            case: "all Spot above the base",
            distribution: &[("OnDemandPercentageAboveBaseCapacity", "0")],
            refused: false,
        },
        Market {
            case: "a base of On-Demand with all Spot above it: still one percentage of 0",
            distribution: &[
                ("OnDemandBaseCapacity", "1"),
                ("OnDemandPercentageAboveBaseCapacity", "0"),
            ],
            refused: false,
        },
        Market {
            case: "one per cent On-Demand above the base",
            distribution: &[("OnDemandPercentageAboveBaseCapacity", "1")],
            refused: true,
        },
        Market {
            case: "half On-Demand above the base",
            distribution: &[("OnDemandPercentageAboveBaseCapacity", "50")],
            refused: true,
        },
        Market {
            case: "ninety-nine per cent On-Demand above the base",
            distribution: &[("OnDemandPercentageAboveBaseCapacity", "99")],
            refused: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (router, engine) = emulator();
        let subnet = seed_subnets(&engine, 1)
            .first()
            .expect("one seeded subnet")
            .clone();
        create_launch_template(&router, TEMPLATE).await;

        let name = format!("asg-launch-market-split-{index}");
        create_group(&router, &name, &subnet.id, None, row.distribution).await;

        let (status, body) = launch(&router, &name, &subnet.id, 2, &format!("market-{index}")).await;
        if row.refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {body:?}"
            );
            assert_eq!(
                refusal(&body),
                (
                    VALIDATION_ERROR.to_string(),
                    BOTH_MARKETS_MESSAGE.to_string()
                ),
                "case {case:?}: expected the single-market refusal, got {body}"
            );
            let (ids, desired) = reported(&router, &name).await;
            assert!(
                ids.is_empty(),
                "case {case:?}: a refused launch places nothing, got {ids:?}"
            );
            assert_eq!(
                desired, "0",
                "case {case:?}: a refused launch leaves the group's capacity alone, got {desired:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: LaunchInstances expected HTTP 200, got {status} with {body:?}"
            );
            let (ids, desired) = settled(&router, case, &name, 2).await;
            assert_eq!(
                desired, "2",
                "case {case:?}: the launch raises the group's capacity by what it placed, got \
                 {desired:?} with {ids:?}"
            );
        }
    }
}
