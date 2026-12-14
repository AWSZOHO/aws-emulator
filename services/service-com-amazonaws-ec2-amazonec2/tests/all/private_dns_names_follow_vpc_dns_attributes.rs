// SPDX-License-Identifier: CC0-1.0

//! The private DNS names a network interface and its private addresses report follow the DNS
//! attributes of the VPC they sit in, driven over the wire the service speaks (`ec2Query`).
//!
//! The rule: "The Amazon-provided DNS server resolves Amazon-provided private DNS hostnames
//! if you've enabled DNS resolution and DNS hostnames in your VPC"
//! (`Instance$PrivateDnsName`) — so a VPC with either attribute off resolves no private
//! hostname, and the resources in it report NONE: the member is left out of the report rather
//! than emptied. What is left out is a name there is; a secondary private address, which has
//! no name of its own, reports the member EMPTY whatever the VPC's attributes say, that
//! emptiness being a fact of the address rather than of the VPC.
//!
//! `enableDnsHostnames` is off on a VPC a caller creates and on for a default VPC (Amazon VPC
//! User Guide, "DNS attributes in your VPC"), so the rows below span both settings of each
//! attribute, reached through `ModifyVpcAttribute`, and read the interface back through the
//! two operations that report it: its own `DescribeNetworkInterfaces` and the projection
//! `DescribeInstances` carries of an interface an instance holds.

use super::ec2_query::{call, element, emulator, indexed};
use super::wire::{child_text, document, set_items};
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

/// Set the VPC attribute `attribute` of `vpc_id` to `value`.
async fn set_vpc_attribute(
    router: &MultiServiceRouter,
    case: &str,
    vpc_id: &str,
    attribute: &str,
    value: bool,
) {
    ok(
        router,
        case,
        "ModifyVpcAttribute",
        &[
            p("VpcId", vpc_id),
            p(&format!("{attribute}.Value"), value.to_string()),
        ],
    )
    .await;
}

/// One reported private address entry: whether it is the primary one, the address, and the
/// private DNS name the report carries for it — `None` when the member is absent entirely.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    primary: Option<String>,
    private_ip_address: Option<String>,
    private_dns_name: Option<String>,
}

/// The `privateIpAddressesSet` entries a response reports for the interface
/// `network_interface_id`, and the interface's own `privateDnsName` beside them — read
/// through the XML document, so the same reading serves the interface's own report and the
/// one nested inside a reported instance.
fn reported(case: &str, body: &str, network_interface_id: &str) -> (Option<String>, Vec<Entry>) {
    let parsed = document(case, body);
    let interface = parsed
        .descendants()
        .find(|node| {
            node.is_element()
                && child_text(*node, "networkInterfaceId").as_deref() == Some(network_interface_id)
        })
        .unwrap_or_else(|| panic!("case {case:?}: no interface {network_interface_id} in {body}"));
    let entries = set_items(interface, "privateIpAddressesSet")
        .into_iter()
        .map(|item| Entry {
            primary: child_text(item, "primary"),
            private_ip_address: child_text(item, "privateIpAddress"),
            private_dns_name: child_text(item, "privateDnsName"),
        })
        .collect();
    (child_text(interface, "privateDnsName"), entries)
}

/// The private IPv4 DNS hostname the Region resolves for `private_ip`: `ip-<dash-separated
/// address>` under the Region's private DNS domain, which is `<region>.compute.internal`
/// outside `us-east-1` (Amazon VPC User Guide, "DHCP option sets"). Written out here rather
/// than read from the crate, so a wrong name cannot assert against itself.
fn resolved_name(private_ip: &str) -> String {
    format!(
        "ip-{host}.{REGION}.compute.internal",
        host = private_ip.replace('.', "-")
    )
}

/// What the interface `network_interface_id` reports through its OWN describe, asserted
/// against the rule for a VPC that `resolves` private hostnames or does not.
async fn assert_interface_reports(
    router: &MultiServiceRouter,
    case: &str,
    network_interface_id: &str,
    resolves: bool,
) {
    let body = ok(
        router,
        case,
        "DescribeNetworkInterfaces",
        &indexed("NetworkInterfaceId", &[network_interface_id]),
    )
    .await;
    let (interface_name, entries) = reported(case, &body, network_interface_id);
    assert_names(case, resolves, interface_name, &entries);
}

/// RULE over one interface's reported names: the primary address carries the name the Region
/// resolves for it where the VPC resolves private hostnames and NO member at all where it
/// does not, every secondary address carries the member EMPTY either way, and the interface's
/// own name follows its primary address.
fn assert_names(
    case: &str,
    resolves: bool,
    interface_name: Option<String>,
    entries: &[Entry],
) {
    let primary = entries
        .iter()
        .find(|entry| entry.primary.as_deref() == Some("true"))
        .unwrap_or_else(|| panic!("case {case:?}: no primary address among {entries:?}"));
    let address = primary.private_ip_address.clone().unwrap_or_default();
    let expected = resolves.then(|| resolved_name(&address));
    assert_eq!(
        primary.private_dns_name, expected,
        "case {case:?}: expected the primary address to report {expected:?}, got {primary:?}"
    );
    assert_eq!(
        interface_name, expected,
        "case {case:?}: expected the interface itself to report {expected:?}, got \
         {interface_name:?}"
    );
    for secondary in entries
        .iter()
        .filter(|entry| entry.primary.as_deref() != Some("true"))
    {
        assert_eq!(
            secondary.private_dns_name.as_deref(),
            Some(""),
            "case {case:?}: a secondary address has no name of its own, so it reports the \
             member empty whatever the VPC resolves, got {secondary:?}"
        );
    }
}

/// One row: the DNS attributes in force on the interface's VPC, and whether that VPC resolves
/// Amazon-provided private DNS hostnames at all.
struct Row {
    case: &'static str,
    enable_dns_support: bool,
    enable_dns_hostnames: bool,
    resolves: bool,
}

/// The four settings of the pair, with the verdict the documented rule gives each: a name is
/// resolved only where DNS resolution AND DNS hostnames are both on.
const ROWS: &[Row] = &[
    Row {
        case: "a VPC as created: DNS resolution on, hostnames off",
        enable_dns_support: true,
        enable_dns_hostnames: false,
        resolves: false,
    },
    Row {
        case: "DNS hostnames turned on",
        enable_dns_support: true,
        enable_dns_hostnames: true,
        resolves: true,
    },
    Row {
        case: "DNS hostnames on but DNS resolution off",
        enable_dns_support: false,
        enable_dns_hostnames: true,
        resolves: false,
    },
    Row {
        case: "both attributes off",
        enable_dns_support: false,
        enable_dns_hostnames: false,
        resolves: false,
    },
];

#[tokio::test]
async fn an_interfaces_private_names_follow_its_vpcs_dns_attributes() {
    let (router, _engine) = emulator();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // One VPC per row, so no row's attributes reach another's interface.
        let vpc = ok(
            &router,
            case,
            "CreateVpc",
            &[p("CidrBlock", format!("10.{}.0.0/16", 80 + index))],
        )
        .await;
        let vpc_id = element(&vpc, "vpcId").expect("the create reports the VPC it minted");
        // `enableDnsHostnames` is off and `enableDnsSupport` on for a VPC a caller creates, so
        // only the attributes this row differs from that on are set — hostnames first, since
        // "you can only enable DNS hostnames if you've enabled DNS support"
        // (`ModifyVpcAttributeRequest$EnableDnsHostnames`).
        if row.enable_dns_hostnames {
            set_vpc_attribute(&router, case, &vpc_id, "EnableDnsHostnames", true).await;
        }
        if !row.enable_dns_support {
            set_vpc_attribute(&router, case, &vpc_id, "EnableDnsSupport", false).await;
        }
        let subnet = ok(
            &router,
            case,
            "CreateSubnet",
            &[
                p("VpcId", vpc_id.clone()),
                p("CidrBlock", format!("10.{}.1.0/24", 80 + index)),
            ],
        )
        .await;
        let subnet_id =
            element(&subnet, "subnetId").expect("the create reports the subnet it minted");

        // An interface holding a primary address and two secondary ones, so each row covers
        // both kinds of entry.
        let created = ok(
            &router,
            case,
            "CreateNetworkInterface",
            &[
                p("SubnetId", subnet_id.clone()),
                p("SecondaryPrivateIpAddressCount", "2"),
            ],
        )
        .await;
        let eni = element(&created, "networkInterfaceId")
            .expect("the create reports the interface it minted");
        // The create's own answer and every read of the same interface report one record.
        let (created_name, created_entries) = reported(case, &created, &eni);
        assert_eq!(
            created_entries.len(),
            3,
            "case {case:?}: expected the three addresses the create asked for, got \
             {created_entries:?}"
        );
        assert_names(case, row.resolves, created_name, &created_entries);
        assert_interface_reports(&router, case, &eni, row.resolves).await;
    }
}

#[tokio::test]
async fn turning_the_attribute_on_names_an_interface_that_already_exists() {
    let (router, _engine) = emulator();
    let case = "an interface created before the attribute was turned on";
    let vpc = ok(
        &router,
        case,
        "CreateVpc",
        &[p("CidrBlock", "10.90.0.0/16")],
    )
    .await;
    let vpc_id = element(&vpc, "vpcId").expect("the create reports the VPC it minted");
    let subnet = ok(
        &router,
        case,
        "CreateSubnet",
        &[
            p("VpcId", vpc_id.clone()),
            p("CidrBlock", "10.90.1.0/24"),
        ],
    )
    .await;
    let subnet_id = element(&subnet, "subnetId").expect("the create reports the subnet it minted");
    let created = ok(
        &router,
        case,
        "CreateNetworkInterface",
        &[
            p("SubnetId", subnet_id.clone()),
            p("SecondaryPrivateIpAddressCount", "1"),
        ],
    )
    .await;
    let eni = element(&created, "networkInterfaceId")
        .expect("the create reports the interface it minted");
    assert_interface_reports(&router, case, &eni, false).await;

    // A name is what the VPC's DNS answers with, so turning the attribute on gives the
    // interface that already exists its name, and turning it off takes it away again.
    set_vpc_attribute(&router, case, &vpc_id, "EnableDnsHostnames", true).await;
    assert_interface_reports(&router, "after turning hostnames on", &eni, true).await;
    set_vpc_attribute(&router, case, &vpc_id, "EnableDnsHostnames", false).await;
    assert_interface_reports(&router, "after turning hostnames off again", &eni, false).await;
}

#[tokio::test]
async fn an_instance_reports_its_interfaces_names_the_same_way() {
    let (router, _engine) = emulator();
    let case = "an instance in a VPC that resolves no private hostname";
    let vpc = ok(
        &router,
        case,
        "CreateVpc",
        &[p("CidrBlock", "10.91.0.0/16")],
    )
    .await;
    let vpc_id = element(&vpc, "vpcId").expect("the create reports the VPC it minted");
    let subnet = ok(
        &router,
        case,
        "CreateSubnet",
        &[
            p("VpcId", vpc_id.clone()),
            p("CidrBlock", "10.91.1.0/24"),
        ],
    )
    .await;
    let subnet_id = element(&subnet, "subnetId").expect("the create reports the subnet it minted");
    let launched = ok(
        &router,
        case,
        "RunInstances",
        &[
            // `RunInstances` only has to accept the id: which image the instance ran from has
            // no bearing on the names of its interface's addresses.
            p("ImageId", "ami-0123456789abcdef0"),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p("SubnetId", subnet_id.clone()),
        ],
    )
    .await;
    let instance_id =
        element(&launched, "instanceId").expect("the launch reports the instance it minted");
    let eni =
        super::ec2_query::primary_network_interface(&router, REGION, case, &instance_id).await;

    // The instance's projection of the interface and the interface's own report answer the
    // same names, before and after the attribute is turned on.
    for (case, resolves) in [
        ("the instance's interface with hostnames off", false),
        ("the instance's interface with hostnames on", true),
    ] {
        if resolves {
            set_vpc_attribute(&router, case, &vpc_id, "EnableDnsHostnames", true).await;
        }
        let described = ok(
            &router,
            case,
            "DescribeInstances",
            &indexed("InstanceId", &[&instance_id]),
        )
        .await;
        let (interface_name, entries) = reported(case, &described, &eni);
        assert_names(case, resolves, interface_name, &entries);
        assert_interface_reports(&router, case, &eni, resolves).await;
    }
}
