// SPDX-License-Identifier: CC0-1.0

//! Which refusal a network interface earns for the security groups and the instance a request
//! names it with, driven over the wire the service speaks (`ec2Query`).
//!
//! The rules under test:
//!
//! 1. A SECURITY GROUP NAMED BY ITS ID THAT RESOLVES TO NO GROUP is refused under the ID
//!    class `InvalidSecurityGroupID.NotFound` ("the specified security group ID does not
//!    exist", EC2 API error codes), with the sentence `The securityGroup ID '<id>' does not
//!    exist` — the by-NAME class `InvalidGroup.NotFound` belongs to a group named by name.
//! 2. A SECURITY GROUP THAT EXISTS IN ANOTHER NETWORK is not a missing group: the request
//!    named two resources of two networks, which EC2 refuses `InvalidGroup.NotFound` with
//!    `You have specified two resources that belong to different networks.`
//! 3. AN INTERFACE AND AN INSTANCE IN TWO AVAILABILITY ZONES MAY NOT BE ATTACHED to one
//!    another: each parameter is valid on its own, so what cannot hold is the COMBINATION —
//!    `InvalidParameterCombination`, with the fixed sentence `You may not attach a network
//!    interface to an instance if they are not in the same availability zone`.
//!
//! Rules 1 and 2 are asserted on BOTH operations that take a network interface's group set by
//! id — the create of an interface and the modify of its `groupSet` attribute — and over the
//! two ways an id resolves to nothing: one nothing ever minted, and one whose group was
//! deleted.

use super::ec2_query::{call, element, emulator, error_code, error_message, indexed};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One call that must answer HTTP 200, answering its body.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// A VPC with one subnet in `zone`, answering `(vpc_id, subnet_id)`.
async fn a_network(
    router: &MultiServiceRouter,
    case: &str,
    cidr_block: &str,
    subnet_block: &str,
    zone: &str,
) -> (String, String) {
    let vpc = ok(router, case, "CreateVpc", &[p("CidrBlock", cidr_block)]).await;
    let vpc_id = element(&vpc, "vpcId").expect("the create reports the VPC it minted");
    let subnet = ok(
        router,
        case,
        "CreateSubnet",
        &[
            p("VpcId", vpc_id.clone()),
            p("CidrBlock", subnet_block),
            p("AvailabilityZone", zone),
        ],
    )
    .await;
    let subnet_id = element(&subnet, "subnetId").expect("the create reports the subnet it minted");
    (vpc_id, subnet_id)
}

/// A security group named `name` in `vpc_id`, answering its id.
async fn a_group(router: &MultiServiceRouter, case: &str, vpc_id: &str, name: &str) -> String {
    let body = ok(
        router,
        case,
        "CreateSecurityGroup",
        &[
            p("VpcId", vpc_id),
            p("GroupName", name),
            p("GroupDescription", "a group this refusal suite created"),
        ],
    )
    .await;
    element(&body, "groupId").expect("the create reports the group it minted")
}

/// The `(code, message)` of a refusal that must carry HTTP 400.
fn refused(case: &str, status: u16, body: &str) -> (String, String) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    (error_code(body), error_message(body))
}

/// Whether a group id names a group `DescribeSecurityGroups` still reports — the store's own
/// answer to whether the group exists, read back through the describe.
async fn group_is_reported(router: &MultiServiceRouter, group_id: &str) -> bool {
    let (status, _body) = call(
        router,
        REGION,
        "DescribeSecurityGroups",
        &indexed("GroupId", &[group_id]),
    )
    .await;
    status == 200
}

#[tokio::test]
async fn a_group_id_that_resolves_to_nothing_is_refused_under_the_id_class() {
    let (router, _engine) = emulator();
    let zone = format!("{REGION}a");
    let (vpc_id, subnet_id) = a_network(
        &router,
        "the interface's network",
        "10.70.0.0/16",
        "10.70.1.0/24",
        &zone,
    )
    .await;
    // A standing interface for the modify rows to change the groups of.
    let created = ok(
        &router,
        "the standing interface",
        "CreateNetworkInterface",
        &[p("SubnetId", subnet_id.clone())],
    )
    .await;
    let eni = element(&created, "networkInterfaceId")
        .expect("the create reports the interface it minted");

    // A group that was DELETED resolves to nothing exactly as an id nothing ever minted does.
    let deleted = a_group(&router, "a group to delete", &vpc_id, "deleted").await;
    ok(
        &router,
        "deleting the group",
        "DeleteSecurityGroup",
        &[p("GroupId", deleted.clone())],
    )
    .await;
    assert!(
        !group_is_reported(&router, &deleted).await,
        "the deleted group must be gone before the rows run"
    );

    // Rows: the ids that resolve to no group of the account.
    let rows: [(&str, String); 2] = [
        ("an id nothing ever minted", "sg-0000000000000fade".to_string()),
        ("the id of a group that was deleted", deleted.clone()),
    ];
    for (case, group_id) in rows {
        // The same reading on both operations that take a group set by id.
        let create = call(
            &router,
            REGION,
            "CreateNetworkInterface",
            &[
                p("SubnetId", subnet_id.clone()),
                p("SecurityGroupId.1", group_id.clone()),
            ],
        )
        .await;
        let modify = call(
            &router,
            REGION,
            "ModifyNetworkInterfaceAttribute",
            &[
                p("NetworkInterfaceId", eni.clone()),
                p("SecurityGroupId.1", group_id.clone()),
            ],
        )
        .await;
        for (operation, (status, body)) in
            [("CreateNetworkInterface", create), ("ModifyNetworkInterfaceAttribute", modify)]
        {
            let case = &format!("{case} on {operation}");
            let (code, message) = refused(case, status, &body);
            assert_eq!(
                code, "InvalidSecurityGroupID.NotFound",
                "case {case:?}: expected the id class, got {code} with message {message:?}"
            );
            assert_eq!(
                message,
                format!("The securityGroup ID '{group_id}' does not exist"),
                "case {case:?}: expected the id-class sentence, got {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_group_of_another_network_is_refused_as_the_cross_network_pair_it_is() {
    let (router, _engine) = emulator();
    let zone = format!("{REGION}a");
    let (_vpc_id, subnet_id) = a_network(
        &router,
        "the interface's network",
        "10.71.0.0/16",
        "10.71.1.0/24",
        &zone,
    )
    .await;
    let (other_vpc, _other_subnet) = a_network(
        &router,
        "another network",
        "10.72.0.0/16",
        "10.72.1.0/24",
        &zone,
    )
    .await;
    let foreign = a_group(&router, "a group of another network", &other_vpc, "foreign").await;
    assert!(
        group_is_reported(&router, &foreign).await,
        "the foreign group exists: the refusal below is about its network, not about it \
         being absent"
    );
    let created = ok(
        &router,
        "the standing interface",
        "CreateNetworkInterface",
        &[p("SubnetId", subnet_id.clone())],
    )
    .await;
    let eni = element(&created, "networkInterfaceId")
        .expect("the create reports the interface it minted");

    let create = call(
        &router,
        REGION,
        "CreateNetworkInterface",
        &[
            p("SubnetId", subnet_id.clone()),
            p("SecurityGroupId.1", foreign.clone()),
        ],
    )
    .await;
    let modify = call(
        &router,
        REGION,
        "ModifyNetworkInterfaceAttribute",
        &[
            p("NetworkInterfaceId", eni.clone()),
            p("SecurityGroupId.1", foreign.clone()),
        ],
    )
    .await;
    for (case, (status, body)) in [
        ("CreateNetworkInterface", create),
        ("ModifyNetworkInterfaceAttribute", modify),
    ] {
        let (code, message) = refused(case, status, &body);
        assert_eq!(
            code, "InvalidGroup.NotFound",
            "case {case:?}: expected the group class, got {code} with message {message:?}"
        );
        assert_eq!(
            message, "You have specified two resources that belong to different networks.",
            "case {case:?}: expected the cross-network sentence, got {message:?}"
        );
    }
}

#[tokio::test]
async fn an_interface_and_an_instance_in_two_zones_may_not_be_attached() {
    let (router, _engine) = emulator();
    let here = format!("{REGION}a");
    let elsewhere = format!("{REGION}b");
    let (vpc_id, subnet_id) = a_network(
        &router,
        "the instance's network",
        "10.73.0.0/16",
        "10.73.1.0/24",
        &here,
    )
    .await;
    // A second subnet of the SAME VPC in another zone, so the only difference between the two
    // interfaces below is the zone each sits in.
    let other_subnet = ok(
        &router,
        "the other zone's subnet",
        "CreateSubnet",
        &[
            p("VpcId", vpc_id.clone()),
            p("CidrBlock", "10.73.2.0/24"),
            p("AvailabilityZone", elsewhere.clone()),
        ],
    )
    .await;
    let other_subnet_id =
        element(&other_subnet, "subnetId").expect("the create reports the subnet it minted");

    let launched = ok(
        &router,
        "the instance",
        "RunInstances",
        &[
            p("ImageId", "ami-0123456789abcdef0"),
            // The interfaces an instance can hold attached is a fact of its TYPE, so the type
            // is named rather than left to the launch default and the indexes below sit well
            // inside what `DescribeInstanceTypes` publishes for it.
            p("InstanceType", "m5.4xlarge"),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p("SubnetId", subnet_id.clone()),
        ],
    )
    .await;
    let instance_id =
        element(&launched, "instanceId").expect("the launch reports the instance it minted");

    // Rows: an interface of the instance's OWN zone, which attaches, and one of the other
    // zone, which may not be combined with that instance.
    let rows: [(&str, &str, Option<&str>); 2] = [
        ("an interface in the instance's zone", subnet_id.as_str(), None),
        (
            "an interface in another zone",
            other_subnet_id.as_str(),
            Some("You may not attach a network interface to an instance if they are not in \
                  the same availability zone"),
        ),
    ];
    for (index, (case, subnet, expected)) in rows.into_iter().enumerate() {
        let created = ok(
            &router,
            case,
            "CreateNetworkInterface",
            &[p("SubnetId", subnet)],
        )
        .await;
        let eni = element(&created, "networkInterfaceId")
            .expect("the create reports the interface it minted");
        let (status, body) = call(
            &router,
            REGION,
            "AttachNetworkInterface",
            &[
                p("NetworkInterfaceId", eni.clone()),
                p("InstanceId", instance_id.clone()),
                p("DeviceIndex", (index + 1).to_string()),
            ],
        )
        .await;
        match expected {
            None => assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from the attach, got {status} with {body}"
            ),
            Some(sentence) => {
                let (code, message) = refused(case, status, &body);
                assert_eq!(
                    code, "InvalidParameterCombination",
                    "case {case:?}: expected the combination class, got {code} with \
                     message {message:?}"
                );
                assert_eq!(
                    message, sentence,
                    "case {case:?}: expected the cross-zone sentence, got {message:?}"
                );
            }
        }
    }
}
