// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `RegisterTransitGatewayMulticastGroupMembers`, read back through the
//! `SearchTransitGatewayMulticastGroups` its own documentation points at ("After you add the
//! members, use SearchTransitGatewayMulticastGroups to verify that the members were added to
//! the transit gateway multicast group"), driven over the wire the service actually speaks:
//! `ec2Query` — an `application/x-www-form-urlencoded` POST whose body carries `Action=…`,
//! answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test: a register of group MEMBERS records, in the multicast domain the
//! request names, ONE entry per (group address, network interface) it names — each resolved
//! through that domain's own settled subnet association, so the subnet, the attachment reaching
//! it, the resource that attachment attaches and the account owning it are read off the
//! association rather than off the request — and the entry reports the interface on the MEMBER
//! side of the group and on that side only; the entry belongs to the domain it was made in and
//! to no other, and no entry is made at all where the association that would reach the
//! interface is not yet in force.
//!
//! Each table row is a distinct input along what that generalises over: which group address
//! (both published bounds of the IPv4 multicast block and one inside it, both bounds of the
//! IPv6 multicast space and one inside it, and an address one below each space), how many
//! interfaces one call names, in which order, and with an id repeated. Every registration is
//! MADE over the wire and read back through the search, so a report of anything the store does
//! not hold fails the suite.

use std::time::Duration;

use ec2::ops::types::{MEMBERSHIP_TYPE_VALUES, TransitGatewayVpcAttachment};
use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, INCORRECT_STATE, INVALID_PARAMETER_VALUE,
    MULTICAST_ASSOCIATION_STATE_ASSOCIATED, MULTICAST_ASSOCIATION_STATE_ASSOCIATING,
    MULTICAST_MEMBERSHIP_TYPE_STATIC, MulticastDomainAssociationRecord,
    TRANSIT_GATEWAY_ATTACHMENT_RESOURCE_TYPE_VPC, TRANSIT_GATEWAY_ATTACHMENT_STATE_AVAILABLE,
    TRANSIT_GATEWAY_MULTICAST_DOMAIN_STATE_AVAILABLE, TRANSITION_DELAY,
    TransitGatewayAttachmentView, TransitGatewayMulticastDomainRecord,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, filters, indexed};
use super::wire::{Param, child, child_text, document, param, set_items};

/// The ec2Query `Action` under test.
const ACTION: &str = "RegisterTransitGatewayMulticastGroupMembers";

/// The `Action` that reads the registrations back.
const SEARCH: &str = "SearchTransitGatewayMulticastGroups";

/// The `Action` that associates the subnets a registration is resolved through.
const ASSOCIATE: &str = "AssociateTransitGatewayMulticastDomain";

/// The `Action` that reports those associations, which the fixture polls for the state the
/// clock owes them.
const REPORT_ASSOCIATIONS: &str = "GetTransitGatewayMulticastDomainAssociations";

/// The Region every call here is signed for, and the zone the network lives in.
const REGION: &str = "us-east-1";
const ZONE: &str = "us-east-1a";

/// The HTTP status EC2 answers the refusals here with.
const REFUSAL_STATUS: u16 = 400;

/// How many associated subnets — and so how many registrable interfaces — the fixture holds.
const INTERFACES: usize = 2;

/// The transit gateway the fixture's attachment and domains belong to.
const TRANSIT_GATEWAY_ID: &str = "tgw-0123456789abcdef0";

/// The deadline the poll below gives up at: a large multiple of the service's own transition
/// span, so an assertion is about the state the clock owes and never about how fast the host
/// runs.
fn move_deadline() -> Duration {
    TRANSITION_DELAY * 120
}

/// How long the poll below waits between two reads.
fn poll_interval() -> Duration {
    TRANSITION_DELAY / 20
}

/// One call of `action` signed for the Region above.
async fn invoke(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One successful call of `action`, as its body.
async fn ok_body(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = invoke(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The VPC `CreateVpc` makes for `cidr_block`.
async fn create_vpc(router: &MultiServiceRouter, cidr_block: &str) -> String {
    let body = ok_body(
        "the network",
        router,
        "CreateVpc",
        &[param("CidrBlock", cidr_block)],
    )
    .await;
    element(&body, "vpcId").unwrap_or_else(|| panic!("CreateVpc answered no vpcId: {body}"))
}

/// The subnet `CreateSubnet` makes in `vpc_id`.
async fn create_subnet(router: &MultiServiceRouter, vpc_id: &str, cidr_block: &str) -> String {
    let body = ok_body(
        "the network",
        router,
        "CreateSubnet",
        &[
            param("VpcId", vpc_id),
            param("CidrBlock", cidr_block),
            param("AvailabilityZone", ZONE),
        ],
    )
    .await;
    element(&body, "subnetId").unwrap_or_else(|| panic!("CreateSubnet answered no subnetId: {body}"))
}

/// The network interface `CreateNetworkInterface` makes in `subnet_id`.
async fn create_interface(router: &MultiServiceRouter, subnet_id: &str) -> String {
    let body = ok_body(
        "the network",
        router,
        "CreateNetworkInterface",
        &[param("SubnetId", subnet_id)],
    )
    .await;
    element(&body, "networkInterfaceId")
        .unwrap_or_else(|| panic!("CreateNetworkInterface answered no networkInterfaceId: {body}"))
}

/// An `available` VPC attachment of `vpc_id`, as it is stored.
fn vpc_attachment(vpc_id: &str) -> TransitGatewayAttachmentView {
    TransitGatewayAttachmentView::Vpc(TransitGatewayVpcAttachment {
        transit_gateway_id: Some(TRANSIT_GATEWAY_ID.to_string()),
        vpc_id: Some(vpc_id.to_string()),
        // The VPC is one this account created over the wire, so the attachment names this
        // account as the owner of what it attaches.
        vpc_owner_id: Some(engine::emulator_account_id().to_string()),
        state: Some(TRANSIT_GATEWAY_ATTACHMENT_STATE_AVAILABLE.to_string()),
        ..Default::default()
    })
}

/// A stored multicast domain in service, holding the associations `associations`.
fn domain_holding(
    associations: Vec<MulticastDomainAssociationRecord>,
) -> TransitGatewayMulticastDomainRecord {
    TransitGatewayMulticastDomainRecord {
        // The store mints the id; what a writer puts here is replaced by it.
        transit_gateway_multicast_domain_id: String::new(),
        transit_gateway_id: TRANSIT_GATEWAY_ID.to_string(),
        // Seeded rather than created, so the facts a create records carry no value here.
        transit_gateway_multicast_domain_arn: None,
        owner_id: engine::emulator_account_id().to_string(),
        options: None,
        state: TRANSIT_GATEWAY_MULTICAST_DOMAIN_STATE_AVAILABLE.to_string(),
        creation_time: None,
        tags: None,
        associations,
        pending: None,
    }
}

/// One association of `subnet_id` that is still being carried out and that the clock owes
/// nothing, so it stays in that transient state however long the suite takes.
fn unsettled_association(
    attachment_id: &str,
    vpc_id: &str,
    subnet_id: &str,
) -> MulticastDomainAssociationRecord {
    MulticastDomainAssociationRecord {
        transit_gateway_attachment_id: attachment_id.to_string(),
        resource_id: vpc_id.to_string(),
        resource_type: TRANSIT_GATEWAY_ATTACHMENT_RESOURCE_TYPE_VPC.to_string(),
        resource_owner_id: engine::emulator_account_id().to_string(),
        subnet_id: subnet_id.to_string(),
        state: MULTICAST_ASSOCIATION_STATE_ASSOCIATING.to_string(),
        pending: None,
    }
}

/// The network, the domains, the associations and the interfaces every row is driven against.
struct Fixture {
    /// The domain the registrations are made in.
    domain_id: String,
    /// A SECOND domain associated with the very same subnets, so it could serve the same
    /// request — and holds nothing until it is asked to.
    other_domain_id: String,
    /// A domain whose one association of [`Self::interfaces`]`[0]`'s subnet has not settled.
    unsettled_domain_id: String,
    /// The attachment the subnets are associated through.
    attachment_id: String,
    /// The VPC that attachment attaches.
    vpc_id: String,
    /// The associated subnets, in the order they were created.
    subnets: Vec<String>,
    /// One interface per associated subnet, in the same order.
    interfaces: Vec<String>,
}

impl Fixture {
    /// The interfaces the indexes `named` stand for, in the order they are named.
    fn named_interfaces(&self, named: &[usize]) -> Vec<String> {
        named
            .iter()
            .map(|index| self.interfaces[*index].clone())
            .collect()
    }
}

/// Seed [`Fixture`]: the network and its interfaces over the wire, the attachment and the three
/// domains through the store's own writers, then the two domains' associations over the wire —
/// so every association a registration resolves through was MADE by the operation that makes
/// one — polled until the clock has settled each of them.
async fn fixture(router: &MultiServiceRouter, engine: &engine::InMemoryEngine) -> Fixture {
    let vpc_id = create_vpc(router, "10.70.0.0/16").await;
    let mut subnets = Vec::with_capacity(INTERFACES);
    let mut interfaces = Vec::with_capacity(INTERFACES);
    for index in 0..INTERFACES {
        let subnet_id = create_subnet(router, &vpc_id, &format!("10.70.{}.0/24", index + 1)).await;
        interfaces.push(create_interface(router, &subnet_id).await);
        subnets.push(subnet_id);
    }

    // The attachment and the domains are seeded through the store's own writers, inside a scope
    // of their own so the store's guard is released before the next call is awaited.
    let (attachment_id, domain_id, other_domain_id, unsettled_domain_id) = {
        let store = engine.state::<Ec2State>();
        let mut guard = store.lock();
        let attachment_id = guard
            .insert_transit_gateway_attachment(vpc_attachment(&vpc_id))
            .expect("the store holds the seeded attachment");
        let domain_id = guard
            .insert_transit_gateway_multicast_domain(domain_holding(Vec::new()))
            .expect("the store holds the seeded multicast domain");
        let other_domain_id = guard
            .insert_transit_gateway_multicast_domain(domain_holding(Vec::new()))
            .expect("the store holds the second seeded multicast domain");
        let unsettled_domain_id = guard
            .insert_transit_gateway_multicast_domain(domain_holding(vec![unsettled_association(
                &attachment_id,
                &vpc_id,
                &subnets[0],
            )]))
            .expect("the store holds the third seeded multicast domain");
        (
            attachment_id,
            domain_id,
            other_domain_id,
            unsettled_domain_id,
        )
    };

    let named: Vec<&str> = subnets.iter().map(String::as_str).collect();
    for associated_domain in [&domain_id, &other_domain_id] {
        let mut params = vec![
            param("TransitGatewayMulticastDomainId", associated_domain),
            param("TransitGatewayAttachmentId", &attachment_id),
        ];
        params.extend(indexed("SubnetIds", &named));
        ok_body("the fixture's associations", router, ASSOCIATE, &params).await;
    }

    // An association is in force only once the move the clock owes it falls due, and a
    // registration can only be made through one that is: the CONDITION is looked for again
    // until it holds, so nothing here depends on how fast the host runs.
    let case = "the fixture's associations settle";
    let deadline = tokio::time::Instant::now() + move_deadline();
    for associated_domain in [&domain_id, &other_domain_id] {
        loop {
            let mut report = vec![param("TransitGatewayMulticastDomainId", associated_domain)];
            report.extend(filters(&[(
                "state",
                &[MULTICAST_ASSOCIATION_STATE_ASSOCIATED],
            )]));
            let body = ok_body(case, router, REPORT_ASSOCIATIONS, &report).await;
            let parsed = document(case, &body);
            let settled = set_items(parsed.root_element(), "multicastDomainAssociations").len();
            if settled == subnets.len() {
                break;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "case {case:?}: every association must reach \
                 {MULTICAST_ASSOCIATION_STATE_ASSOCIATED:?}, {settled} of {expected} had",
                expected = subnets.len()
            );
            tokio::time::sleep(poll_interval()).await;
        }
    }

    Fixture {
        domain_id,
        other_domain_id,
        unsettled_domain_id,
        attachment_id,
        vpc_id,
        subnets,
        interfaces,
    }
}

/// The request members of one register of `named` as members of `group_ip_address` in
/// `domain_id`.
fn register_params(domain_id: &str, group_ip_address: &str, named: &[String]) -> Vec<Param> {
    let mut params = vec![
        param("TransitGatewayMulticastDomainId", domain_id),
        param("GroupIpAddress", group_ip_address),
    ];
    let named: Vec<&str> = named.iter().map(String::as_str).collect();
    params.extend(indexed("NetworkInterfaceIds", &named));
    params
}

/// What one register call answered, read out of its own result element so a member of the
/// answer is never confused with one of the same name elsewhere in the body.
struct Registered {
    /// `TransitGatewayMulticastRegisteredGroupMembers$TransitGatewayMulticastDomainId`.
    domain_id: Option<String>,
    /// `$GroupIpAddress`.
    group_ip_address: Option<String>,
    /// `$RegisteredNetworkInterfaceIds`, in the order the body reported them.
    interface_ids: Vec<String>,
}

/// One successful register call, as what it answered.
async fn registered(case: &str, router: &MultiServiceRouter, params: &[Param]) -> Registered {
    let body = ok_body(case, router, ACTION, params).await;
    let parsed = document(case, &body);
    let reported = child(parsed.root_element(), "registeredMulticastGroupMembers")
        .unwrap_or_else(|| panic!("case {case:?}: the register answered no members: {body}"));
    Registered {
        domain_id: child_text(reported, "transitGatewayMulticastDomainId"),
        group_ip_address: child_text(reported, "groupIpAddress"),
        interface_ids: set_items(reported, "registeredNetworkInterfaceIds")
            .into_iter()
            .map(|item| item.text().unwrap_or_default().to_string())
            .collect(),
    }
}

/// One group entry as the search answers it: every member of `TransitGatewayMulticastGroup`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct ReportedGroup {
    group_ip_address: Option<String>,
    network_interface_id: Option<String>,
    subnet_id: Option<String>,
    attachment_id: Option<String>,
    resource_id: Option<String>,
    resource_type: Option<String>,
    resource_owner_id: Option<String>,
    group_member: Option<String>,
    group_source: Option<String>,
    member_type: Option<String>,
    source_type: Option<String>,
}

/// The group entries one search of `domain_id` answered, with `extra` request members beside
/// the domain.
async fn searched(
    case: &str,
    router: &MultiServiceRouter,
    domain_id: &str,
    extra: Vec<Param>,
) -> Vec<ReportedGroup> {
    let mut params = vec![param("TransitGatewayMulticastDomainId", domain_id)];
    params.extend(extra);
    let body = ok_body(case, router, SEARCH, &params).await;
    let parsed = document(case, &body);
    set_items(parsed.root_element(), "multicastGroups")
        .into_iter()
        .map(|item| ReportedGroup {
            group_ip_address: child_text(item, "groupIpAddress"),
            network_interface_id: child_text(item, "networkInterfaceId"),
            subnet_id: child_text(item, "subnetId"),
            attachment_id: child_text(item, "transitGatewayAttachmentId"),
            resource_id: child_text(item, "resourceId"),
            resource_type: child_text(item, "resourceType"),
            resource_owner_id: child_text(item, "resourceOwnerId"),
            group_member: child_text(item, "groupMember"),
            group_source: child_text(item, "groupSource"),
            member_type: child_text(item, "memberType"),
            source_type: child_text(item, "sourceType"),
        })
        .collect()
}

/// How many group entries the STORE holds for `domain_id`, read straight out of it.
fn stored_count(engine: &engine::InMemoryEngine, domain_id: &str) -> usize {
    engine
        .state::<Ec2State>()
        .lock()
        .multicast_group_registrations_of(domain_id)
        .count()
}

/// The membership type a registration a caller MADE carries, taken from the model's own
/// `MembershipType` catalog (`smithy_query(query="shape",shape="MembershipType")`) rather than
/// written out by hand, so a renamed member fails the suite instead of passing against a stale
/// spelling.
fn membership_type() -> &'static str {
    MEMBERSHIP_TYPE_VALUES
        .iter()
        .find(|value| **value == MULTICAST_MEMBERSHIP_TYPE_STATIC)
        .unwrap_or_else(|| {
            panic!("{MULTICAST_MEMBERSHIP_TYPE_STATIC:?} is no MembershipType member")
        })
}

/// One row of the register table: the group the members are registered with, which of the
/// fixture's interfaces the call names, by index, and the indexes the answer must report.
struct Row {
    /// What distinguishes this row.
    case: &'static str,
    /// The group address the row registers with.
    group: &'static str,
    /// Indexes into [`Fixture::interfaces`], in the order the request names them.
    named: &'static [usize],
    /// The indexes the answer must report, in that order.
    expected: &'static [usize],
}

/// The rows. The group addresses span both published bounds of the IPv4 multicast block
/// `224.0.0.0/4` and of the IPv6 multicast space `ff00::/8` — the two spaces IANA reserves for
/// multicast, and so the only ones a multicast group is named in — plus an address inside each;
/// the interface lists span one interface, every interface of the network in an order of the
/// caller's own, and one id repeated, which asks for ONE registration.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one member of a group inside the IPv4 multicast block",
            group: "239.1.2.3",
            named: &[0],
            expected: &[0],
        },
        Row {
            case: "the first address of the IPv4 multicast block",
            group: "224.0.0.0",
            named: &[1, 0],
            // The group is answered as the store holds it, which is the order the registrations
            // were made in — the request's own.
            expected: &[1, 0],
        },
        Row {
            case: "the last address of the IPv4 multicast block",
            group: "239.255.255.255",
            named: &[1],
            expected: &[1],
        },
        Row {
            case: "the first address of the IPv6 multicast space",
            group: "ff00::",
            named: &[0, 1],
            expected: &[0, 1],
        },
        Row {
            case: "an address inside the IPv6 multicast space",
            group: "ff15::1:2:3",
            named: &[1],
            expected: &[1],
        },
        Row {
            case: "the last address of the IPv6 multicast space",
            group: "ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
            named: &[0],
            expected: &[0],
        },
        Row {
            case: "one member named twice",
            group: "232.0.0.1",
            named: &[0, 0],
            expected: &[0],
        },
    ]
}

/// The rule's write half, over every row: the register answers the group it registered the
/// members with, the store holds one entry per (group, interface) named, and the search reports
/// each of them on the MEMBER side only, under the association that reaches it.
#[tokio::test]
async fn registering_members_records_the_member_side_of_each_group_it_names() {
    let (router, engine) = super::ec2_query::emulator();
    let seeded = fixture(&router, &engine).await;
    let member_type = membership_type();
    let mut owed_entries = 0;

    for row in rows() {
        let case = row.case;
        let named = seeded.named_interfaces(row.named);
        let expected = seeded.named_interfaces(row.expected);

        let answered = registered(
            case,
            &router,
            &register_params(&seeded.domain_id, row.group, &named),
        )
        .await;
        assert_eq!(
            answered.domain_id.as_deref(),
            Some(seeded.domain_id.as_str()),
            "case {case:?}: expected the domain's own id, got {actual:?}",
            actual = answered.domain_id
        );
        assert_eq!(
            answered.group_ip_address.as_deref(),
            Some(row.group),
            "case {case:?}: expected the group's own address, got {actual:?}",
            actual = answered.group_ip_address
        );
        assert_eq!(
            answered.interface_ids, expected,
            "case {case:?}: expected the interfaces the group now holds as members, got {actual:?}",
            actual = answered.interface_ids
        );

        // And the search reports exactly those entries for that group, each one on the member
        // side and with every other value read off the association that reaches it.
        let mut reported = searched(
            case,
            &router,
            &seeded.domain_id,
            filters(&[("group-ip-address", &[row.group])]),
        )
        .await;
        reported.sort();
        let mut owed: Vec<ReportedGroup> = expected
            .iter()
            .enumerate()
            .map(|(position, network_interface_id)| ReportedGroup {
                group_ip_address: Some(row.group.to_string()),
                network_interface_id: Some(network_interface_id.clone()),
                subnet_id: Some(seeded.subnets[row.expected[position]].clone()),
                attachment_id: Some(seeded.attachment_id.clone()),
                resource_id: Some(seeded.vpc_id.clone()),
                resource_type: Some(TRANSIT_GATEWAY_ATTACHMENT_RESOURCE_TYPE_VPC.to_string()),
                resource_owner_id: Some(engine::emulator_account_id().to_string()),
                group_member: Some("true".to_string()),
                group_source: Some("false".to_string()),
                member_type: Some(member_type.to_string()),
                // Registered on the member side only, so the source side carries no type.
                source_type: None,
            })
            .collect();
        owed.sort();
        assert_eq!(
            reported, owed,
            "case {case:?}: the search must report exactly the members the register recorded"
        );

        owed_entries += expected.len();
        assert_eq!(
            stored_count(&engine, &seeded.domain_id),
            owed_entries,
            "case {case:?}: the domain must hold one entry per (group, interface) registered"
        );
    }
}

/// A registration belongs to the domain it was made in: a second domain associated with the very
/// same subnets — so one that could have served the same request — holds nothing until it is
/// asked to, and then holds its own entry beside the first domain's.
#[tokio::test]
async fn a_member_registration_lives_only_in_the_domain_it_was_made_in() {
    let case = "two domains reaching one interface";
    let group = "239.9.9.9";
    let (router, engine) = super::ec2_query::emulator();
    let seeded = fixture(&router, &engine).await;
    let named = seeded.named_interfaces(&[0]);

    registered(
        case,
        &router,
        &register_params(&seeded.domain_id, group, &named),
    )
    .await;

    assert_eq!(
        stored_count(&engine, &seeded.other_domain_id),
        0,
        "case {case:?}: a register names one domain, so the other holds nothing"
    );
    assert!(
        searched(case, &router, &seeded.other_domain_id, Vec::new())
            .await
            .is_empty(),
        "case {case:?}: the other domain must report no group at all"
    );

    let answered = registered(
        case,
        &router,
        &register_params(&seeded.other_domain_id, group, &named),
    )
    .await;
    assert_eq!(
        answered.interface_ids, named,
        "case {case:?}: the second domain must register the interface in its own right, got \
         {actual:?}",
        actual = answered.interface_ids
    );
    for domain_id in [&seeded.domain_id, &seeded.other_domain_id] {
        assert_eq!(
            stored_count(&engine, domain_id),
            1,
            "case {case:?}: each domain holds its own one entry for {domain_id}"
        );
    }
}

/// A domain reaches an interface only through an association that is IN FORCE: a register
/// through one that is still being carried out is refused for the state that association is in,
/// and records nothing anywhere.
#[tokio::test]
async fn a_member_registration_through_an_unsettled_association_is_refused() {
    let case = "an association still being carried out";
    let (router, engine) = super::ec2_query::emulator();
    let seeded = fixture(&router, &engine).await;
    let named = seeded.named_interfaces(&[0]);

    let (status, body) = invoke(
        &router,
        ACTION,
        &register_params(&seeded.unsettled_domain_id, "239.1.2.3", &named),
    )
    .await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        INCORRECT_STATE,
        "case {case:?}: expected the code {INCORRECT_STATE:?}, got {body}"
    );
    for domain_id in [
        &seeded.domain_id,
        &seeded.other_domain_id,
        &seeded.unsettled_domain_id,
    ] {
        assert_eq!(
            stored_count(&engine, domain_id),
            0,
            "case {case:?}: a refused register must record nothing, {domain_id} holds some"
        );
    }
}

/// One row of the refusal table: the group address the register names and nothing else about
/// the request, since every other value it carries is the fixture's own.
struct AddressRefusal {
    case: &'static str,
    group: &'static str,
}

/// The addresses that name no multicast group: the one below each multicast space's first
/// address, a unicast address of the network's own range, and a value that is no address at
/// all.
fn address_refusals() -> Vec<AddressRefusal> {
    vec![
        AddressRefusal {
            case: "one address below the IPv4 multicast block's first",
            group: "223.255.255.255",
        },
        AddressRefusal {
            case: "one address below the IPv6 multicast space's first",
            group: "feff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
        },
        AddressRefusal {
            case: "a unicast address of the network's own range",
            group: "10.70.1.17",
        },
        AddressRefusal {
            case: "a value that is no address at all",
            group: "not-an-address",
        },
    ]
}

/// A group is named by a multicast address and by nothing else: a register naming any other
/// value is refused on that member's value, and records nothing.
#[tokio::test]
async fn a_member_registration_of_no_multicast_group_is_refused() {
    let (router, engine) = super::ec2_query::emulator();
    let seeded = fixture(&router, &engine).await;
    let named = seeded.named_interfaces(&[0]);

    for refusal in address_refusals() {
        let case = refusal.case;
        let (status, body) = invoke(
            &router,
            ACTION,
            &register_params(&seeded.domain_id, refusal.group, &named),
        )
        .await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_PARAMETER_VALUE,
            "case {case:?}: expected the code {INVALID_PARAMETER_VALUE:?}, got {body}"
        );
        assert_eq!(
            stored_count(&engine, &seeded.domain_id),
            0,
            "case {case:?}: a refused register must record nothing"
        );
    }
}
