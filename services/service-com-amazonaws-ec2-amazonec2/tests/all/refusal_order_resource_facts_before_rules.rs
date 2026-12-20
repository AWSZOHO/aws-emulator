// SPDX-License-Identifier: CC0-1.0

//! In WHICH order two refusals that BOTH hold are answered, driven over the wire the service
//! speaks (`ec2Query`, an `application/x-www-form-urlencoded` POST answered with XML).
//!
//! RULE under test, in the two places this crate attaches one resource to another: **what the
//! request got wrong about the one thing it NAMED is reported before a rule about the set or
//! the count the request would leave behind.** Two readings of it:
//!
//! 1. `AttachNetworkInterface` — an attach at a device index the target instance ALREADY has an
//!    interface at is refused `InvalidParameterValue`, naming that instance and that index,
//!    before the instance type's network-interface quota is weighed, so a caller whose index is
//!    taken is sent to pick a free index rather than to resize the instance. The quota stays
//!    reachable: an attach at a FREE index past what the type can hold is still
//!    `AttachmentLimitExceeded`. (The same pair in the same order as the EBS attach beside it,
//!    where an attachment point already in use is reported before the volume quota.)
//! 2. `CreateTransitGatewayVpcAttachment` — a transit gateway the account holds none of is
//!    refused `InvalidTransitGatewayID.NotFound`, naming that gateway, before anything the
//!    resolved resources say about ONE ANOTHER is judged (each subnet sitting in the VPC being
//!    attached, "you can specify only one subnet per Availability Zone"), so a caller pointed
//!    at a gateway that was deleted fixes the gateway id rather than editing its subnet list.
//!    Those rules stay reachable: with a gateway the account really holds, two subnets of one
//!    zone are still `DuplicateSubnetsInSameZone` and a subnet of another VPC is still refused
//!    as one this attachment cannot reach. The subnet ids are RESOLVED ahead of the gateway,
//!    exactly as they were.
//!
//! The rows differ along what each rule generalises over: the instance type (so the quota is a
//! different number in each row) and which occupied index is asked for; and, for the
//! attachment, whether the gateway is one the account never held or one whose delete has
//! finished, where in the subnet list the duplicated zone sits, and which of the two parents
//! the request gets wrong.
//!
//! A third reading of the same ordering, on the same attach: an `InstanceId` in EC2's own id
//! ALPHABET at a width it never printed carries no identifier to decode, so it is LOOKED UP and
//! reported `InvalidInstanceID.NotFound`, where a value outside that alphabet is refused as no
//! id at all. Those rows span the width (clipped to one digit, to seven, to sixteen; one and
//! three digits too many; and the clipped form of an id that really exists) against the values
//! that stay malformed (another kind's id, upper-case digits, a non-hexadecimal digit, the
//! all-zero placeholder, a long-form id this service never issued).

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use ec2::state::{
    ATTACHMENT_LIMIT_EXCEEDED, DUPLICATE_SUBNETS_IN_SAME_ZONE,
    DUPLICATE_SUBNETS_IN_SAME_ZONE_MESSAGE, INVALID_PARAMETER_VALUE,
    INVALID_SUBNET_ID_NOT_FOUND, INVALID_TRANSIT_GATEWAY_ID_NOT_FOUND,
};

use super::ec2_query::{call, element, emulator, error_code, error_message, filters, required};
use super::rbin_retention_rules::poll_until;
use super::wire::{Param, param};

/// The Region every call here is signed for: the emulator's own default Region, whose default
/// VPC and subnets a fresh account already holds.
const REGION: &str = "us-east-1";

/// The image every launch names. `RunInstances` only has to accept the id; which image an
/// instance ran from has no bearing on its interfaces.
const AMI: &str = "ami-0123456789abcdef0";

/// One call that must succeed, as its body.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One call that must be refused, as the code and the message it answered with.
async fn refused(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[Param],
) -> (String, String) {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 from {action}, got {status} with body {body}"
    );
    (error_code(&body), error_message(&body))
}

// ---------------------------------------------------------------------------
// 1. An attach at a device index the instance already uses
// ---------------------------------------------------------------------------

/// The account's first default subnet, over the wire.
async fn default_subnet(router: &MultiServiceRouter) -> String {
    let vpcs = ok(
        "the default network",
        router,
        "DescribeVpcs",
        &filters(&[("is-default", &["true"])]),
    )
    .await;
    let vpc_id = required("the default network", &vpcs, "vpcId");
    let body = ok(
        "the default network",
        router,
        "DescribeSubnets",
        &filters(&[("vpc-id", &[vpc_id.as_str()])]),
    )
    .await;
    required("the default network", &body, "subnetId")
}

/// How many network interfaces an instance of `instance_type` may hold, read off what
/// `DescribeInstanceTypes` publishes (`NetworkInfo$MaximumNetworkInterfaces`) rather than
/// written out here, so the figure a row drives is the one the service publishes.
async fn published_interface_limit(router: &MultiServiceRouter, instance_type: &str) -> i32 {
    let body = ok(
        instance_type,
        router,
        "DescribeInstanceTypes",
        &[param("InstanceType.1", instance_type)],
    )
    .await;
    required(instance_type, &body, "maximumNetworkInterfaces")
        .parse()
        .unwrap_or_else(|_| panic!("{instance_type} publishes its interface limit as a number"))
}

/// One interface created in `subnet_id`, as its id.
async fn create_interface(case: &str, router: &MultiServiceRouter, subnet_id: &str) -> String {
    let body = ok(
        case,
        router,
        "CreateNetworkInterface",
        &[param("SubnetId", subnet_id)],
    )
    .await;
    element(&body, "networkInterfaceId")
        .unwrap_or_else(|| panic!("case {case:?}: a create reports the interface it minted"))
}

/// One `AttachNetworkInterface` call, as the status and body it answered with.
async fn attach(
    router: &MultiServiceRouter,
    network_interface_id: &str,
    instance_id: &str,
    device_index: i32,
) -> (u16, String) {
    call(
        router,
        REGION,
        "AttachNetworkInterface",
        &[
            param("NetworkInterfaceId", network_interface_id),
            param("InstanceId", instance_id),
            param("DeviceIndex", &device_index.to_string()),
        ],
    )
    .await
}

#[tokio::test]
async fn an_attach_reports_the_taken_device_index_before_the_instance_type_quota() {
    let (router, _engine) = emulator();
    let subnet_id = default_subnet(&router).await;

    // Three instance types, so the quota the rows race against is a different number each
    // time and neither refusal can be keyed to one type.
    for instance_type in ["t3.nano", "m5.large", "m5.2xlarge"] {
        let limit = published_interface_limit(&router, instance_type).await;
        assert!(
            limit >= 2,
            "case {instance_type:?}: a type that holds a single interface cannot drive this \
             rule, got {limit}"
        );
        let body = ok(
            instance_type,
            &router,
            "RunInstances",
            &[
                param("ImageId", AMI),
                param("InstanceType", instance_type),
                param("MinCount", "1"),
                param("MaxCount", "1"),
                param("SubnetId", &subnet_id),
            ],
        )
        .await;
        let instance_id = element(&body, "instanceId")
            .unwrap_or_else(|| panic!("case {instance_type:?}: a launch reports its instance"));

        // Fill the instance to exactly what its type can hold: the launch attached the primary
        // interface at index 0, so the free indexes are 1 .. limit - 1.
        for device_index in 1..limit {
            let interface = create_interface(instance_type, &router, &subnet_id).await;
            let (status, body) = attach(&router, &interface, &instance_id, device_index).await;
            assert_eq!(
                status, 200,
                "case {instance_type:?}: the attach at index {device_index} fills the instance \
                 to its limit, got {status} with body {body}"
            );
        }

        // One interface that holds nothing, which every refused row below names: a refused
        // attach writes nothing, so the same interface serves them all.
        let free = create_interface(instance_type, &router, &subnet_id).await;

        // Each row: the index asked for, and the refusal it earns. Every index below the limit
        // is taken by now, so the quota would fire on each of them too — which is the whole
        // point of the first two rows.
        let occupied = |index: i32| {
            format!(
                "Instance '{instance_id}' already has an interface attached at device \
                 index '{index}'."
            )
        };
        let over_the_limit = |count: i32| {
            format!("Interface count {count} exceeds the limit for {instance_type}")
        };
        let rows: Vec<(String, i32, &str, String)> = vec![
            (
                format!("{instance_type}: the index the launch's primary interface sits at"),
                0,
                INVALID_PARAMETER_VALUE,
                occupied(0),
            ),
            (
                format!("{instance_type}: the index the last attach filled"),
                limit - 1,
                INVALID_PARAMETER_VALUE,
                occupied(limit - 1),
            ),
            (
                format!("{instance_type}: a free index one past what the type can hold"),
                limit,
                ATTACHMENT_LIMIT_EXCEEDED,
                over_the_limit(limit + 1),
            ),
            (
                format!("{instance_type}: a free index far past what the type can hold"),
                limit + 24,
                ATTACHMENT_LIMIT_EXCEEDED,
                over_the_limit(limit + 25),
            ),
        ];
        for (case, device_index, expected_code, expected_message) in rows {
            let (status, body) = attach(&router, &free, &instance_id, device_index).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with body {body}"
            );
            let code = error_code(&body);
            assert_eq!(
                code, expected_code,
                "case {case:?}: expected {expected_code}, got {code:?} in {body}"
            );
            let message = error_message(&body);
            assert_eq!(
                message, expected_message,
                "case {case:?}: expected {expected_message:?}, got {message:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 2. An attachment create whose transit gateway is gone
// ---------------------------------------------------------------------------

/// A well-formed transit gateway id this account never held.
const ABSENT_GATEWAY: &str = "tgw-0a1b2c3d4e5f60718";

/// A second one, so the sentence can be shown to name the id the REQUEST sent.
const OTHER_ABSENT_GATEWAY: &str = "tgw-00112233445566778";

/// A well-formed subnet id this account holds no subnet for.
const ABSENT_SUBNET: &str = "subnet-0123456789abcdef0";

/// One transit gateway, as its id.
async fn create_transit_gateway(case: &str, router: &MultiServiceRouter) -> String {
    let body = ok(case, router, "CreateTransitGateway", &[]).await;
    required(case, &body, "transitGatewayId")
}

/// The state `DescribeTransitGateways` reports for `transit_gateway_id`.
async fn gateway_state(router: &MultiServiceRouter, transit_gateway_id: &str) -> Option<String> {
    let body = ok(
        "the gateway's state",
        router,
        "DescribeTransitGateways",
        &[param("TransitGatewayIds.1", transit_gateway_id)],
    )
    .await;
    element(&body, "state")
}

#[tokio::test]
async fn an_attachment_create_reports_the_absent_gateway_before_judging_the_subnet_set() {
    let (router, _engine) = emulator();

    let body = ok(
        "the VPC",
        &router,
        "CreateVpc",
        &[param("CidrBlock", "10.80.0.0/16")],
    )
    .await;
    let vpc_id = required("the VPC", &body, "vpcId");

    // Two subnets of ONE zone — the pair the one-subnet-per-zone rule refuses — and one of
    // another, so a row can send a set that rule admits.
    let mut subnets: Vec<String> = Vec::new();
    for (index, zone) in ["us-east-1a", "us-east-1a", "us-east-1b"]
        .into_iter()
        .enumerate()
    {
        let body = ok(
            "the subnet",
            &router,
            "CreateSubnet",
            &[
                param("VpcId", &vpc_id),
                param("CidrBlock", &format!("10.80.{}.0/24", index + 1)),
                param("AvailabilityZone", zone),
            ],
        )
        .await;
        subnets.push(required("the subnet", &body, "subnetId"));
    }
    let first_of_the_zone = subnets[0].clone();
    let second_of_the_zone = subnets[1].clone();
    let elsewhere = subnets[2].clone();

    // A subnet of ANOTHER VPC, which the attachment cannot reach whatever zone it sits in: the
    // other relation this action judges once both parents have resolved.
    let body = ok(
        "the other VPC",
        &router,
        "CreateVpc",
        &[param("CidrBlock", "10.81.0.0/16")],
    )
    .await;
    let other_vpc_id = required("the other VPC", &body, "vpcId");
    let body = ok(
        "the other VPC's subnet",
        &router,
        "CreateSubnet",
        &[
            param("VpcId", &other_vpc_id),
            param("CidrBlock", "10.81.1.0/24"),
            param("AvailabilityZone", "us-east-1a"),
        ],
    )
    .await;
    let other_vpcs_subnet = required("the other VPC's subnet", &body, "subnetId");

    let held_gateway = create_transit_gateway("the gateway the account holds", &router).await;

    // A gateway whose own delete has FINISHED: the account still reports it, and it attaches
    // nothing — which is the other half of the sentence EC2 words this refusal with. The suite
    // looks again until the delete is done rather than waiting for a span.
    let deleted_gateway = create_transit_gateway("the gateway to delete", &router).await;
    ok(
        "the delete",
        &router,
        "DeleteTransitGateway",
        &[param("TransitGatewayId", &deleted_gateway)],
    )
    .await;
    let probe = deleted_gateway.clone();
    poll_until("the deleted gateway", "the delete to finish", || {
        let probe = probe.clone();
        let router = &router;
        async move { gateway_state(router, &probe).await.as_deref() == Some("deleted") }
    })
    .await;

    // Each row: the gateway id and the subnet list the request carries, and the refusal it
    // earns. Every row but the last two names a subnet set the zone rule refuses, so that rule
    // would fire on each of them too.
    let one_zone = vec![first_of_the_zone.clone(), second_of_the_zone.clone()];
    let rows: Vec<(&str, String, Vec<String>, &str, String)> = vec![
        (
            "a gateway the account never held, beside two subnets of one zone",
            ABSENT_GATEWAY.to_string(),
            one_zone.clone(),
            INVALID_TRANSIT_GATEWAY_ID_NOT_FOUND,
            format!("Transit Gateway {ABSENT_GATEWAY} was deleted or does not exist."),
        ),
        (
            "another absent gateway, with the duplicated zone later in the list",
            OTHER_ABSENT_GATEWAY.to_string(),
            vec![
                elsewhere.clone(),
                first_of_the_zone.clone(),
                second_of_the_zone.clone(),
            ],
            INVALID_TRANSIT_GATEWAY_ID_NOT_FOUND,
            format!("Transit Gateway {OTHER_ABSENT_GATEWAY} was deleted or does not exist."),
        ),
        (
            "a gateway whose delete has finished, beside two subnets of one zone",
            deleted_gateway.clone(),
            one_zone.clone(),
            INVALID_TRANSIT_GATEWAY_ID_NOT_FOUND,
            format!("Transit Gateway {deleted_gateway} was deleted or does not exist."),
        ),
        (
            // The gateway resolves, so the set rule is reached and still refuses the pair.
            "the gateway the account holds, beside two subnets of one zone",
            held_gateway.clone(),
            one_zone.clone(),
            DUPLICATE_SUBNETS_IN_SAME_ZONE,
            DUPLICATE_SUBNETS_IN_SAME_ZONE_MESSAGE.to_string(),
        ),
        (
            // The subnet ids are resolved ahead of the gateway, as they were before.
            "a subnet the account does not hold, beside an absent gateway",
            ABSENT_GATEWAY.to_string(),
            vec![ABSENT_SUBNET.to_string()],
            INVALID_SUBNET_ID_NOT_FOUND,
            format!("The subnet ID '{ABSENT_SUBNET}' does not exist"),
        ),
        (
            // A subnet that EXISTS outside the VPC being attached is a fact about the PAIR the
            // request names, so the absent gateway is reported first.
            "a subnet of another VPC, beside an absent gateway",
            ABSENT_GATEWAY.to_string(),
            vec![other_vpcs_subnet.clone()],
            INVALID_TRANSIT_GATEWAY_ID_NOT_FOUND,
            format!("Transit Gateway {ABSENT_GATEWAY} was deleted or does not exist."),
        ),
        (
            // And with a gateway that resolves, that same pair is refused as it was.
            "a subnet of another VPC, beside the gateway the account holds",
            held_gateway.clone(),
            vec![other_vpcs_subnet.clone()],
            INVALID_SUBNET_ID_NOT_FOUND,
            format!("Subnet {other_vpcs_subnet} was deleted or does not exist."),
        ),
    ];
    for (case, gateway, subnet_ids, expected_code, expected_message) in &rows {
        let mut params = vec![param("TransitGatewayId", gateway), param("VpcId", &vpc_id)];
        for (index, subnet_id) in subnet_ids.iter().enumerate() {
            params.push(param(&format!("SubnetIds.{}", index + 1), subnet_id));
        }
        let (code, message) =
            refused(case, &router, "CreateTransitGatewayVpcAttachment", &params).await;
        assert_eq!(
            code, *expected_code,
            "case {case:?}: expected {expected_code}, got {code:?} with message {message:?}"
        );
        assert_eq!(
            message, *expected_message,
            "case {case:?}: expected {expected_message:?}, got {message:?}"
        );
    }

    // The order above is an order of REFUSALS and not a refusal of its own: a request naming a
    // gateway the account holds and one subnet per zone is still created.
    let body = ok(
        "the create both parents resolve for",
        &router,
        "CreateTransitGatewayVpcAttachment",
        &[
            param("TransitGatewayId", &held_gateway),
            param("VpcId", &vpc_id),
            param("SubnetIds.1", &first_of_the_zone),
            param("SubnetIds.2", &elsewhere),
        ],
    )
    .await;
    let reported = required(
        "the create both parents resolve for",
        &body,
        "transitGatewayId",
    );
    assert_eq!(
        reported, held_gateway,
        "the attachment must carry the gateway it was given, got {reported:?} in {body}"
    );
}

// ---------------------------------------------------------------------------
// 3. An attach whose InstanceId is at a width EC2 never printed
// ---------------------------------------------------------------------------

/// RULE: an `InstanceId` in EC2's own id alphabet — the `i-` prefix and nothing but lowercase
/// hexadecimal digits — at a width EC2 never printed carries no identifier to decode, so the
/// attach LOOKS IT UP and answers `InvalidInstanceID.NotFound` naming the id the request sent;
/// a value outside that alphabet, and one at a published width this service never issued, stay
/// `InvalidInstanceID.Malformed` with the request boundary's own `Invalid id: "<value>"`.
///
/// The widths span both sides of each published one (a digit, seven, nine, sixteen, eighteen,
/// twenty) and include the clipped form of an instance id that really exists, so the lookup
/// cannot be a prefix match; the malformed rows span the ways a value leaves the alphabet.
#[tokio::test]
async fn an_attach_looks_up_an_instance_id_at_a_width_ec2_never_printed() {
    let (router, _engine) = emulator();
    let subnet_id = default_subnet(&router).await;
    // A real interface, so every row below is refused for the INSTANCE id it names: the
    // interface's own screen runs ahead of it.
    let interface = create_interface("the interface every row names", &router, &subnet_id).await;
    let body = ok(
        "the launch",
        &router,
        "RunInstances",
        &[
            param("ImageId", AMI),
            param("InstanceType", "t3.micro"),
            param("MinCount", "1"),
            param("MaxCount", "1"),
            param("SubnetId", &subnet_id),
        ],
    )
    .await;
    let instance_id = element(&body, "instanceId").expect("a launch reports the instance it minted");
    // The id that really exists, with its last digit clipped off: in the alphabet, at no
    // published width, and a prefix of a live id.
    let mut clipped = instance_id.clone();
    clipped.pop();

    let looked_up = [
        ("one digit", "i-0".to_string()),
        ("a digit short of the short form", "i-0a1b2c3".to_string()),
        ("a digit past the short form", "i-0a1b2c3d4".to_string()),
        (
            "a digit short of the long form",
            "i-0123456789abcdef".to_string(),
        ),
        (
            "a digit past the long form",
            "i-0123456789abcdef01".to_string(),
        ),
        (
            "three digits past the long form",
            "i-0123456789abcdef0123".to_string(),
        ),
        ("an existing id with its last digit clipped", clipped),
    ];
    for (case, named) in &looked_up {
        let (status, body) = attach(&router, &interface, named, 1).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, "InvalidInstanceID.NotFound",
            "case {case:?}: expected the absent half for {named}, got {code:?} in {body}"
        );
        let message = error_message(&body);
        let expected = format!("The instance ID '{named}' does not exist");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    let malformed = [
        ("a value that is no id at all", "not-an-instance"),
        ("another resource kind's id", "eni-0123456789abcdef0"),
        ("upper-case digits", "i-0123456789ABCDEF0"),
        ("a digit outside hexadecimal", "i-0123456789abcdefg"),
        // Both of these ARE at a published width, and this service never issued either: the
        // all-zero placeholder no instance can hold, and a long-form identifier above its mint.
        ("the all-zero placeholder", "i-00000000000000000"),
        ("a long-form id never issued", "i-0ffffffffffffffff"),
    ];
    for (case, named) in &malformed {
        let (status, body) = attach(&router, &interface, named, 1).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, "InvalidInstanceID.Malformed",
            "case {case:?}: expected the unreadable half for {named}, got {code:?} in {body}"
        );
        let message = error_message(&body);
        let expected = format!("Invalid id: \"{named}\"");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // And the id the launch really minted still attaches, so the reading above refuses nothing
    // it should resolve.
    let (status, body) = attach(&router, &interface, &instance_id, 1).await;
    assert_eq!(
        status, 200,
        "the instance the launch minted must take the interface, got {status} with body {body}"
    );
}
