// SPDX-License-Identifier: CC0-1.0

//! The inventory scan a client runs over an estate of managed hosts: a host whose instance
//! profile's role carries no `AmazonSSMManagedInstanceCore` is absent from the managed-node
//! list and from the `AWS:InstanceInformation` inventory for as long as the role carries
//! nothing, and joins both once the policy is attached and the machine is power-cycled —
//! while the host whose role carried the policy all along stays listed throughout.
//!
//! RULE under test: whether Systems Manager reports an Amazon EC2 instance as a managed node,
//! and carries its inventory row, is re-decided on EVERY read from what the role of the
//! instance profile the machine carries is allowed at that moment — so the answer for one
//! host is stable across repeated reads while nothing about its role changes, changes for
//! that host as soon as its role is allowed the registration call, and says nothing about any
//! other host's. Neither the published image family the host was launched from nor the power
//! cycle a client performs to make the agent pick fresh credentials up enters that decision.
//!
//! The scan's premise is read first: the Region's Default Host Management Configuration names
//! no role (`GetServiceSetting` reports the unconfigured sentinel), so the only credential
//! either host's agent has is its own instance profile's role —
//! `tests/all/default_host_management_nodes.rs` is the table for the other half of that, where
//! the Region DOES name one.
//!
//! The rows differ along what the rule generalises over: whether the role carries the policy
//! at launch, and the published Amazon Linux family the host was launched from. The absence is
//! asserted on a SET of consecutive reads rather than on one, because what the scan relies on
//! is that reading the inventory neither registers nor withdraws anything.
//!
//! Nothing here waits a fixed time and nothing asserts on elapsed time: every span another
//! component's clock owes is a stored due instant, so each step looks again until the
//! condition holds or a generous deadline passes. The hosts that must not be reported are
//! launched BEFORE the ones that must, so that by the time the first registration has been
//! observed every earlier host's own span has passed too.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ec2_managed_node_registration::{
    create_profile, element, emulator, iam_ok, image_id, inventory, Grant, Profile,
    AL2023_PARAMETER, DEADLINE, EC2_PRINCIPAL, POLL_PAUSE, SSM_CORE_POLICY,
};
use crate::parameter_store::{call_in_region, REGION};
use crate::ssm_core_policy_repair::{
    assert_online, ec2_ok, launch, public_subnet, reported_when_registered, rows_for,
    AL2_PARAMETER,
};

/// The `SettingId` the Region's Default Host Management Configuration lives under, which the
/// scan reads before it trusts the absence of a host to be about that host's own role.
const ROLE_SETTING_ID: &str = "/ssm/managed-instance/default-ec2-instance-management-role";

/// The value that setting holds while the account has named no role.
const UNSET_VALUE: &str = "$None";

/// The Amazon EC2 instance state a stop settles at (`InstanceState$Name`).
const INSTANCE_STATE_STOPPED: &str = "stopped";

/// How many consecutive reads the absence window holds open.
///
/// A count rather than a duration: what the scan relies on is that reading the inventory
/// changes nothing, so the window is a number of look-agains and no assertion is made about
/// how long they take.
const ABSENCE_READS: usize = 5;

/// One pair of hosts of the table: the published parameter their image is resolved through and
/// the two instance profiles they run as.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// The public parameter the image both hosts are launched from is resolved through.
    parameter: &'static str,
    /// The profile whose role carries the policy from the start.
    privileged: &'static str,
    /// The profile whose role carries nothing until the scan repairs it.
    starved: &'static str,
}

/// The rows: one pair per published Amazon Linux family.
const ROWS: &[Row] = &[
    Row {
        case: "an Amazon Linux 2 pair",
        parameter: AL2_PARAMETER,
        privileged: "scan-privileged-al2",
        starved: "scan-starved-al2",
    },
    Row {
        case: "an Amazon Linux 2023 pair",
        parameter: AL2023_PARAMETER,
        privileged: "scan-privileged-al2023",
        starved: "scan-starved-al2023",
    },
];

/// What `GetServiceSetting` reports the default host management configuration holds.
async fn configured_default_host_role(router: &MultiServiceRouter, case: &str) -> String {
    let (status, body) = call_in_region(
        router,
        REGION,
        "GetServiceSetting",
        &json!({ "SettingId": ROLE_SETTING_ID }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetServiceSetting must be served, got {status} with {body}"
    );
    body["ServiceSetting"]["SettingValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The `InstanceState$Name` Amazon EC2 reports for `instance_id`.
async fn instance_state(router: &MultiServiceRouter, case: &str, instance_id: &str) -> String {
    let body = ec2_ok(
        router,
        case,
        "DescribeInstances",
        &[("InstanceId.1", instance_id)],
    )
    .await;
    let open = "<instanceState>";
    let start = body
        .find(open)
        .unwrap_or_else(|| panic!("case {case:?}: DescribeInstances reports a state: {body}"))
        + open.len();
    element(&body[start..], "name")
        .unwrap_or_else(|| panic!("case {case:?}: DescribeInstances reports a state name: {body}"))
}

/// Look again until Amazon EC2 holds `instance_id` stopped, which is what a client's
/// `instance_stopped` waiter waits for before it starts the machine again.
async fn when_stopped(router: &MultiServiceRouter, case: &str, instance_id: &str) {
    let until = Instant::now() + DEADLINE;
    loop {
        let state = instance_state(router, case, instance_id).await;
        if state == INSTANCE_STATE_STOPPED {
            return;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected {instance_id} to reach {INSTANCE_STATE_STOPPED}, and it \
             reports {state:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Assert the inventory this service serves carries `instance_id`'s own row.
async fn assert_inventory_carries(router: &MultiServiceRouter, case: &str, instance_id: &str) {
    let carried = inventory(router, REGION, instance_id).await;
    let row: Value = carried.unwrap_or_else(|| {
        panic!("case {case:?}: expected inventory to carry {instance_id}, and it carried none")
    });
    assert_eq!(
        row["InstanceId"].as_str(),
        Some(instance_id),
        "case {case:?}: expected the inventory row to be {instance_id}'s, got {row}"
    );
}

/// RULE: the managed-node list and the inventory projection of it omit a host for as long as
/// its instance profile's role is allowed nothing and hold it once that role is allowed the
/// registration call — one host's answer saying nothing about another's.
#[tokio::test]
async fn the_inventory_scan_omits_a_host_until_its_profile_role_carries_the_core_policy() {
    let router = emulator();
    let subnet = public_subnet(&router).await;

    // The premise the scan reads before it trusts an absence: the Region names no role for its
    // instances, so each host's own instance profile is the only credential its agent has.
    let premise = "the scan's premise";
    let configured = configured_default_host_role(&router, premise).await;
    assert_eq!(
        configured, UNSET_VALUE,
        "case {premise:?}: expected the Region to name no default host management role, and \
         GetServiceSetting reports {configured:?}"
    );

    // One pair of profiles per row: the privileged role carries the AWS-managed policy a client
    // attaches for this, the starved one carries nothing at all.
    for row in ROWS {
        for (profile, grant) in [
            (row.privileged, Grant::AwsManaged),
            (row.starved, Grant::None),
        ] {
            create_profile(
                &router,
                &Profile {
                    name: profile,
                    trusts: EC2_PRINCIPAL,
                    grant,
                },
            )
            .await;
        }
    }

    // Every starved host is launched before every privileged one, so observing the first
    // registration proves each starved host's own span has passed.
    let mut starved: Vec<(Row, String)> = Vec::new();
    let mut privileged: Vec<(Row, String)> = Vec::new();
    for row in ROWS {
        let image = image_id(&router, row.parameter).await;
        starved.push((
            *row,
            launch(&router, row.case, &subnet, &image, row.starved).await,
        ));
    }
    for row in ROWS {
        let image = image_id(&router, row.parameter).await;
        privileged.push((
            *row,
            launch(&router, row.case, &subnet, &image, row.privileged).await,
        ));
    }

    // The privileged hosts register and report their agent as reporting, and their inventory
    // rows are there with them.
    for (row, instance) in &privileged {
        let reported = reported_when_registered(&router, row.case, instance).await;
        assert_online(row.case, instance, &reported);
        assert_inventory_carries(&router, row.case, instance).await;
    }

    // The absence window: over consecutive reads, every starved host is absent from both
    // readers while every privileged host stays listed — reading the inventory neither
    // registers nor withdraws anything.
    for read in 1..=ABSENCE_READS {
        for (row, instance) in &starved {
            let reported = rows_for(&router, instance).await;
            assert!(
                reported.is_empty(),
                "case {:?}: expected read {read} of {ABSENCE_READS} to report no node for \
                 {instance} while its role carries nothing, got {reported:?}",
                row.case
            );
            let carried = inventory(&router, REGION, instance).await;
            assert!(
                carried.is_none(),
                "case {:?}: expected read {read} of {ABSENCE_READS} to carry no inventory row \
                 for {instance}, got {carried:?}",
                row.case
            );
        }
        for (row, instance) in &privileged {
            let reported = rows_for(&router, instance).await;
            assert_eq!(
                reported.len(),
                1,
                "case {:?}: expected read {read} of {ABSENCE_READS} to keep reporting \
                 {instance}, got {reported:?}",
                row.case
            );
            assert_online(row.case, instance, &reported[0]);
        }
    }

    // The repair: the policy reaches the starved role and the machine is power-cycled, which is
    // what a client does to make the agent pick the fresh credentials up.
    for (row, instance) in &starved {
        iam_ok(
            &router,
            row.case,
            "AttachRolePolicy",
            &[("RoleName", row.starved), ("PolicyArn", SSM_CORE_POLICY)],
        )
        .await;
        ec2_ok(
            &router,
            row.case,
            "StopInstances",
            &[("InstanceId.1", instance.as_str())],
        )
        .await;
        when_stopped(&router, row.case, instance).await;
        ec2_ok(
            &router,
            row.case,
            "StartInstances",
            &[("InstanceId.1", instance.as_str())],
        )
        .await;
    }

    // Each repaired host is reported, reporting its agent as reporting and its own role, and
    // carries its inventory row.
    for (row, instance) in &starved {
        let reported = reported_when_registered(&router, row.case, instance).await;
        assert_online(row.case, instance, &reported);
        assert_eq!(
            reported["IamRole"].as_str(),
            Some(row.starved),
            "case {:?}: expected {instance} to report the role its profile carries, got \
             {reported}",
            row.case
        );
        assert_inventory_carries(&router, row.case, instance).await;
    }

    // And the hosts that were privileged all along are still the nodes they registered as:
    // repairing one host neither registers nor withdraws another.
    for (row, instance) in &privileged {
        let reported = rows_for(&router, instance).await;
        assert_eq!(
            reported.len(),
            1,
            "case {:?}: expected {instance} to stay reported as exactly one node, got \
             {reported:?}",
            row.case
        );
        assert_online(row.case, instance, &reported[0]);
    }
}
