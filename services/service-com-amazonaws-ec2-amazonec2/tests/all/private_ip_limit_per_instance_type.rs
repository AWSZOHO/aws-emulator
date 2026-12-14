// SPDX-License-Identifier: CC0-1.0

//! The CEILING on the private IPv4 addresses one network interface may hold, driven over the wire
//! the service actually speaks (`ec2Query`, through the crate's shared [`super::ec2_query`]
//! harness).
//!
//! RULE: **the number of private IPv4 addresses one network interface of an instance may hold —
//! the primary address counted among them — is the `NetworkInfo.Ipv4AddressesPerInterface`
//! `DescribeInstanceTypes` reports for the instance type that interface is attached to, counted
//! against what the interface holds AT THE TIME OF THE CALL**: "the number of secondary IP
//! addresses that you can assign to an instance varies by instance type"
//! (`AssignPrivateIpAddressesRequest$SecondaryPrivateIpAddressCount`), and an assignment that
//! would take the interface past that number is refused with HTTP 400
//! `PrivateIpAddressLimitExceeded`, recording nothing. Because the count is of what the interface
//! holds NOW, an `UnassignPrivateIpAddresses` frees exactly one slot and the next assignment of
//! one address fits again.
//!
//! Why a client cares: `PrivateIpAddressLimitExceeded` is the signal to attach another interface.
//! An emulator with a ceiling of its own either never gives that signal — so address-exhaustion
//! handling is never exercised and an interface accumulates more addresses than any real instance
//! type permits — or gives it at a number no instance type has.
//!
//! The rows differ along what the rule generalises over: the instance type, and so the published
//! ceiling itself, which each row READS from `DescribeInstanceTypes` rather than writing down —
//! the ceiling an assignment is refused by and the ceiling the describe publishes are one value.
//! Two ways of asking are exercised per row (a count of addresses the service chooses, and an
//! address the request names), and the unassign-then-assign cycle at the ceiling is run on each.

use std::time::{Duration, Instant};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message, filters};
use super::wire::{child, child_text, document, set_items};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-west-2";

/// The block the fixture VPC holds, and the `/24` of it each row's subnet takes — wide enough that
/// the subnet is never what a row runs out of.
const VPC_BLOCK: &str = "10.71.0.0/16";

/// The code and the message AWS answers an assignment past that ceiling with. The sentence is
/// entirely fixed text: it names neither the interface, the limit nor the addresses asked for.
const LIMIT_CODE: &str = "PrivateIpAddressLimitExceeded";
const LIMIT_MESSAGE: &str = "Number of private addresses will exceed limit.";

/// How long one row keeps LOOKING for its instance to reach `running`: many times the span the
/// clock owes that move, so a loaded or slow host never decides an outcome. Nothing is waited out
/// — the CONDITION is looked for again until it holds.
fn deadline() -> Instant {
    Instant::now() + ec2::state::TRANSITION_DELAY * 20 + Duration::from_secs(20)
}

/// How long between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One `action` call signed for [`REGION`].
async fn op(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One `action` call that has to succeed, as its body.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = op(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must succeed, got {status}: {body}"
    );
    body
}

/// The `Ipv4AddressesPerInterface` `DescribeInstanceTypes` publishes for `instance_type` — the
/// MODELLED value the ceiling is, read off the API rather than written down here.
async fn published_ceiling(
    router: &MultiServiceRouter,
    case: &str,
    instance_type: &str,
) -> usize {
    let body = ok(
        router,
        case,
        "DescribeInstanceTypes",
        &[p("InstanceType.1", instance_type)],
    )
    .await;
    let published = element(&body, "ipv4AddressesPerInterface").unwrap_or_else(|| {
        panic!("case {case:?}: DescribeInstanceTypes must publish the per-interface IPv4 limit of {instance_type}: {body}")
    });
    published.parse::<usize>().unwrap_or_else(|error| {
        panic!("case {case:?}: the published limit {published:?} must be a number ({error})")
    })
}

/// The private IPv4 addresses `DescribeNetworkInterfaces` reports for one interface.
async fn held_addresses(
    router: &MultiServiceRouter,
    case: &str,
    network_interface_id: &str,
) -> Vec<String> {
    let body = ok(
        router,
        case,
        "DescribeNetworkInterfaces",
        &[p("NetworkInterfaceId.1", network_interface_id)],
    )
    .await;
    let parsed = document(case, &body);
    parsed
        .descendants()
        .find(|node| node.is_element() && child(*node, "privateIpAddressesSet").is_some())
        .map(|node| {
            set_items(node, "privateIpAddressesSet")
                .into_iter()
                .filter_map(|address| child_text(address, "privateIpAddress"))
                .collect()
        })
        .unwrap_or_default()
}

/// Launch one instance of `instance_type` into `subnet_id`, wait until it reports `running` and
/// answer the id of the interface the launch attached to it.
async fn running_instance_interface(
    router: &MultiServiceRouter,
    case: &str,
    instance_type: &str,
    subnet_id: &str,
) -> String {
    let body = ok(
        router,
        case,
        "RunInstances",
        &[
            p("ImageId", "ami-0123456789abcdef0"),
            p("InstanceType", instance_type),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p("SubnetId", subnet_id),
        ],
    )
    .await;
    let instance_id = element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must report an instance: {body}"));
    let deadline = deadline();
    loop {
        let described = ok(
            router,
            case,
            "DescribeInstances",
            &[p("InstanceId.1", &instance_id)],
        )
        .await;
        let parsed = document(case, &described);
        let state = parsed
            .descendants()
            .find(|node| node.is_element() && node.tag_name().name() == "instanceState")
            .and_then(|node| child_text(node, "name"));
        if state.as_deref() == Some("running") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {instance_id} never reached running, last report {state:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    let interfaces = ok(
        router,
        case,
        "DescribeNetworkInterfaces",
        &filters(&[("attachment.instance-id", &[instance_id.as_str()])]),
    )
    .await;
    element(&interfaces, "networkInterfaceId").unwrap_or_else(|| {
        panic!("case {case:?}: {instance_id} must hold a network interface: {interfaces}")
    })
}

/// Assign `count` service-chosen secondary addresses to `network_interface_id`, as the call's
/// status and body.
async fn assign_count(
    router: &MultiServiceRouter,
    network_interface_id: &str,
    count: usize,
) -> (u16, String) {
    op(
        router,
        "AssignPrivateIpAddresses",
        &[
            p("NetworkInterfaceId", network_interface_id),
            p("SecondaryPrivateIpAddressCount", count.to_string()),
        ],
    )
    .await
}

/// Assign the named `address` to `network_interface_id`, as the call's status and body.
async fn assign_named(
    router: &MultiServiceRouter,
    network_interface_id: &str,
    address: &str,
) -> (u16, String) {
    op(
        router,
        "AssignPrivateIpAddresses",
        &[
            p("NetworkInterfaceId", network_interface_id),
            p("PrivateIpAddress.1", address),
        ],
    )
    .await
}

/// Assert that `status` and `body` are the refusal AWS answers an over-the-ceiling assignment
/// with.
fn assert_refused(case: &str, row: &str, status: u16, body: &str) {
    assert_eq!(
        status, 400,
        "case {case:?} / {row}: expected HTTP 400, got {status} with body {body}"
    );
    let code = error_code(body);
    assert_eq!(
        code, LIMIT_CODE,
        "case {case:?} / {row}: expected error code {LIMIT_CODE:?}, got {code:?} in {body}"
    );
    let message = error_message(body);
    assert_eq!(
        message, LIMIT_MESSAGE,
        "case {case:?} / {row}: expected the message {LIMIT_MESSAGE:?}, got {message:?}"
    );
}

/// THE RULE, over a table of instance types whose published ceilings differ.
#[tokio::test]
async fn an_interface_holds_the_private_addresses_its_instance_type_permits() {
    // The instance types this suite spans, chosen so their published
    // `NetworkInfo.Ipv4AddressesPerInterface` figures differ: a burstable type, a general-purpose
    // one and a compute-optimised one. The figure itself is READ from the API per row.
    let rows = ["t3.micro", "m5.large", "c5.xlarge"];

    let (router, _engine) = super::ec2_query::emulator();
    let router = &router;
    let created = ok(
        router,
        "the fixture",
        "CreateVpc",
        &[p("CidrBlock", VPC_BLOCK)],
    )
    .await;
    let vpc_id = element(&created, "vpcId").expect("CreateVpc must report a VPC");

    let mut ceilings: Vec<(String, usize)> = Vec::new();
    for (index, instance_type) in rows.into_iter().enumerate() {
        let case = instance_type;
        let block = format!("10.71.{}.0/24", index + 1);
        let subnet_id = element(
            &ok(
                router,
                case,
                "CreateSubnet",
                &[p("VpcId", &vpc_id), p("CidrBlock", &block)],
            )
            .await,
            "subnetId",
        )
        .unwrap_or_else(|| panic!("case {case:?}: CreateSubnet must report a subnet"));

        let ceiling = published_ceiling(router, case, instance_type).await;
        assert!(
            ceiling >= 2,
            "case {case:?}: an instance type holds at least its primary address and one more, \
             the API published {ceiling}"
        );
        ceilings.push((instance_type.to_string(), ceiling));

        let interface = running_instance_interface(router, case, instance_type, &subnet_id).await;
        let held = held_addresses(router, case, &interface).await;
        assert_eq!(
            held.len(),
            1,
            "case {case:?}: a launched interface holds only its primary address, it holds {held:?}"
        );

        // Filled to EXACTLY the ceiling: the primary address counts, so one fewer than the
        // ceiling is what a call may still add.
        let (status, body) = assign_count(router, &interface, ceiling - 1).await;
        assert_eq!(
            status, 200,
            "case {case:?}: filling the interface to the published ceiling of {ceiling} must \
             succeed, got {status}: {body}"
        );
        let filled = held_addresses(router, case, &interface).await;
        assert_eq!(
            filled.len(),
            ceiling,
            "case {case:?}: expected the interface to hold {ceiling} addresses, it holds {filled:?}"
        );

        // One more, asked for both ways: refused, and nothing recorded either time.
        let (status, body) = assign_count(router, &interface, 1).await;
        assert_refused(case, "one more address the service chooses", status, &body);
        let free = format!("10.71.{}.240", index + 1);
        let (status, body) = assign_named(router, &interface, &free).await;
        assert_refused(case, "one more address the request names", status, &body);
        let after = held_addresses(router, case, &interface).await;
        assert_eq!(
            after, filled,
            "case {case:?}: a refused assignment records nothing, the interface now holds {after:?}"
        );

        // The count is of what the interface holds NOW: unassigning one secondary address frees
        // exactly one slot, so the next assignment of one address fits and the one after it does
        // not.
        let secondary = filled
            .iter()
            .find(|address| !held.contains(address))
            .unwrap_or_else(|| panic!("case {case:?}: the fill must have added an address"))
            .clone();
        let _ = ok(
            router,
            case,
            "UnassignPrivateIpAddresses",
            &[
                p("NetworkInterfaceId", &interface),
                p("PrivateIpAddress.1", &secondary),
            ],
        )
        .await;
        let freed = held_addresses(router, case, &interface).await;
        assert_eq!(
            freed.len(),
            ceiling - 1,
            "case {case:?}: an unassignment frees exactly one slot, the interface holds {freed:?}"
        );
        let (status, body) = assign_count(router, &interface, 1).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the slot an unassignment freed must take one address, got {status}: \
             {body}"
        );
        let (status, body) = assign_count(router, &interface, 1).await;
        assert_refused(case, "the call after the freed slot was taken", status, &body);
    }

    // The ceilings really do differ across the table, so no row's figure is a constant the
    // emulator happens to publish for every type.
    let distinct: std::collections::BTreeSet<usize> =
        ceilings.iter().map(|(_, ceiling)| *ceiling).collect();
    assert!(
        distinct.len() > 1,
        "the rows must span instance types with different published ceilings, got {ceilings:?}"
    );
}
