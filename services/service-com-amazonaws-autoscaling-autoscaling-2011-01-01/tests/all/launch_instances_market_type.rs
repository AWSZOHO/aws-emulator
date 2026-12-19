// SPDX-License-Identifier: CC0-1.0

//! The MARKET a `LaunchInstances` answer reports each collection of instances as bought on.
//!
//! THE RULE: `InstanceCollection$MarketType` is "the market type for the instances (On-Demand
//! or Spot)" (`smithy_query(query="doc",shape="InstanceCollection",member="MarketType")`), and
//! which market a unit of a group's capacity is bought on is Amazon EC2's own fact — a Spot
//! unit is bought with a Spot Instance request of the account and that service reports the
//! instance fulfilling it as a Spot Instance ("`spot` - the instance is a Spot Instance",
//! `Instance$InstanceLifecycle`), while an On-Demand unit fulfils no request and carries no
//! lifecycle word at all. So every collection reports the market the instances IN IT were
//! bought on, in the words Amazon EC2 reports a purchase option in, and instances bought on
//! different markets are reported as different collections.
//!
//! The rows span what the rule generalises over: how the group buys its capacity (outright
//! from a launch template, or under a mixed instances policy that is all Spot, all On-Demand,
//! or a base of On-Demand with Spot above it), and how many units the launch asks for.
//!
//! Every row cross-checks the market the collection reports against what Amazon EC2 reports
//! for the very instance ids in that collection, so what is asserted is a value read from the
//! service that owns the purchase rather than a word this projection chose.

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    borrowed, create_launch_template, ec2_query, element_body, element_or_absent, emulator, p,
    query, seed_subnets, tag_values,
};

/// The launch template every group here launches from.
const TEMPLATE: &str = "lt-launch-market";

/// The two `MarketType` values a collection of this emulator's launches reports, which are the
/// words Amazon EC2 names a purchase option with (`spot`, and `on-demand` for a launch that
/// buys its capacity outright). Written out here rather than read from a constant of the crate
/// under test.
const MARKET_SPOT: &str = "spot";
const MARKET_ON_DEMAND: &str = "on-demand";

/// The `InstanceLifecycle` Amazon EC2 reports for a Spot Instance, and nothing at all for an
/// On-Demand one (`Instance$InstanceLifecycle`).
const LIFECYCLE_SPOT: &str = "spot";

/// One collection as a client reads it off the answer: the market it reports and the instance
/// ids in it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReportedCollection {
    market_type: String,
    instance_ids: Vec<String>,
}

/// The collections one `LaunchInstances` answer reports, in the order it reports them.
///
/// Read member by member rather than as whole blocks: a collection NESTS a list of its own
/// (`InstanceIds`), so each member of the answer is read across the answer in document order
/// and the two lists are paired by position — which is the order the service reports them in.
fn reported_collections(case: &str, body: &str) -> Vec<ReportedCollection> {
    let instances = element_body(body, "Instances").unwrap_or_default();
    let markets = tag_values(instances, "MarketType");
    let groups: Vec<Vec<String>> = tag_values(instances, "InstanceIds")
        .iter()
        .map(|ids| tag_values(ids, "member"))
        .collect();
    assert_eq!(
        markets.len(),
        groups.len(),
        "case {case:?}: every collection reports its market and its instance ids, got \
         {markets:?} and {groups:?}"
    );
    markets
        .into_iter()
        .zip(groups)
        .map(|(market_type, instance_ids)| ReportedCollection {
            market_type,
            instance_ids,
        })
        .collect()
}

/// Whether Amazon EC2 reports `instance_id` as a Spot Instance: it names the purchase option
/// the account's own record of that instance carries.
async fn ec2_reports_spot(router: &MultiServiceRouter, case: &str, instance_id: &str) -> bool {
    let (status, body) = ec2_query(
        router,
        "DescribeInstances",
        &[p("InstanceId.1", instance_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstances for {instance_id} expected 200, got {status}: {body}"
    );
    element_or_absent(&body, "instanceLifecycle").map(str::to_string) == Some(LIFECYCLE_SPOT.to_string())
}

/// One row of the table: how the group buys its capacity, how many units the launch asks for,
/// and the markets the answer's collections must report, in order.
struct Row {
    case: &'static str,
    /// The `InstancesDistribution` members the group's mixed instances policy states, or `None`
    /// for a group that launches from its own launch template.
    distribution: Option<&'static [(&'static str, &'static str)]>,
    capacity: i32,
    /// One entry per collection the answer must report, in order.
    markets: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "a group that buys its capacity outright",
        distribution: None,
        capacity: 1,
        markets: &[MARKET_ON_DEMAND],
    },
    Row {
        case: "two units a group buys outright, reported as one collection",
        distribution: None,
        capacity: 2,
        markets: &[MARKET_ON_DEMAND],
    },
    Row {
        case: "a mixed instances policy with no On-Demand above a zero base: all Spot",
        distribution: Some(&[("OnDemandPercentageAboveBaseCapacity", "0")]),
        capacity: 2,
        markets: &[MARKET_SPOT],
    },
    Row {
        case: "a mixed instances policy that is all On-Demand",
        distribution: Some(&[("OnDemandPercentageAboveBaseCapacity", "100")]),
        capacity: 1,
        markets: &[MARKET_ON_DEMAND],
    },
    Row {
        case: "a base of one On-Demand unit with Spot above it",
        distribution: Some(&[
            ("OnDemandBaseCapacity", "1"),
            ("OnDemandPercentageAboveBaseCapacity", "0"),
        ]),
        capacity: 2,
        markets: &[MARKET_ON_DEMAND, MARKET_SPOT],
    },
];

#[tokio::test]
async fn every_launched_collection_reports_the_market_it_was_bought_on() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // One engine per row, so the instances and the Spot requests a row reads are its own.
        let (router, engine) = emulator();
        let subnets = seed_subnets(&engine, 1);
        create_launch_template(&router, TEMPLATE).await;

        let name = format!("asg-launch-market-{index}");
        let mut create = vec![
            p("AutoScalingGroupName", name.clone()),
            p("MinSize", "0"),
            p("MaxSize", "10"),
            p("DesiredCapacity", "0"),
            p("VPCZoneIdentifier", subnets[0].id.clone()),
        ];
        match row.distribution {
            Some(members) => {
                create.push(p(
                    "MixedInstancesPolicy.LaunchTemplate.LaunchTemplateSpecification.\
                     LaunchTemplateName",
                    TEMPLATE,
                ));
                for (member, value) in members {
                    create.push(p(
                        &format!("MixedInstancesPolicy.InstancesDistribution.{member}"),
                        *value,
                    ));
                }
            }
            None => create.push(p("LaunchTemplate.LaunchTemplateName", TEMPLATE)),
        }
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&create)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateAutoScalingGroup expected 200, got {status}: {body}"
        );

        let launch = vec![
            p("AutoScalingGroupName", name.clone()),
            p("RequestedCapacity", row.capacity.to_string()),
            p("ClientToken", format!("launch-market-{index}")),
            p("SubnetIds.member.1", subnets[0].id.clone()),
        ];
        let (status, body) = query(&router, "LaunchInstances", &borrowed(&launch)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: LaunchInstances expected 200, got {status}: {body}"
        );

        let collections = reported_collections(case, &body);
        let markets: Vec<String> = collections
            .iter()
            .map(|collection| collection.market_type.clone())
            .collect();
        let expected: Vec<String> = row.markets.iter().map(|market| (*market).to_string()).collect();
        assert_eq!(
            markets, expected,
            "case {case:?}: expected the collections to report {expected:?}, got {collections:?} \
             in {body}"
        );

        let launched: usize = collections
            .iter()
            .map(|collection| collection.instance_ids.len())
            .sum();
        assert_eq!(
            launched,
            usize::try_from(row.capacity).expect("a small capacity"),
            "case {case:?}: expected every unit asked for to be reported in a collection, got \
             {collections:?}"
        );

        // And the market each collection reports is the one the service that OWNS the purchase
        // reports for the very instances in it.
        for collection in &collections {
            for instance_id in &collection.instance_ids {
                let spot = ec2_reports_spot(&router, case, instance_id).await;
                let market = if spot { MARKET_SPOT } else { MARKET_ON_DEMAND };
                assert_eq!(
                    collection.market_type, market,
                    "case {case:?}: Amazon EC2 reports {instance_id} on the {market:?} market, \
                     so the collection holding it must report that market, got {collection:?}"
                );
            }
        }
    }
}
