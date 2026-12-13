// SPDX-License-Identifier: CC0-1.0

//! The Availability Zone a managed node runs in, as every report of that node carries it.
//!
//! RULE under test: **a managed node that IS an Amazon EC2 instance reports the Availability
//! Zone that instance is placed in — its NAME and that zone's own ID, the pair Amazon EC2
//! reports for the zone — through every report of the node, and the two always name the one
//! zone the instance was launched into.**
//!
//! The rows differ along what the rule generalises over: which zone of the Region the instance
//! is placed in, including the one a launch that names no placement lands in. Nothing is
//! hardcoded about which zone that is or what its id looks like: each row reads the id back
//! through Amazon EC2's own `DescribeAvailabilityZones`, so the pair a node reports is the pair
//! the component that owns the zone reports.
//!
//! Every call goes through the wire a client uses, against the three services on one engine
//! that own the evidence a registration rests on
//! ([`crate::ec2_managed_node_registration`]), whose helpers this suite drives rather than
//! keeping a second copy of them.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ec2_managed_node_registration::{
    create_profile, ec2, element, emulator, image_id, node_when_registered, Grant, Profile,
    AL2023_PARAMETER, EC2_PRINCIPAL,
};
use crate::parameter_store::{call_in_region, REGION};

/// The instance profile every row's instance runs as: its role carries the AWS-managed policy
/// a client attaches so the agent may register the node.
fn registering_profile() -> Profile {
    Profile {
        name: "zone-reporting",
        trusts: EC2_PRINCIPAL,
        grant: Grant::AwsManaged,
    }
}

/// Launch one instance of `image`, placed in `zone` when a row names one, and answer the
/// instance id Amazon EC2 minted.
async fn launch_in_zone(
    router: &MultiServiceRouter,
    case: &str,
    image: &str,
    profile: &str,
    zone: Option<&str>,
) -> String {
    let mut parameters = vec![
        ("ImageId", image),
        ("MinCount", "1"),
        ("MaxCount", "1"),
        ("IamInstanceProfile.Name", profile),
    ];
    if let Some(zone) = zone {
        parameters.push(("Placement.AvailabilityZone", zone));
    }
    let (status, body) = ec2(router, REGION, "RunInstances", &parameters).await;
    assert_eq!(
        status, 200,
        "case {case:?}: RunInstances must launch, got {status} with {body}"
    );
    element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances reports an instance id: {body}"))
}

/// The zone Amazon EC2 placed `instance_id` in, read back through its own `DescribeInstances`.
async fn placed_zone(router: &MultiServiceRouter, case: &str, instance_id: &str) -> String {
    let (status, body) = ec2(
        router,
        REGION,
        "DescribeInstances",
        &[("InstanceId.1", instance_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstances must answer, got {status} with {body}"
    );
    element(&body, "availabilityZone")
        .unwrap_or_else(|| panic!("case {case:?}: the instance reports its placement: {body}"))
}

/// The ID Amazon EC2 publishes for the zone named `zone`, read back through its own
/// `DescribeAvailabilityZones` — the component that owns the zone.
async fn published_zone_id(router: &MultiServiceRouter, case: &str, zone: &str) -> String {
    let (status, body) = ec2(
        router,
        REGION,
        "DescribeAvailabilityZones",
        &[("ZoneName.1", zone)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeAvailabilityZones must answer, got {status} with {body}"
    );
    element(&body, "zoneId")
        .unwrap_or_else(|| panic!("case {case:?}: the zone {zone} reports its id: {body}"))
}

/// The one node `instance_id` names in the node LISTING of the Systems Manager integrated
/// experience, which reports the same record under its own member names.
async fn listed_node(router: &MultiServiceRouter, case: &str, instance_id: &str) -> Value {
    // The listing belongs to the experience an account opts into, which is the AWS-managed
    // managed-node resource data sync being in the account.
    let (status, created) = call_in_region(
        router,
        REGION,
        "CreateResourceDataSync",
        &json!({
            "SyncName": "AWS-QuickSetup-ManagedNode",
            "SyncType": "SyncFromSource",
            "SyncSource": {
                "SourceType": "SingleAccountMultiRegions",
                "SourceRegions": [REGION],
            },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the managed-node sync must be created, got {status} with {created}"
    );
    let (status, body) = call_in_region(
        router,
        REGION,
        "ListNodes",
        &json!({"Filters": [{"Key": "InstanceId", "Values": [instance_id]}]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListNodes must answer, got {status} with {body}"
    );
    body["Nodes"]
        .as_array()
        .and_then(|nodes| nodes.first().cloned())
        .unwrap_or_else(|| panic!("case {case:?}: the listing reports the node: {body}"))
}

/// RULE: a managed node reports the zone its instance is placed in, by name and by that zone's
/// own id, and both halves are the pair Amazon EC2 publishes for that zone.
#[tokio::test]
async fn a_managed_node_reports_the_zone_its_instance_is_placed_in() {
    // (case, the zone the launch places the instance in)
    let rows: [(&str, Option<&str>); 4] = [
        ("a launch that names no placement", None),
        ("the Region's first zone", Some("us-west-2a")),
        ("another zone of the Region", Some("us-west-2b")),
        ("a third zone of the Region", Some("us-west-2c")),
    ];

    for (case, zone) in rows {
        let router = emulator();
        let profile = registering_profile();
        create_profile(&router, &profile).await;
        let image = image_id(&router, AL2023_PARAMETER).await;
        let instance = launch_in_zone(&router, case, &image, profile.name, zone).await;

        // What the zone IS is Amazon EC2's own answer, whether the launch named one or not.
        let placed = placed_zone(&router, case, &instance).await;
        if let Some(named) = zone {
            assert_eq!(
                placed, named,
                "case {case:?}: expected the instance to be placed in {named}, got {placed:?}"
            );
        }
        let zone_id = published_zone_id(&router, case, &placed).await;

        let node = node_when_registered(&router, case, REGION, &instance).await;
        assert_eq!(
            node["AvailabilityZone"].as_str(),
            Some(placed.as_str()),
            "case {case:?}: expected the node to report the zone {placed}, got {node}"
        );
        assert_eq!(
            node["AvailabilityZoneId"].as_str(),
            Some(zone_id.as_str()),
            "case {case:?}: expected the node to report the zone id {zone_id}, got {node}"
        );

        // The node LISTING reports the same record, so it reports the same pair.
        let listed = listed_node(&router, case, &instance).await;
        let instance_info = &listed["NodeType"]["Instance"];
        assert_eq!(
            (
                instance_info["AvailabilityZone"].as_str(),
                instance_info["AvailabilityZoneId"].as_str(),
            ),
            (Some(placed.as_str()), Some(zone_id.as_str())),
            "case {case:?}: expected the listing to report the same zone pair, got {listed}"
        );

        // And the listing SELECTS by either half of that pair, because both name the one
        // zone the node runs in.
        for (member, value) in [
            ("AvailabilityZone", placed.as_str()),
            ("AvailabilityZoneId", zone_id.as_str()),
        ] {
            let (status, body) = call_in_region(
                &router,
                REGION,
                "ListNodes",
                &json!({"Filters": [{"Key": member, "Values": [value]}]}),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: ListNodes by {member} must answer, got {status} with {body}"
            );
            let selected: Vec<&str> = body["Nodes"]
                .as_array()
                .map(|nodes| {
                    nodes
                        .iter()
                        .filter_map(|node| node["Id"].as_str())
                        .collect()
                })
                .unwrap_or_default();
            assert!(
                selected.contains(&instance.as_str()),
                "case {case:?}: expected a filter on {member}={value} to select {instance}, got \
                 {selected:?}"
            );
        }
    }
}
