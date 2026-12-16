// SPDX-License-Identifier: CC0-1.0

//! The whole On-Demand Capacity Reservation CONSUMPTION LIFECYCLE, driven the way a client
//! drives it — reserve, launch into the reservation, read the occupancy back, cancel
//! underneath the running instances, read the release back — over the wire the service
//! speaks (`ec2Query`, through the crate's shared [`super::ec2_query`] harness).
//!
//! The rule under test: every state this lifecycle has a client WAIT for settles, so a
//! client that looks again until the state it waits for arrives terminates at each step.
//! Each read of the pair is computed from the stored reservation and the stored instances:
//!
//! * capacity reserved for immediate use is reserved usable — `active` is "the Capacity
//!   Reservation is active and the capacity is available for your use"
//!   (`CapacityReservation$State`);
//! * an instance launched into a reservation is answered `pending` and reaches `running` one
//!   transition span later, holding one seat from the moment it exists: "the remaining
//!   capacity. Indicates the number of instances that can be launched in the Capacity
//!   Reservation" (`CapacityReservation$AvailableInstanceCount`) falls by what was launched,
//!   `used` "indicates that the instance capacity is in use by instances that are running in
//!   the Capacity Reservation" (`CapacityAllocation$AllocationType`) and "the number of
//!   instances the Amazon Web Services account currently has in the Capacity Reservation"
//!   (`InstanceUsage$UsedInstanceCount`) counts them, and the `capacity-reservation-id`
//!   filter selects exactly those instances;
//! * a cancel "releases the reserved capacity, and changes the Capacity Reservation's state
//!   to `cancelled`" (`CancelCapacityReservation`) — a state in which "the reserved capacity
//!   is no longer available for your use" (`CapacityReservation$State`) — so the whole
//!   reserved capacity is remaining again, no allocation and no instance usage is reported,
//!   the instances keep running ("instances running in the reserved capacity continue running
//!   until you stop them") attributed to no reservation while keeping the specification their
//!   launch asked for, a fresh launch that targets the released reservation is refused, and a
//!   second cancel is answered.
//!
//! The rows differ along what the rule generalises over: the Region the lifecycle runs in,
//! the instance type the capacity is reserved for, how wide the reservation is, how much of
//! it is taken, and whether the seats are taken by one launch or by several. The zone of each
//! row is not written here — it is the first zone of that Region that OFFERS the type, as
//! `DescribeInstanceTypeOfferings` reports it, the way a capacity-aware client picks one.
//!
//! The sibling suites assert single steps of this lifecycle for one shape of reservation —
//! [`super::cancelled_capacity_reservation_releases_its_seats`] the release, and
//! [`super::capacity_reservation_seats`] one occupied seat. This suite asserts that the
//! lifecycle as a whole CONVERGES: that each state a client waits for is reached, so none of
//! its waits runs forever.

use std::collections::BTreeSet;

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, elements, error_code, filters, indexed, unescaped};
use super::rbin_retention_rules::poll_until;
use super::wire::{child, child_text, document, param, set_items, Param};

/// The platform the reservations below reserve capacity under, from the modelled
/// `CapacityReservationInstancePlatform` catalog
/// (`smithy_query(query="shape",shape="CapacityReservationInstancePlatform")`).
const LINUX: &str = "Linux/UNIX";

/// The matching criteria a reservation only a launch that NAMES it may use is created with,
/// from the modelled `InstanceMatchCriteria` catalog
/// (`smithy_query(query="shape",shape="InstanceMatchCriteria")`).
const TARGETED: &str = "targeted";

/// The `AllocationType` an allocation of capacity that is IN USE carries: "`used` indicates
/// that the instance capacity is in use by instances that are running in the Capacity
/// Reservation" (`CapacityAllocation$AllocationType`).
const USED: &str = "used";

/// One row of the lifecycle: where it runs, what capacity it reserves, and how the seats of
/// that capacity are taken.
struct Row {
    case: &'static str,
    region: &'static str,
    instance_type: &'static str,
    /// How many instances the reservation reserves capacity for
    /// (`CapacityReservation$TotalInstanceCount`).
    reserved: i64,
    /// The size of each successive launch into the reservation, so a row can take its seats
    /// in one launch or in several.
    launches: &'static [i64],
}

/// The rows the rule is asserted over.
const ROWS: &[Row] = &[
    Row {
        case: "one seat of a one-seat burstable reservation, taken by a single launch",
        region: "us-east-1",
        instance_type: "t3.micro",
        reserved: 1,
        launches: &[1],
    },
    Row {
        case: "two seats of a three-seat general-purpose reservation, taken by one launch of \
               two instances",
        region: "us-west-2",
        instance_type: "m5.xlarge",
        reserved: 3,
        launches: &[2],
    },
    Row {
        case: "both seats of a two-seat burstable reservation, taken by two launches of one",
        region: "eu-west-1",
        instance_type: "t3.small",
        reserved: 2,
        launches: &[1, 1],
    },
];

/// An AMI of the published catalog a fresh account can already see, read out of the service's
/// own state: a launch names an image the account can resolve, so no id is invented here.
fn catalog_image() -> String {
    let state = ec2::state::ComAmazonawsEc2Amazonec2State::default();
    state
        .images
        .iter()
        .find(|(_, image)| image.platform.is_none())
        .map(|(image_id, _)| image_id.clone())
        .expect("a fresh account must publish a Linux AMI")
}

/// One `action` call signed for `region` that has to succeed, and the body it answered.
async fn ok(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: &[Param],
) -> String {
    let (status, body) = super::ec2_query::call(router, region, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The first Availability Zone of `region` that OFFERS `instance_type`, as
/// `DescribeInstanceTypeOfferings` reports it.
///
/// AWS does not offer every instance type in every zone, so a client that reserves capacity
/// for a type enumerates the offerings and reserves in a zone that has it; this suite does
/// the same rather than naming a zone of its own.
async fn zone_offering(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    instance_type: &str,
) -> String {
    let mut params = vec![param("LocationType", "availability-zone")];
    params.extend(filters(&[("instance-type", &[instance_type])]));
    let body = ok(
        case,
        router,
        region,
        "DescribeInstanceTypeOfferings",
        &params,
    )
    .await;
    let offered: BTreeSet<String> = elements(&body, "location").into_iter().collect();
    offered.into_iter().next().unwrap_or_else(|| {
        panic!("case {case:?}: no zone of {region} offers {instance_type}, got {body}")
    })
}

/// What `DescribeCapacityReservations` reports for one reservation: who holds it, the state
/// it is in, the capacity it reserved, the capacity still available and the allocations of
/// the capacity in use.
#[derive(Debug, PartialEq, Eq)]
struct Reported {
    owner: String,
    state: String,
    total: i64,
    available: i64,
    allocations: Vec<(String, i64)>,
}

/// What `DescribeCapacityReservations` reports for the one reservation `id` names.
async fn reported(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    id: &str,
) -> Reported {
    let body = ok(
        case,
        router,
        region,
        "DescribeCapacityReservations",
        &indexed("CapacityReservationId", &[id]),
    )
    .await;
    let parsed = document(case, &body);
    let item = parsed
        .descendants()
        .find(|node| node.is_element() && child(*node, "capacityReservationId").is_some())
        .unwrap_or_else(|| panic!("case {case:?}: no reservation reported, got {body}"));
    Reported {
        owner: child_text(item, "ownerId").unwrap_or_default(),
        state: child_text(item, "state").unwrap_or_default(),
        total: counted(case, item, "totalInstanceCount", &body),
        available: counted(case, item, "availableInstanceCount", &body),
        allocations: set_items(item, "capacityAllocationSet")
            .into_iter()
            .map(|allocation| {
                (
                    child_text(allocation, "allocationType").unwrap_or_default(),
                    child_text(allocation, "count")
                        .and_then(|count| count.parse().ok())
                        .unwrap_or_default(),
                )
            })
            .collect(),
    }
}

/// The number `node` carries under `name`, which it has to carry.
fn counted(case: &str, node: roxmltree::Node<'_, '_>, name: &str, body: &str) -> i64 {
    child_text(node, name)
        .unwrap_or_else(|| panic!("case {case:?}: expected <{name}>, got {body}"))
        .parse()
        .unwrap_or_else(|_| panic!("case {case:?}: <{name}> must be a number, got {body}"))
}

/// What `GetCapacityReservationUsage` reports: the state and counts of the reservation, and
/// the per-account usage of it.
#[derive(Debug, PartialEq, Eq)]
struct Usage {
    state: String,
    total: i64,
    available: i64,
    usages: Vec<(String, i64)>,
}

/// The usage report of the reservation `id` names.
async fn usage(case: &str, router: &MultiServiceRouter, region: &str, id: &str) -> Usage {
    let body = ok(
        case,
        router,
        region,
        "GetCapacityReservationUsage",
        &[param("CapacityReservationId", id)],
    )
    .await;
    let parsed = document(case, &body);
    let root = parsed.root_element();
    Usage {
        state: child_text(root, "state").unwrap_or_default(),
        total: counted(case, root, "totalInstanceCount", &body),
        available: counted(case, root, "availableInstanceCount", &body),
        usages: set_items(root, "instanceUsageSet")
            .into_iter()
            .map(|entry| {
                (
                    child_text(entry, "accountId").unwrap_or_default(),
                    child_text(entry, "usedInstanceCount")
                        .and_then(|count| count.parse().ok())
                        .unwrap_or_default(),
                )
            })
            .collect(),
    }
}

/// What `DescribeInstances` reports for one instance: the state it is in, the reservation it
/// RUNS IN (`Instance$CapacityReservationId`) and the reservation its launch asked for
/// (`Instance$CapacityReservationSpecification`).
#[derive(Debug, PartialEq, Eq)]
struct Launched {
    instance_id: String,
    state: String,
    runs_in: Option<String>,
    asked_for: Option<String>,
}

/// Every instance `params` selects, as `DescribeInstances` reports it, ordered by instance id
/// so a case compares sets rather than the order one read happened to use.
async fn described(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    params: &[Param],
) -> Vec<Launched> {
    let body = ok(case, router, region, "DescribeInstances", params).await;
    instances_in(case, &body)
}

/// Every instance one response reports — the items that carry an instance id and the state
/// that instance is in — ordered by instance id. Read off the item rather than off the body,
/// so an element a nested shape spells the same way is never mistaken for the instance's own.
fn instances_in(case: &str, body: &str) -> Vec<Launched> {
    let parsed = document(case, body);
    let mut instances: Vec<Launched> = parsed
        .descendants()
        .filter(|node| {
            node.is_element()
                && child(*node, "instanceId").is_some()
                && child(*node, "instanceState").is_some()
        })
        .map(|item| Launched {
            instance_id: child_text(item, "instanceId").unwrap_or_default(),
            state: child(item, "instanceState")
                .and_then(|state| child_text(state, "name"))
                .unwrap_or_default(),
            runs_in: child_text(item, "capacityReservationId"),
            asked_for: child(item, "capacityReservationSpecification")
                .and_then(|specification| child(specification, "capacityReservationTarget"))
                .and_then(|target| child_text(target, "capacityReservationId")),
        })
        .collect();
    instances.sort_by(|left, right| left.instance_id.cmp(&right.instance_id));
    instances
}

/// The form fields of a launch of `count` instances of `instance_type` into `zone` that
/// TARGETS the reservation `id` names.
fn targeted_launch(
    image_id: &str,
    instance_type: &str,
    zone: &str,
    count: i64,
    id: &str,
) -> Vec<Param> {
    vec![
        param("ImageId", image_id),
        param("InstanceType", instance_type),
        param("Placement.AvailabilityZone", zone),
        param("MinCount", &count.to_string()),
        param("MaxCount", &count.to_string()),
        param(
            "CapacityReservationSpecification.CapacityReservationTarget.CapacityReservationId",
            id,
        ),
    ]
}

/// Cancel the reservation `id` names, which has to answer `true`: "returns `true` if the
/// request succeeds; otherwise, it returns an error"
/// (`CancelCapacityReservationResult$Return`).
async fn cancel(case: &str, router: &MultiServiceRouter, region: &str, id: &str) {
    let body = ok(
        case,
        router,
        region,
        "CancelCapacityReservation",
        &[param("CapacityReservationId", id)],
    )
    .await;
    assert_eq!(
        element(&body, "return").as_deref(),
        Some("true"),
        "case {case:?}: the cancel of {id} must answer true, got {body}"
    );
}

#[tokio::test]
async fn the_consumption_lifecycle_of_a_capacity_reservation_settles_at_every_step() {
    let account = engine::emulator_account_id().to_string();
    let image_id = catalog_image();

    for row in ROWS {
        let case = row.case;
        let region = row.region;
        let (router, _engine) = super::ec2_query::emulator();
        let zone = zone_offering(case, &router, region, row.instance_type).await;
        let taken: i64 = row.launches.iter().sum();
        assert!(
            taken <= row.reserved,
            "case {case:?}: the row must not launch more than the {reserved} it reserves",
            reserved = row.reserved
        );

        // STEP 1 — the reservation. Capacity reserved for immediate use is usable as soon as
        // the request is accepted, so the state a client polls for is the one it is already
        // in, and the poll below terminates on the first read.
        let body = ok(
            case,
            &router,
            region,
            "CreateCapacityReservation",
            &[
                param("InstanceType", row.instance_type),
                param("InstancePlatform", LINUX),
                param("AvailabilityZone", &zone),
                param("InstanceCount", &row.reserved.to_string()),
                param("InstanceMatchCriteria", TARGETED),
            ],
        )
        .await;
        let reservation = element(&body, "capacityReservationId").unwrap_or_else(|| {
            panic!("case {case:?}: the create must report the reservation it minted, got {body}")
        });
        poll_until(case, "the reservation to report itself active", || {
            let reservation = reservation.clone();
            let router = &router;
            async move { reported(case, router, region, &reservation).await.state == "active" }
        })
        .await;
        let empty = reported(case, &router, region, &reservation).await;
        assert_eq!(
            empty,
            Reported {
                owner: account.clone(),
                state: "active".to_string(),
                total: row.reserved,
                available: row.reserved,
                allocations: Vec::new(),
            },
            "case {case:?}: a reservation nothing has launched into must report its whole \
             capacity available, got {empty:?}"
        );

        // STEP 2 — the launches into it. Each one is answered with the instances it minted,
        // every one of them `pending`, and the clock owes them `running`.
        let mut launched: Vec<String> = Vec::new();
        for count in row.launches {
            let body = ok(
                case,
                &router,
                region,
                "RunInstances",
                &targeted_launch(&image_id, row.instance_type, &zone, *count, &reservation),
            )
            .await;
            let minted = instances_in(case, &body);
            assert_eq!(
                minted.len(),
                usize::try_from(*count).unwrap_or_default(),
                "case {case:?}: a launch of {count} must mint {count} instances, got {body}"
            );
            assert!(
                minted.iter().all(|instance| instance.state == "pending"),
                "case {case:?}: a launch must answer the instances it minted as pending, got \
                 {minted:?}"
            );
            launched.extend(minted.into_iter().map(|instance| instance.instance_id));
        }
        launched.sort();

        // STEP 3 — the instances reach `running`: the move the clock owed them, which a
        // client waits for by looking again.
        let selected: Vec<&str> = launched.iter().map(String::as_str).collect();
        let selector = indexed("InstanceId", &selected);
        poll_until(case, "every launched instance to report itself running", || {
            let selector = selector.clone();
            let router = &router;
            async move {
                described(case, router, region, &selector)
                    .await
                    .iter()
                    .all(|instance| instance.state == "running")
            }
        })
        .await;

        // STEP 4 — the occupancy the reservation reports: the seats the launches took are
        // gone from the remaining capacity and reported as capacity in use.
        let held = reported(case, &router, region, &reservation).await;
        assert_eq!(
            held,
            Reported {
                owner: account.clone(),
                state: "active".to_string(),
                total: row.reserved,
                available: row.reserved - taken,
                allocations: vec![(USED.to_string(), taken)],
            },
            "case {case:?}: {taken} instances running in the reservation must hold {taken} of \
             its {reserved} seats, got {held:?}",
            reserved = row.reserved
        );
        let held_usage = usage(case, &router, region, &reservation).await;
        assert_eq!(
            held_usage,
            Usage {
                state: "active".to_string(),
                total: row.reserved,
                available: row.reserved - taken,
                usages: vec![(account.clone(), taken)],
            },
            "case {case:?}: the usage report must count the {taken} instances of the account \
             that launched them, got {held_usage:?}"
        );
        let by_reservation = filters(&[("capacity-reservation-id", &[reservation.as_str()])]);
        let filtered = described(case, &router, region, &by_reservation).await;
        assert_eq!(
            filtered
                .iter()
                .map(|instance| instance.instance_id.clone())
                .collect::<Vec<String>>(),
            launched,
            "case {case:?}: the capacity-reservation-id filter must select exactly the \
             instances launched into {reservation}, got {filtered:?}"
        );

        // STEP 5 — the cancel underneath them, and the release it settles into.
        cancel(case, &router, region, &reservation).await;
        poll_until(case, "the reservation to report itself cancelled", || {
            let reservation = reservation.clone();
            let router = &router;
            async move {
                reported(case, router, region, &reservation).await.state == "cancelled"
            }
        })
        .await;
        let released = reported(case, &router, region, &reservation).await;
        assert_eq!(
            released,
            Reported {
                owner: account.clone(),
                state: "cancelled".to_string(),
                total: row.reserved,
                available: row.reserved,
                allocations: Vec::new(),
            },
            "case {case:?}: a cancelled reservation must report every seat it held as \
             available again and no capacity in use, got {released:?}"
        );
        let released_usage = usage(case, &router, region, &reservation).await;
        assert_eq!(
            released_usage,
            Usage {
                state: "cancelled".to_string(),
                total: row.reserved,
                available: row.reserved,
                usages: Vec::new(),
            },
            "case {case:?}: a cancelled reservation must report no instance usage at all, got \
             {released_usage:?}"
        );

        // STEP 6 — the instances outlive the reservation they ran in, attributed to none of
        // it, while keeping the specification their launch asked for.
        let surviving = described(case, &router, region, &selector).await;
        let expected: Vec<Launched> = launched
            .iter()
            .map(|instance_id| Launched {
                instance_id: instance_id.clone(),
                state: "running".to_string(),
                runs_in: None,
                asked_for: Some(reservation.clone()),
            })
            .collect();
        assert_eq!(
            surviving, expected,
            "case {case:?}: every instance must keep running in no reservation while still \
             reporting the one it targeted, got {surviving:?}"
        );
        let unfiltered = described(case, &router, region, &by_reservation).await;
        assert!(
            unfiltered.is_empty(),
            "case {case:?}: no instance runs in a cancelled reservation, so the \
             capacity-reservation-id filter must select none, got {unfiltered:?}"
        );

        // STEP 7 — the released capacity cannot be launched into, and the cancel is answered
        // again for a reservation already where it would put it.
        let (status, refusal) = super::ec2_query::call(
            &router,
            region,
            "RunInstances",
            &targeted_launch(&image_id, row.instance_type, &zone, 1, &reservation),
        )
        .await;
        assert_eq!(
            (status, error_code(&refusal).as_str()),
            (400, ec2::state::INVALID_PARAMETER_VALUE),
            "case {case:?}: a launch into the released reservation must be refused, got \
             {status} with body {refusal}"
        );
        let sentence = unescaped(&element(&refusal, "Message").unwrap_or_default());
        assert!(
            sentence.contains(&reservation) && sentence.contains("cancelled"),
            "case {case:?}: the refusal must name {reservation} and the state it is in, got \
             {sentence:?}"
        );
        let after = described(case, &router, region, &[]).await;
        assert_eq!(
            after.len(),
            launched.len(),
            "case {case:?}: the refused launch must mint nothing, got {after:?}"
        );
        cancel(case, &router, region, &reservation).await;
        let twice = reported(case, &router, region, &reservation).await;
        assert_eq!(
            twice, released,
            "case {case:?}: a second cancel must leave the reservation where the first one \
             put it, got {twice:?}"
        );
    }
}
