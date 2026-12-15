// SPDX-License-Identifier: CC0-1.0

//! The Amazon EC2 instance limits `DescribeEC2InstanceLimits` reports: the account's
//! allowance per instance type for ONE hosting location, and how much of that allowance the
//! stored fleets are using there.
//!
//! The rule under test: for the location a request selects — the `Location` it names, or the
//! Region it is served in when it names none — the service reports one entry per instance
//! type it supports, or only the type an `EC2InstanceType` names, each carrying that
//! location, the account's allowance for the type in it, and the number of instances the
//! fleets that RESIDE in the request's Region are running of that type THERE.
//!
//! The harness (`GameLift`, `REGION`) is the one `hosting_loop` drives the production
//! dispatch path with.

use serde_json::{json, Value};
use service_com_amazonaws_gamelift_gamelift::ops::types::E_C2_INSTANCE_TYPE_VALUES;
use service_com_amazonaws_gamelift_gamelift::state::{
    EC2_INSTANCE_LIMIT_PER_LOCATION, INSTANCES_PER_FLEET_LOCATION,
};

use super::hosting_loop::{anywhere_fleet, create_fleet, GameLift, REGION};

/// A remote Amazon Web Services location a fleet of this suite deploys instances to, which
/// is a different location from the Region every request here is served in.
const REMOTE_LOCATION: &str = "us-east-1";

/// The Region a fleet of this suite RESIDES in other than [`REGION`], for the half of the
/// rule that attributes usage to the Region the fleet lives in.
const OTHER_REGION: &str = "eu-west-1";

/// The `EC2InstanceLimits` a request reports, served in `region`.
async fn limits_in(gamelift: &GameLift, region: &str, request: Value) -> Vec<Value> {
    let reported = gamelift
        .ok_in(region, "DescribeEC2InstanceLimits", request)
        .await;
    reported["EC2InstanceLimits"]
        .as_array()
        .unwrap_or_else(|| panic!("DescribeEC2InstanceLimits must report EC2InstanceLimits"))
        .clone()
}

/// [`limits_in`] for a request served in [`REGION`].
async fn limits(gamelift: &GameLift, request: Value) -> Vec<Value> {
    limits_in(gamelift, REGION, request).await
}

/// `CurrentInstances` reported for `instance_type` in one list of limits.
fn current_instances(reported: &[Value], instance_type: &str) -> i64 {
    reported
        .iter()
        .find(|limit| limit["EC2InstanceType"] == json!(instance_type))
        .and_then(|limit| limit["CurrentInstances"].as_i64())
        .unwrap_or_else(|| panic!("{instance_type} must be reported with a CurrentInstances count"))
}

/// A managed EC2 fleet request of `instance_type`, optionally deployed to remote locations.
///
/// `LocationConfigurationList` is modelled with a minimum length of 1, so a fleet with no
/// remote location names no `Locations` at all rather than an empty list.
fn ec2_fleet_of(name: &str, instance_type: &str, remote: &[&str]) -> Value {
    let mut request = json!({
        "Name": name,
        "BuildId": "build-limits",
        "ComputeType": "EC2",
        "EC2InstanceType": instance_type,
    });
    if !remote.is_empty() {
        request["Locations"] = remote
            .iter()
            .map(|location| json!({"Location": location}))
            .collect();
    }
    request
}

/// Every instance type the service supports is reported for the location the request
/// selects, each carrying that location and the account's allowance for it.
///
/// The supported set is the modelled `EC2InstanceType` enum (`smithy_query
/// shape=EC2InstanceType`, which `E_C2_INSTANCE_TYPE_VALUES` carries), so the report is
/// checked against the model rather than against a list written here. The rows differ in
/// whether the request names a location at all and in which location it names — the Region
/// it is served in, a remote Region, and a Local Zone of the served Region.
#[tokio::test]
async fn every_supported_instance_type_is_reported_for_the_selected_location() {
    struct Case {
        label: &'static str,
        request: Value,
        location: &'static str,
    }

    let cases = vec![
        Case {
            label: "no location: the Region the request is served in",
            request: json!({}),
            location: REGION,
        },
        Case {
            label: "the served Region, named explicitly",
            request: json!({"Location": REGION}),
            location: REGION,
        },
        Case {
            label: "a remote Region",
            request: json!({"Location": REMOTE_LOCATION}),
            location: REMOTE_LOCATION,
        },
        Case {
            label: "a Local Zone of the served Region",
            request: json!({"Location": "us-west-2-lax-1"}),
            location: "us-west-2-lax-1",
        },
    ];

    let gamelift = GameLift::new();
    for case in cases {
        let label = case.label;
        let reported = limits(&gamelift, case.request.clone()).await;

        let types: Vec<&str> = reported
            .iter()
            .map(|limit| {
                limit["EC2InstanceType"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {label:?}: every entry names an instance type"))
            })
            .collect();
        assert_eq!(
            types, E_C2_INSTANCE_TYPE_VALUES,
            "case {label:?}: expected one entry per modelled EC2InstanceType \
             ({} of them), got {} entries",
            E_C2_INSTANCE_TYPE_VALUES.len(),
            types.len()
        );

        for limit in &reported {
            assert_eq!(
                limit["Location"],
                json!(case.location),
                "case {label:?}: expected every entry to carry location {:?}, got {limit}",
                case.location
            );
            assert_eq!(
                limit["InstanceLimit"],
                json!(EC2_INSTANCE_LIMIT_PER_LOCATION),
                "case {label:?}: expected the account allowance \
                 {EC2_INSTANCE_LIMIT_PER_LOCATION} for every type, got {limit}"
            );
            assert_eq!(
                limit["CurrentInstances"],
                json!(0),
                "case {label:?}: no fleet exists, so expected 0 instances in use, got {limit}"
            );
        }
    }
}

/// Naming an instance type narrows the report to that one type, and leaves everything else
/// about the entry as it was: "Optionally, specify a single instance type to retrieve
/// information for."
///
/// Each row names a type drawn from the modelled `EC2InstanceType` enum — asserted to be one
/// of its values, so a row cannot drift away from the model — and the rows differ in family
/// and in size, including sizes (`medium`) only some families offer.
#[tokio::test]
async fn naming_an_instance_type_reports_only_that_type() {
    let gamelift = GameLift::new();
    for instance_type in ["c5.large", "m5.large", "c7g.medium", "r6i.large"] {
        assert!(
            E_C2_INSTANCE_TYPE_VALUES.contains(&instance_type),
            "case {instance_type:?}: the modelled EC2InstanceType enum must declare the type \
             this row asks for"
        );

        for location in [None, Some(REMOTE_LOCATION)] {
            let mut request = json!({"EC2InstanceType": instance_type});
            if let Some(location) = location {
                request["Location"] = json!(location);
            }
            let reported = limits(&gamelift, request.clone()).await;
            let expected_location = location.unwrap_or(REGION);

            assert_eq!(
                reported.len(),
                1,
                "case {instance_type:?} in {expected_location:?}: expected exactly one entry, \
                 got {} ({reported:?})",
                reported.len()
            );
            assert_eq!(
                reported[0],
                json!({
                    "EC2InstanceType": instance_type,
                    "CurrentInstances": 0,
                    "InstanceLimit": EC2_INSTANCE_LIMIT_PER_LOCATION,
                    "Location": expected_location,
                }),
                "case {instance_type:?} in {expected_location:?}: unexpected entry"
            );
        }
    }
}

/// `CurrentInstances` counts the instances the fleets that RESIDE in the request's Region
/// run of each type in the location asked about: a fleet's home Region selects whether it is
/// counted at all, and the locations it deploys to select where its instances are counted.
///
/// The rows span the cases that distinguishes: two fleets of one type in the home Region,
/// another type beside them, a fleet that also deploys to a remote location, a fleet of the
/// same type residing in another Region, and an Anywhere fleet, whose compute Amazon GameLift
/// Servers does not own and so uses none of the account's EC2 allowance.
#[tokio::test]
async fn current_instances_counts_the_fleets_that_reside_in_the_region_and_deploy_there() {
    let gamelift = GameLift::new();
    let per_location = i64::from(INSTANCES_PER_FLEET_LOCATION);

    // Two c5.large fleets in the home Region, one of them also deployed to a remote
    // location; one m5.large fleet beside them.
    create_fleet(&gamelift, ec2_fleet_of("home-one", "c5.large", &[])).await;
    create_fleet(
        &gamelift,
        ec2_fleet_of("home-and-remote", "c5.large", &[REMOTE_LOCATION]),
    )
    .await;
    create_fleet(&gamelift, ec2_fleet_of("other-type", "m5.large", &[])).await;
    // A fleet of the same type residing in another Region: its instances are that Region's
    // usage, not this one's.
    gamelift
        .ok_in(
            OTHER_REGION,
            "CreateFleet",
            ec2_fleet_of("elsewhere", "c5.large", &[]),
        )
        .await;
    // An Anywhere fleet runs no instance Amazon GameLift Servers owns.
    create_fleet(&gamelift, anywhere_fleet("anywhere", &["custom-limits"])).await;

    struct Case {
        label: &'static str,
        region: &'static str,
        location: Option<&'static str>,
        instance_type: &'static str,
        fleets: i64,
    }

    let cases = vec![
        Case {
            label: "two home-Region fleets of the type",
            region: REGION,
            location: None,
            instance_type: "c5.large",
            fleets: 2,
        },
        Case {
            label: "one home-Region fleet of another type",
            region: REGION,
            location: None,
            instance_type: "m5.large",
            fleets: 1,
        },
        Case {
            label: "a type no fleet was created with",
            region: REGION,
            location: None,
            instance_type: "c7g.medium",
            fleets: 0,
        },
        Case {
            label: "the remote location one of those fleets deploys to",
            region: REGION,
            location: Some(REMOTE_LOCATION),
            instance_type: "c5.large",
            fleets: 1,
        },
        Case {
            label: "a location no fleet of this Region deploys to",
            region: REGION,
            location: Some("eu-central-1"),
            instance_type: "c5.large",
            fleets: 0,
        },
        Case {
            label: "the custom location the Anywhere fleet deploys to",
            region: REGION,
            location: Some("custom-limits"),
            instance_type: "c5.large",
            fleets: 0,
        },
        Case {
            label: "the Region the other fleet resides in",
            region: OTHER_REGION,
            location: None,
            instance_type: "c5.large",
            fleets: 1,
        },
        Case {
            label: "the home Region's location, asked from the other Region",
            region: OTHER_REGION,
            location: Some(REGION),
            instance_type: "c5.large",
            fleets: 0,
        },
    ];

    for case in cases {
        let label = case.label;
        let mut request = json!({});
        if let Some(location) = case.location {
            request["Location"] = json!(location);
        }
        let reported = limits_in(&gamelift, case.region, request).await;
        let counted = current_instances(&reported, case.instance_type);
        let expected = case.fleets * per_location;
        assert_eq!(
            counted, expected,
            "case {label:?} ({} in {:?}, served in {}): expected {expected} instances in use, \
             got {counted}",
            case.instance_type,
            case.location.unwrap_or(case.region),
            case.region
        );

        // The narrowed report of the same type agrees with the whole one: both read the same
        // stored fleets.
        let narrowed = limits_in(
            &gamelift,
            case.region,
            json!({"EC2InstanceType": case.instance_type}),
        )
        .await;
        if case.location.is_none() {
            assert_eq!(
                current_instances(&narrowed, case.instance_type),
                counted,
                "case {label:?}: the narrowed report must agree with the whole one"
            );
        }
    }
}

/// Reading the limits reports state and changes none of it: a repeated read answers the same
/// thing, and a fleet deleted in between is the only reason a count moves.
#[tokio::test]
async fn reading_the_limits_leaves_the_usage_it_reports_alone() {
    let gamelift = GameLift::new();
    let fleet_id = create_fleet(&gamelift, ec2_fleet_of("stable", "c5.large", &[])).await;
    let request = json!({"EC2InstanceType": "c5.large"});

    let first = limits(&gamelift, request.clone()).await;
    let second = limits(&gamelift, request.clone()).await;
    let third = limits(&gamelift, request.clone()).await;
    assert_eq!(
        first, second,
        "a repeated read must report the same limits, got {first:?} then {second:?}"
    );
    assert_eq!(
        second, third,
        "a third read must report the same limits, got {second:?} then {third:?}"
    );
    assert_eq!(
        current_instances(&first, "c5.large"),
        i64::from(INSTANCES_PER_FLEET_LOCATION),
        "the one stored fleet's instances must be counted, got {first:?}"
    );

    // Deleting the fleet releases its instances, which is what a later read reports.
    gamelift
        .ok("DeleteFleet", json!({"FleetId": fleet_id}))
        .await;
    super::hosting_loop::wait_for_due_transitions();
    let after_deletion = limits(&gamelift, request).await;
    assert_eq!(
        current_instances(&after_deletion, "c5.large"),
        0,
        "once the fleet is gone its instances must be released, got {after_deletion:?}"
    );
}
