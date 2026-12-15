// SPDX-License-Identifier: CC0-1.0

//! What Systems Manager's TWO views of a managed node say once Amazon EC2 stops holding its
//! instance running.
//!
//! RULE under test: a node an Amazon EC2 instance registered follows that instance's
//! lifecycle, and the two views part company when it leaves the running states.
//! `DescribeInstanceInformation` "does not return information for nodes that are either
//! Stopped or Terminated", so such a node leaves that report and the ones still running stay;
//! `GetInventory` "includes managed node status, such as `Stopped` or `Terminated`", so the
//! node's `AWS:InstanceInformation` record SURVIVES and reports the state its instance
//! reached. What that surviving record carries is what the node still reports — its id and
//! that status — and none of the attributes a running agent collects from inside the guest, so
//! the node is counted under no aggregate over one of them while a query for its own record
//! still answers. An instance that runs again registers afresh and reports `Active` with its
//! own information back.
//!
//! The rows differ along what the rule generalises over: WHICH way the instance left the
//! running states (a stop and a terminate), the Windows Server release the node runs (2022 and
//! 2019) and the installation option of its image (Full and Core) — so the aggregate counts
//! more than one platform and the control that stays is a node of the same fleet rather than
//! the only other row.
//!
//! Every call goes through the wire a client uses — `awsJson1_1` for Systems Manager,
//! `ec2Query` for Amazon EC2, `awsQuery` for IAM — through the harness
//! `tests/all/ec2_managed_node_registration.rs` builds. Nothing reaches into a state struct,
//! and nothing waits a fixed time: every span here is a stored due instant, so each case LOOKS
//! AGAIN until the condition holds or that harness's generous deadline passes.

use std::collections::BTreeMap;
use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ec2_managed_node_registration::{
    create_profile, ec2, element, emulator, image_id, launch, node_when_registered, Grant,
    Profile, DEADLINE, EC2_PRINCIPAL, POLL_PAUSE,
};
use crate::parameter_store::{call_in_region, REGION};

/// The inventory type every managed node has by being registered.
const INVENTORY_TYPE: &str = "AWS:InstanceInformation";

/// The instance profile every instance of this suite launches with: a role Amazon EC2 may act
/// as carrying the AWS-managed policy a client attaches to let the agent register. Which
/// profiles let an instance register is the registration suite's own table; here every row
/// registers, so the rows differ in what happens to the instance afterwards.
const PROFILE: Profile = Profile {
    name: "node-lifecycle-views",
    trusts: EC2_PRINCIPAL,
    grant: Grant::AwsManaged,
};

/// The public parameter the Windows Server 2022 Desktop Experience image id is resolved
/// through.
const WINDOWS_2022_FULL: &str =
    "/aws/service/ami-windows-latest/Windows_Server-2022-English-Full-Base";

/// The same for the Server Core build of that release, so the fleet holds two nodes of one
/// platform.
const WINDOWS_2022_CORE: &str =
    "/aws/service/ami-windows-latest/Windows_Server-2022-English-Core-Base";

/// And for the previous release, so the platform aggregate has more than one row to count.
const WINDOWS_2019_FULL: &str =
    "/aws/service/ami-windows-latest/Windows_Server-2019-English-Full-Base";

/// The `PlatformName` the guest of a 2022 base image reports — the edition those images run,
/// read off the shared catalog of operating system releases rather than written here.
fn platform_name(image_name_release: &str) -> String {
    format!("Microsoft Windows Server {image_name_release} Datacenter")
}

/// The `InstanceStatus` a node whose instance is running reports.
const STATUS_ACTIVE: &str = "Active";

/// One Amazon EC2 call that must be served, as the body it answered.
async fn ec2_ok(router: &MultiServiceRouter, case: &str, action: &str, instance_id: &str) -> String {
    let (status, body) = ec2(router, REGION, action, &[("InstanceId.1", instance_id)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action}({instance_id}) must answer, got {status} with {body}"
    );
    body
}

/// The `instanceState/name` Amazon EC2 reports for `instance_id` — read out of the element
/// that carries it, so the state of the INSTANCE is never read off a member of the same name
/// somewhere else in the report.
async fn instance_state(router: &MultiServiceRouter, instance_id: &str) -> Option<String> {
    let body = ec2_ok(router, "the instance's own state", "DescribeInstances", instance_id).await;
    element(body.split("<instanceState>").nth(1)?, "name")
}

/// The `AWS:InstanceInformation` record `GetInventory` reports for `instance_id`, or `None`
/// when it reports none at all.
async fn record(router: &MultiServiceRouter, instance_id: &str) -> Option<Value> {
    let (status, body) = call_in_region(
        router,
        REGION,
        "GetInventory",
        &json!({
            "Filters": [{
                "Key": format!("{INVENTORY_TYPE}.InstanceId"),
                "Values": [instance_id],
            }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "GetInventory({instance_id}) must answer, got {status} with {body}"
    );
    body["Entities"]
        .as_array()
        .and_then(|entities| entities.first())
        .and_then(|entity| entity["Data"][INVENTORY_TYPE]["Content"].as_array())
        .and_then(|content| content.first().cloned())
}

/// The `InstanceStatus` that record reports, or `None` when there is no record or it carries
/// none.
async fn reported_status(router: &MultiServiceRouter, instance_id: &str) -> Option<String> {
    record(router, instance_id)
        .await
        .and_then(|held| held["InstanceStatus"].as_str().map(str::to_string))
}

/// The `PlatformName` -> `Count` map an aggregated `GetInventory` over `fleet` reports, with
/// `extra` filters beside the fleet's own.
async fn platform_counts(
    router: &MultiServiceRouter,
    fleet: &[String],
    extra: Vec<Value>,
) -> BTreeMap<String, i64> {
    let mut filters = vec![json!({
        "Key": format!("{INVENTORY_TYPE}.InstanceId"),
        "Values": fleet,
        "Type": "Equal",
    })];
    filters.extend(extra);
    let (status, body) = call_in_region(
        router,
        REGION,
        "GetInventory",
        &json!({
            "Filters": filters,
            "Aggregators": [{ "Expression": format!("{INVENTORY_TYPE}.PlatformName") }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "an aggregated GetInventory must answer, got {status} with {body}"
    );
    body["Entities"]
        .as_array()
        .and_then(|entities| entities.first())
        .and_then(|entity| entity["Data"][INVENTORY_TYPE]["Content"].as_array())
        .map(|content| {
            content
                .iter()
                .filter_map(|row| {
                    let name = row["PlatformName"].as_str()?.to_string();
                    let count = row["Count"].as_str()?.parse::<i64>().ok()?;
                    Some((name, count))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The ids `DescribeInstanceInformation` reports for `fleet`, in ascending order.
async fn registered_nodes(router: &MultiServiceRouter, fleet: &[String]) -> Vec<String> {
    let (status, body) = call_in_region(
        router,
        REGION,
        "DescribeInstanceInformation",
        &json!({ "Filters": [{ "Key": "InstanceIds", "Values": fleet }] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeInstanceInformation over the fleet must answer, got {status} with {body}"
    );
    let mut reported: Vec<String> = body["InstanceInformationList"]
        .as_array()
        .map(|nodes| {
            nodes
                .iter()
                .filter_map(|node| node["InstanceId"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    reported.sort();
    reported
}

/// Look again until `condition` holds of what `look` reports, or fail naming the case with the
/// last thing it reported.
async fn when<T, F, Fut, C>(case: &str, what: &str, mut look: F, condition: C) -> T
where
    T: std::fmt::Debug,
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = T>,
    C: Fn(&T) -> bool,
{
    let until = Instant::now() + DEADLINE;
    loop {
        let seen = look().await;
        if condition(&seen) {
            return seen;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected {what}, and the last answer was {seen:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Launch the fleet `images` names, with the shared profile, and wait for every one of its
/// instances to register — the state each case starts from.
async fn registered_fleet(router: &MultiServiceRouter, images: &[(&str, &str)]) -> Vec<String> {
    let mut launched = Vec::new();
    for (case, parameter) in images {
        let image = image_id(router, parameter).await;
        launched.push((*case, launch(router, case, REGION, &image, Some(PROFILE.name)).await));
    }
    for (case, instance_id) in &launched {
        let reported = node_when_registered(router, case, REGION, instance_id).await;
        assert_eq!(
            reported["PingStatus"].as_str(),
            Some("Online"),
            "case {case:?}: a registered node reports its agent Online, got {reported}"
        );
    }
    launched
        .into_iter()
        .map(|(_, instance_id)| instance_id)
        .collect()
}

/// The platform aggregate counts each registered node of the fleet under the operating system
/// its image holds, a `BeginWith` criterion over that attribute selects only the nodes whose
/// platform begins with it, and a TERMINATED node leaves the aggregate while its own record
/// survives reporting `Terminated`.
#[tokio::test]
async fn the_platform_aggregate_counts_the_fleet_and_drops_a_terminated_node() {
    let router = emulator();
    create_profile(&router, &PROFILE).await;
    let fleet = registered_fleet(
        &router,
        &[
            ("the 2022 node", WINDOWS_2022_FULL),
            ("the 2019 node", WINDOWS_2019_FULL),
        ],
    )
    .await;
    let (newer, older) = (fleet[0].clone(), fleet[1].clone());

    let both: BTreeMap<String, i64> = BTreeMap::from([
        (platform_name("2022"), 1),
        (platform_name("2019"), 1),
    ]);
    let case = "a fleet of one node per platform";
    let counted = when(
        case,
        "one row per platform, each counting its own node",
        || platform_counts(&router, &fleet, Vec::new()),
        |counted| *counted == both,
    )
    .await;
    assert_eq!(
        counted, both,
        "case {case:?}: expected {both:?}, got {counted:?}"
    );
    for (case, instance_id) in [("the 2022 node", &newer), ("the 2019 node", &older)] {
        assert_eq!(
            reported_status(&router, instance_id).await.as_deref(),
            Some(STATUS_ACTIVE),
            "case {case:?}: a running node's record reports {STATUS_ACTIVE}"
        );
    }

    // A `BeginWith` criterion over the same attribute selects only the nodes whose platform
    // begins with it. The rows differ in how much of a platform name the criterion spells, and
    // the last one spells a platform no node of the fleet runs.
    for (case, prefix, expected) in [
        (
            "the prefix of the newer release",
            "Microsoft Windows Server 2022",
            BTreeMap::from([(platform_name("2022"), 1)]),
        ),
        (
            "the prefix of the older release",
            "Microsoft Windows Server 2019",
            BTreeMap::from([(platform_name("2019"), 1)]),
        ),
        (
            "a prefix both releases begin with",
            "Microsoft Windows Server",
            both.clone(),
        ),
        (
            "a prefix no node of the fleet runs",
            "Ubuntu",
            BTreeMap::new(),
        ),
    ] {
        let selected = platform_counts(
            &router,
            &fleet,
            vec![json!({
                "Key": format!("{INVENTORY_TYPE}.PlatformName"),
                "Values": [prefix],
                "Type": "BeginWith",
            })],
        )
        .await;
        assert_eq!(
            selected, expected,
            "case {case:?}: expected {expected:?} for the criterion {prefix:?}, got {selected:?}"
        );
    }

    // Terminating the older node takes it out of the aggregate — it collects nothing from
    // inside a guest that is gone — while its own record survives reporting the state its
    // instance reached.
    let case = "a terminated node";
    ec2_ok(&router, case, "TerminateInstances", &older).await;
    let only_newer = BTreeMap::from([(platform_name("2022"), 1)]);
    let counted = when(
        case,
        "the terminated node to leave the platform aggregate",
        || platform_counts(&router, &fleet, Vec::new()),
        |counted| *counted == only_newer,
    )
    .await;
    assert_eq!(
        counted, only_newer,
        "case {case:?}: expected {only_newer:?}, got {counted:?}"
    );
    let status = when(
        case,
        "the terminated node's own record to report Terminated",
        || reported_status(&router, &older),
        |status| status.as_deref() == Some("Terminated"),
    )
    .await;
    assert_eq!(
        status.as_deref(),
        Some("Terminated"),
        "case {case:?}: expected the record to survive reporting Terminated, got {status:?}"
    );
    assert_eq!(
        registered_nodes(&router, &fleet).await,
        vec![newer.clone()],
        "case {case:?}: only the running node is still reported as a managed node"
    );
    assert_eq!(
        reported_status(&router, &newer).await.as_deref(),
        Some(STATUS_ACTIVE),
        "case {case:?}: the node that is still running is untouched by the other's end"
    );
}

/// A STOPPED node leaves `DescribeInstanceInformation` while its inventory record reports
/// `Stopped`, and starting its instance again puts it back, Online and `Active`.
#[tokio::test]
async fn a_stopped_node_leaves_the_node_report_and_its_record_reports_stopped() {
    let router = emulator();
    create_profile(&router, &PROFILE).await;
    let fleet = registered_fleet(
        &router,
        &[
            ("the node that is stopped", WINDOWS_2022_FULL),
            ("the control that keeps running", WINDOWS_2022_CORE),
        ],
    )
    .await;
    let (stopped, control) = (fleet[0].clone(), fleet[1].clone());

    let case = "a stopped node";
    ec2_ok(&router, case, "StopInstances", &stopped).await;
    when(
        case,
        "Amazon EC2 to hold the instance stopped",
        || instance_state(&router, &stopped),
        |state| state.as_deref() == Some("stopped"),
    )
    .await;
    let reported = when(
        case,
        "the stopped node to leave DescribeInstanceInformation",
        || registered_nodes(&router, &fleet),
        |reported| reported.as_slice() == [control.clone()],
    )
    .await;
    assert_eq!(
        reported,
        vec![control.clone()],
        "case {case:?}: expected only the running control, got {reported:?}"
    );
    let status = when(
        case,
        "the stopped node's record to report Stopped",
        || reported_status(&router, &stopped),
        |status| status.as_deref() == Some("Stopped"),
    )
    .await;
    assert_eq!(
        status.as_deref(),
        Some("Stopped"),
        "case {case:?}: expected the record to report Stopped, got {status:?}"
    );

    // Starting it again re-registers it: the machine is back, so it reports as the live node
    // it is rather than as the record it left behind.
    let case = "the same node, started again";
    ec2_ok(&router, case, "StartInstances", &stopped).await;
    when(
        case,
        "Amazon EC2 to hold the instance running again",
        || instance_state(&router, &stopped),
        |state| state.as_deref() == Some("running"),
    )
    .await;
    let reported = when(
        case,
        "both nodes to be reported again",
        || registered_nodes(&router, &fleet),
        |reported| reported.len() == 2,
    )
    .await;
    let mut both = vec![stopped.clone(), control.clone()];
    both.sort();
    assert_eq!(
        reported, both,
        "case {case:?}: expected the whole fleet again, got {reported:?}"
    );
    let node = node_when_registered(&router, case, REGION, &stopped).await;
    assert_eq!(
        node["PingStatus"].as_str(),
        Some("Online"),
        "case {case:?}: the node that came back reports its agent Online, got {node}"
    );
    let status = when(
        case,
        "its record to report Active again",
        || reported_status(&router, &stopped),
        |status| status.as_deref() == Some(STATUS_ACTIVE),
    )
    .await;
    assert_eq!(
        status.as_deref(),
        Some(STATUS_ACTIVE),
        "case {case:?}: expected the record to report {STATUS_ACTIVE} again, got {status:?}"
    );
    // And its own information is back with it: the record is the live node's again, not the
    // one-line one it left behind.
    let held = record(&router, &stopped)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: the node that came back has a record"));
    assert_eq!(
        held["PlatformName"].as_str(),
        Some(platform_name("2022").as_str()),
        "case {case:?}: expected the platform of its image back, got {held}"
    );
}
