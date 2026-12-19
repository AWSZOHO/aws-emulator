// SPDX-License-Identifier: CC0-1.0

//! The registration floor of an `ec2` scalable target: a Spot Fleet request's target capacity.
//!
//! "`ec2:spot-fleet-request:TargetCapacity` - The target capacity of a Spot Fleet"
//! (`RegisterScalableTarget$ScalableDimension`), so the capacity such a target scales is the
//! fleet's own `TargetCapacity` — which makes the registration's window enforcement a change to
//! that fleet: "Application Auto Scaling retrieves the current capacity of the resource. If
//! it's below the minimum capacity or above the maximum capacity, Application Auto Scaling
//! adjusts the capacity of the scalable target to place it within these bounds, even if you
//! don't include the MinCapacity or MaxCapacity request parameters."
//!
//! The movement is recorded as the scaling activity this service reports for every capacity
//! movement: caused by the bound that was set, and describing the capacity it set.
//!
//! The rows span the three positions a fleet's capacity can be in against a registered window —
//! below its floor, inside it and above its ceiling — so the rule is asserted about the window
//! rather than about one floor.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::emulator::{error_message, Emulator, ACCOUNT};

/// The dimension an `ec2` scalable target scales.
const DIMENSION: &str = "ec2:spot-fleet-request:TargetCapacity";

/// The role a Spot Fleet request is placed through, in this emulator's own account.
fn fleet_role() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{FLEET_ROLE_NAME}")
}

/// The name that role is held under in IAM.
const FLEET_ROLE_NAME: &str = "aws-ec2-spot-fleet-tagging-role";

/// The service principal the Spot Fleet service assumes a fleet role as.
const SPOT_FLEET_PRINCIPAL: &str = "spotfleet.amazonaws.com";

/// Create the fleet role in IAM, with a trust policy that admits the Spot Fleet service: a
/// fleet acts UNDER that role, so Amazon EC2 refuses a request naming one this account does
/// not hold.
async fn given_fleet_role(emulator: &Emulator, case: &str) {
    let document = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"Service":"{SPOT_FLEET_PRINCIPAL}"}},"Action":"sts:AssumeRole"}}]}}"#
    );
    let (status, body) = emulator
        .call_iam(
            "CreateRole",
            &[
                ("RoleName", FLEET_ROLE_NAME),
                ("AssumeRolePolicyDocument", document.as_str()),
            ],
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected IAM to create the fleet role, got {status} with {body}"
    );
}

/// How long a poll waits for a change the clock owes, which it looks for rather than sleeps
/// through. Generous: it bounds a loop that exits as soon as the condition holds.
const POLL_DEADLINE: Duration = Duration::from_secs(30);

/// How long one look at the fleet waits before the next.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The text of the FIRST `<name>` element of an `ec2Query` response. The reading itself is the
/// harness's ([`super::emulator::xml_element`]).
fn element(xml: &str, name: &str) -> String {
    super::emulator::xml_element(xml, name)
        .unwrap_or_else(|| panic!("expected a <{name}> in {xml}"))
}

/// One Amazon EC2 call that must succeed, answering its XML body.
async fn ec2(emulator: &Emulator, case: &str, action: &str, params: &[(&str, &str)]) -> String {
    let (status, body) = emulator.call_ec2(action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Amazon EC2 to answer 200 to {action}, got {status} with {body}"
    );
    body
}

/// An AMI the account can resolve, read out of Amazon EC2's own published catalog: a launch
/// specification has to name an image that exists, so the suite asks for one rather than
/// inventing an id.
async fn catalog_image(emulator: &Emulator) -> String {
    let listed = ec2(emulator, "the image catalog", "DescribeImages", &[]).await;
    element(&listed, "imageId")
}

/// Request a Spot Fleet of `target_capacity` units and answer its request id.
async fn given_spot_fleet(emulator: &Emulator, case: &str, target_capacity: i64) -> String {
    given_fleet_role(emulator, case).await;
    let image = catalog_image(emulator).await;
    let capacity = target_capacity.to_string();
    let requested = ec2(
        emulator,
        case,
        "RequestSpotFleet",
        &[
            ("SpotFleetRequestConfig.IamFleetRole", &fleet_role()),
            ("SpotFleetRequestConfig.TargetCapacity", &capacity),
            ("SpotFleetRequestConfig.LaunchSpecifications.1.ImageId", &image),
        ],
    )
    .await;
    element(&requested, "spotFleetRequestId")
}

/// The `TargetCapacity` Amazon EC2 reports for `request_id` right now.
async fn fleet_target_capacity(emulator: &Emulator, case: &str, request_id: &str) -> i64 {
    let described = ec2(
        emulator,
        case,
        "DescribeSpotFleetRequests",
        &[("SpotFleetRequestId.1", request_id)],
    )
    .await;
    element(&described, "targetCapacity")
        .parse()
        .unwrap_or_else(|_| panic!("case {case:?}: expected a whole targetCapacity in {described}"))
}

/// Look at the fleet until it reports `wanted`, or the deadline passes — the CONDITION rather
/// than a fixed wait, since the delivery of a capacity movement is work the clock owes.
async fn fleet_reaches(emulator: &Emulator, case: &str, request_id: &str, wanted: i64) -> i64 {
    let started = Instant::now();
    let mut seen = fleet_target_capacity(emulator, case, request_id).await;
    while seen != wanted && started.elapsed() < POLL_DEADLINE {
        tokio::time::sleep(POLL_INTERVAL).await;
        seen = fleet_target_capacity(emulator, case, request_id).await;
    }
    seen
}

/// The scaling activities this service reports for an `ec2` target, as
/// `(Cause, Description, StatusCode)`.
async fn activities(emulator: &Emulator, case: &str, target: &Value) -> Vec<(String, String, String)> {
    let (status, body) = emulator
        .call("DescribeScalingActivities", target.clone())
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeScalingActivities to answer 200, got {status} {body:?}"
    );
    body["ScalingActivities"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|activity| {
            (
                activity["Cause"].as_str().unwrap_or_default().to_string(),
                activity["Description"].as_str().unwrap_or_default().to_string(),
                activity["StatusCode"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// One row: the capacity the fleet is requested at, the window it is registered with, and the
/// capacity the registration leaves it at.
struct FloorRow {
    case: &'static str,
    requested: i64,
    min_capacity: i64,
    max_capacity: i64,
    /// The capacity the fleet holds once the registration has been enforced.
    settled: i64,
    /// The bound the movement enforced, for a row whose capacity moved: "minimum" or
    /// "maximum" ([`crate::state`]'s own enforcement nouns), or `None` for a row inside its
    /// window.
    bound: Option<&'static str>,
}

/// The table: a fleet below its floor, one inside its window and one above its ceiling.
const FLOOR_TABLE: &[FloorRow] = &[
    FloorRow {
        case: "a fleet holding nothing under a floor of one",
        requested: 0,
        min_capacity: 1,
        max_capacity: 4,
        settled: 1,
        bound: Some("minimum"),
    },
    FloorRow {
        case: "a fleet under a higher floor",
        requested: 1,
        min_capacity: 3,
        max_capacity: 6,
        settled: 3,
        bound: Some("minimum"),
    },
    FloorRow {
        case: "a fleet already inside its window",
        requested: 2,
        min_capacity: 1,
        max_capacity: 4,
        settled: 2,
        bound: None,
    },
    FloorRow {
        case: "a fleet above its ceiling",
        requested: 4,
        min_capacity: 1,
        max_capacity: 2,
        settled: 2,
        bound: Some("maximum"),
    },
];

#[tokio::test]
async fn registering_a_spot_fleet_target_places_the_fleet_inside_its_window() {
    for row in FLOOR_TABLE {
        let case = row.case;
        let emulator = Emulator::with_ec2();
        let request_id = given_spot_fleet(&emulator, case, row.requested).await;
        let resource_id = format!("spot-fleet-request/{request_id}");
        let target = json!({
            "ServiceNamespace": "ec2",
            "ResourceId": resource_id,
            "ScalableDimension": DIMENSION,
        });

        let mut registration = target.clone();
        registration["MinCapacity"] = json!(row.min_capacity);
        registration["MaxCapacity"] = json!(row.max_capacity);
        let (status, body) = emulator
            .call("RegisterScalableTarget", registration)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected RegisterScalableTarget to answer 200, got {status} {body:?}"
        );

        // The fleet itself is what carries the capacity, so it is read back in Amazon EC2.
        let settled = fleet_reaches(&emulator, case, &request_id, row.settled).await;
        assert_eq!(
            settled, row.settled,
            "case {case:?}: expected the fleet to hold {} units, got {settled}",
            row.settled
        );

        // And the movement — only where there was one — is the single activity the ledger
        // holds for the target, caused by the bound that was set.
        let reported = activities(&emulator, case, &target).await;
        match row.bound {
            None => assert!(
                reported.is_empty(),
                "case {case:?}: expected a fleet inside its window to record no activity, got \
                 {reported:?}"
            ),
            Some(bound) => {
                let expected_cause = format!("{bound} capacity was set to {}", row.settled);
                let expected_description = format!("Setting target capacity to {}.", row.settled);
                assert_eq!(
                    reported.len(),
                    1,
                    "case {case:?}: expected exactly one scaling activity, got {reported:?}"
                );
                assert_eq!(
                    reported[0].0, expected_cause,
                    "case {case:?}: expected the cause {expected_cause:?}, got {:?}",
                    reported[0].0
                );
                assert_eq!(
                    reported[0].1, expected_description,
                    "case {case:?}: expected the description {expected_description:?}, got {:?}",
                    reported[0].1
                );
            }
        }

        // The scalable target reports the same capacity the fleet holds.
        let (status, body) = emulator
            .call(
                "DescribeScalableTargets",
                json!({"ServiceNamespace": "ec2", "ResourceIds": [target["ResourceId"]]}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeScalableTargets to answer 200, got {status} {body:?}"
        );
        let reported = body["ScalableTargets"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: expected the registered target to be reported, got {reported:?}"
        );
        assert_eq!(
            reported[0]["MinCapacity"].as_i64(),
            Some(row.min_capacity),
            "case {case:?}: expected the registered floor to be reported, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn registering_a_spot_fleet_request_amazon_ec2_does_not_hold_is_refused() {
    let emulator = Emulator::with_ec2();
    // A well-formed request id no fleet of the account is stored under: the mint counts from
    // one, so a high counter value names nothing.
    let resource_id = "spot-fleet-request/sfr-0000ffff-0000-0000-0000-00000000ffff";
    let (status, body) = emulator
        .call(
            "RegisterScalableTarget",
            json!({
                "ServiceNamespace": "ec2",
                "ResourceId": resource_id,
                "ScalableDimension": DIMENSION,
                "MinCapacity": 1,
                "MaxCapacity": 4,
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case \"an absent fleet\": expected HTTP 400, got {status} {body:?}"
    );
    let message = error_message(&body);
    let expected = format!("Spot fleet request doesn't exist: {resource_id}");
    assert_eq!(
        message, expected,
        "case \"an absent fleet\": expected {expected:?}, got {message:?}"
    );
}
