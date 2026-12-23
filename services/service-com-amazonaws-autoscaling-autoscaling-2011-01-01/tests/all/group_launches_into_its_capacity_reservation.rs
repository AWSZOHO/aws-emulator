// SPDX-License-Identifier: CC0-1.0

//! The Capacity Reservation a group's instances RUN IN.
//!
//! THE RULE: a group's `CapacityReservationSpecification` states where the capacity its
//! instances run on is reserved — "the target for the Capacity Reservation"
//! (`smithy_query(query="shape",shape="CapacityReservationSpecification")`) names the one
//! reservation the group launches into — so every instance a launch of that group places runs
//! in that reservation, and the reservation reports the capacity it took. A reservation that
//! cannot hold the instance holds none of it: a Capacity Reservation reserves capacity for ONE
//! instance type in ONE Availability Zone (`CapacityReservation$InstanceType`,
//! `$AvailabilityZone`), so an instance of another type or in another zone runs as On-Demand
//! capacity outside it.
//!
//! The rows span what the rule generalises over: a reservation that matches the group's
//! launches, one reserving another instance type, and one reserving capacity in another zone.
//! Each reads the instance back through Amazon EC2 — the service that owns both the instance
//! and the reservation — so what is asserted is the account's own state rather than a value
//! this service reported about itself.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    borrowed, create_launch_template, ec2_query, emulator, p, query, seed_subnets, tag_value,
    tag_values, SEEDED_INSTANCE_TYPE,
};

/// The launch template every group here launches from.
const TEMPLATE: &str = "lt-reserved-capacity";

/// A second instance type, for the row whose reservation reserves capacity for another type.
const OTHER_INSTANCE_TYPE: &str = "t3.small";

/// The platform a reservation reserves capacity for, as
/// `CreateCapacityReservationRequest$InstancePlatform` spells it.
const LINUX: &str = "Linux/UNIX";

/// "Reserve capacity for use by instances that explicitly target the reservation"
/// (`CreateCapacityReservationRequest$InstanceMatchCriteria`), which is what a group's target
/// does.
const TARGETED: &str = "targeted";

/// How long a case waits for the group to report its member, and how long one look waits.
const DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// Reserve capacity over Amazon EC2's own wire and answer the id of the reservation it minted.
async fn reserve(
    router: &MultiServiceRouter,
    case: &str,
    instance_type: &str,
    zone: &str,
    count: i32,
) -> String {
    let (status, body) = ec2_query(
        router,
        "CreateCapacityReservation",
        &[
            p("InstanceType", instance_type),
            p("InstancePlatform", LINUX),
            p("AvailabilityZone", zone),
            p("InstanceCount", count.to_string()),
            p("InstanceMatchCriteria", TARGETED),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateCapacityReservation expected HTTP 200, got {status}: {body}"
    );
    let reservation = tag_value(&body, "capacityReservationId");
    assert!(
        !reservation.is_empty(),
        "case {case:?}: the create must report the reservation it minted, got {body}"
    );
    reservation
}

/// What Amazon EC2 reports for one reservation: the capacity it still has free.
async fn available(router: &MultiServiceRouter, case: &str, reservation: &str) -> String {
    let (status, body) = ec2_query(
        router,
        "DescribeCapacityReservations",
        &[p("CapacityReservationId.1", reservation)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeCapacityReservations expected HTTP 200, got {status}: {body}"
    );
    tag_value(&body, "availableInstanceCount")
}

/// The body Amazon EC2 answers for one instance.
async fn described(router: &MultiServiceRouter, case: &str, instance_id: &str) -> String {
    let (status, body) =
        ec2_query(router, "DescribeInstances", &[p("InstanceId.1", instance_id)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstances expected HTTP 200, got {status}: {body}"
    );
    body
}

/// Look again until the group reports one instance, and answer its id.
async fn settled_member(router: &MultiServiceRouter, case: &str, group: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, body) = query(
            router,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", group)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeAutoScalingGroups expected HTTP 200, got {status}: {body}"
        );
        let ids = tag_values(&body, "InstanceId");
        if let [instance_id] = ids.as_slice() {
            return instance_id.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the group {group} never reported one instance; last read {ids:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One row of the table: what the reservation reserves, and whether the group's instance runs
/// in it.
struct Row {
    case: &'static str,
    /// The instance type the reservation reserves capacity for.
    instance_type: &'static str,
    /// Whether the reservation is made in the zone the group places its instances in; `false`
    /// reserves capacity in another zone of the Region.
    same_zone: bool,
    /// Whether the group's instance runs in it.
    runs_in_it: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a reservation of the type and zone the group launches in",
        instance_type: SEEDED_INSTANCE_TYPE,
        same_zone: true,
        runs_in_it: true,
    },
    Row {
        case: "a reservation of another instance type",
        instance_type: OTHER_INSTANCE_TYPE,
        same_zone: true,
        runs_in_it: false,
    },
    Row {
        case: "a reservation in another Availability Zone",
        instance_type: SEEDED_INSTANCE_TYPE,
        same_zone: false,
        runs_in_it: false,
    },
];

/// A group whose specification targets a Capacity Reservation launches its instances INTO that
/// reservation, and the reservation reports the capacity they took.
#[tokio::test]
async fn a_group_launches_into_the_capacity_reservation_it_targets() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // One engine per row, so the reservation and the instance a row reads are its own.
        let (router, engine) = emulator();
        // Two subnets, each in a zone of its own, so a row can reserve capacity in a zone the
        // group does not place its instances in.
        let subnets = seed_subnets(&engine, 2);
        create_launch_template(&router, TEMPLATE).await;
        let zone = if row.same_zone {
            subnets[0].zone.clone()
        } else {
            subnets[1].zone.clone()
        };
        let reservation = reserve(&router, case, row.instance_type, &zone, 2).await;
        let free_before = available(&router, case, &reservation).await;

        let name = format!("asg-reserved-{index}");
        let params = vec![
            p("AutoScalingGroupName", name.clone()),
            p("LaunchTemplate.LaunchTemplateName", TEMPLATE),
            p("MinSize", "0"),
            p("MaxSize", "1"),
            p("DesiredCapacity", "1"),
            p("VPCZoneIdentifier", subnets[0].id.clone()),
            p(
                "CapacityReservationSpecification.CapacityReservationPreference",
                "capacity-reservations-first",
            ),
            p(
                "CapacityReservationSpecification.CapacityReservationTarget.\
                 CapacityReservationIds.member.1",
                reservation.clone(),
            ),
        ];
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateAutoScalingGroup expected HTTP 200, got {status}: {body}"
        );

        let instance_id = settled_member(&router, case, &name).await;
        let instance = described(&router, case, &instance_id).await;
        let free_after = available(&router, case, &reservation).await;

        if row.runs_in_it {
            assert!(
                instance.contains(&reservation),
                "case {case:?}: Amazon EC2 must report {instance_id} running in {reservation}, \
                 got {instance}"
            );
            // And the launch is reported as having EXPLICITLY TARGETED it, which is the second
            // fact Amazon EC2 reports about an instance placed in a reservation on purpose.
            let specification = tag_value(&instance, "capacityReservationSpecification");
            assert_eq!(
                tag_value(
                    &tag_value(&specification, "capacityReservationTarget"),
                    "capacityReservationId"
                ),
                reservation,
                "case {case:?}: the instance must report the reservation its launch targeted, \
                 got {specification}"
            );
            assert_ne!(
                free_after, free_before,
                "case {case:?}: the reservation must report the capacity the launch took, it \
                 still reports {free_after:?}"
            );
            // And an instance on its way out no longer holds that capacity: the group is taken
            // to no capacity at all, and the reservation reports what it had before the launch.
            let (status, body) = query(
                &router,
                "SetDesiredCapacity",
                &[
                    ("AutoScalingGroupName", name.as_str()),
                    ("DesiredCapacity", "0"),
                    ("HonorCooldown", "false"),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: SetDesiredCapacity expected HTTP 200, got {status}: {body}"
            );
            let deadline = Instant::now() + DEADLINE;
            loop {
                let free = available(&router, case, &reservation).await;
                if free == free_before {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "case {case:?}: the reservation never gave its capacity back after the \
                     group's instance terminated; it reports {free:?}, not {free_before:?}"
                );
                tokio::time::sleep(LOOK_AGAIN).await;
            }
        } else {
            assert!(
                !instance.contains(&reservation),
                "case {case:?}: a reservation that cannot hold {instance_id} must not be \
                 reported for it, got {instance}"
            );
            assert_eq!(
                free_after, free_before,
                "case {case:?}: a reservation that held nothing reports the capacity it had"
            );
        }
    }
}
