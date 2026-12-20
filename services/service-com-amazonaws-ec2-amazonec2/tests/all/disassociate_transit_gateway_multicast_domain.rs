// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `DisassociateTransitGatewayMulticastDomain`, read back through the
//! `GetTransitGatewayMulticastDomainAssociations` that reports a domain's associations, driven
//! over the wire the service actually speaks: `ec2Query` — an
//! `application/x-www-form-urlencoded` POST whose body carries `Action=…`, answered with XML
//! (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test: a disassociation takes down exactly the subnet associations the
//! request names, and only ones the domain actually holds through the attachment it names —
//! each is answered and persisted in the transient `disassociating` state with the clock owing
//! it the terminal `disassociated`, reaching which takes the record away, so the subnet can be
//! associated again and the domain deleted; anything that cannot be resolved is refused with
//! the code of the resource (or the member) at fault while NOTHING is written.
//!
//! Each table row is a distinct input along what that generalises over: how many subnets one
//! request names, in which order, whether it repeats one, whether the association it names has
//! settled yet, which of the resources cannot be resolved, whether a named value is an id of
//! its kind at all, and whether the subnet is one the domain holds an association for.

use ec2::ops::types::TransitGatewayVpcAttachment;
use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, INCORRECT_STATE, INVALID_PARAMETER_VALUE,
    INVALID_TRANSIT_GATEWAY_ATTACHMENT_ID_MALFORMED,
    INVALID_TRANSIT_GATEWAY_ATTACHMENT_ID_NOT_FOUND,
    INVALID_TRANSIT_GATEWAY_MULTICAST_DOMAIN_ID_MALFORMED,
    INVALID_TRANSIT_GATEWAY_MULTICAST_DOMAIN_ID_NOT_FOUND,
    MULTICAST_ASSOCIATION_STATE_ASSOCIATED, MULTICAST_ASSOCIATION_STATE_DISASSOCIATING,
    TRANSIT_GATEWAY_ATTACHMENT_RESOURCE_TYPE_VPC, TRANSIT_GATEWAY_ATTACHMENT_STATE_AVAILABLE,
    TRANSIT_GATEWAY_MULTICAST_DOMAIN_STATE_AVAILABLE, TransitGatewayAttachmentView,
    TransitGatewayMulticastDomainRecord,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message, indexed};
use super::rbin_retention_rules::poll_until;
use super::wire::{Param, param};

/// The ec2Query `Action` under test.
const ACTION: &str = "DisassociateTransitGatewayMulticastDomain";

/// The `Action` that makes the associations this one takes down.
const ASSOCIATE: &str = "AssociateTransitGatewayMulticastDomain";

/// The `Action` that reports a domain's associations, which every assertion about what is
/// still held reads.
const REPORT_ASSOCIATIONS: &str = "GetTransitGatewayMulticastDomainAssociations";

/// The `Action` that registers an interface with a multicast group of the domain, so a case can
/// ask what becomes of a registration made THROUGH an association that is taken down.
const REGISTER_MEMBERS: &str = "RegisterTransitGatewayMulticastGroupMembers";

/// The `Action` that reports those registrations.
const SEARCH_GROUPS: &str = "SearchTransitGatewayMulticastGroups";

/// A multicast group address inside the IPv4 multicast block the register documents.
const GROUP_IP_ADDRESS: &str = "224.0.1.10";

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The HTTP status EC2 answers `DryRunOperation` with: the request was refused because a
/// precondition the CALLER set holds, not because it was malformed.
const DRY_RUN_STATUS: u16 = 412;

/// The HTTP status EC2 answers every other refusal of this operation with.
const REFUSAL_STATUS: u16 = 400;

/// The code the request boundary refuses an absent `@required` member with, before any handler
/// of this service runs — EC2's own `MissingParameter`.
const BOUNDARY_MISSING_MEMBER: &str = "MissingParameter";

/// A well-formed EC2 id suffix — 17 lowercase hex digits — that nothing in this store mints, so
/// an id built from it is well formed and names no resource.
const UNKNOWN_SUFFIX: &str = "00000000000000000";

/// The transit gateway the fixture's attachments and domain belong to.
const TRANSIT_GATEWAY_ID: &str = "tgw-0123456789abcdef0";

/// How many subnets the fixture associates with the domain.
const SUBNETS: usize = 3;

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

/// A well-formed id of the kind `prefix` names that no resource of this store has.
fn unknown_id(prefix: &str) -> String {
    format!("{prefix}-{UNKNOWN_SUFFIX}")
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
            param("AvailabilityZone", "us-east-1a"),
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

/// A stored multicast domain in service, holding nothing until a call associates something.
fn empty_domain() -> TransitGatewayMulticastDomainRecord {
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
        associations: Vec::new(),
        pending: None,
    }
}

/// The network, the domain, the attachments and the associations every row is driven against.
struct Fixture {
    /// The multicast domain the associations were made in.
    domain_id: String,
    /// The attachment they were made through.
    attachment_id: String,
    /// A SECOND attachment of the same VPC, in service and holding no association of this
    /// domain — so an id that names a real attachment still names no association here.
    other_attachment_id: String,
    /// The VPC that attachment attaches.
    vpc_id: String,
    /// The associated subnets, in creation order.
    subnets: Vec<String>,
    /// A subnet of the same VPC that is NOT associated with the domain.
    unassociated_subnet: String,
}

impl Fixture {
    /// The subnets the indexes `named` stand for, in the order they are named.
    fn named(&self, named: &[usize]) -> Vec<String> {
        named.iter().map(|index| self.subnets[*index].clone()).collect()
    }
}

/// Seed [`Fixture`]: the network over the wire, the attachments and the domain through the
/// store's own writers, then the associations over the wire — so every association this
/// operation takes down was MADE by the operation that makes one.
async fn fixture(router: &MultiServiceRouter, engine: &engine::InMemoryEngine) -> Fixture {
    let vpc_id = create_vpc(router, "10.80.0.0/16").await;
    let mut subnets = Vec::with_capacity(SUBNETS);
    for index in 0..SUBNETS {
        subnets.push(create_subnet(router, &vpc_id, &format!("10.80.{}.0/24", index + 1)).await);
    }
    let unassociated_subnet = create_subnet(router, &vpc_id, "10.80.90.0/24").await;

    // Seeded inside a scope of its own, so the store's guard is released before the next call
    // is awaited.
    let (attachment_id, other_attachment_id, domain_id) = {
        let store = engine.state::<Ec2State>();
        let mut guard = store.lock();
        let attachment_id = guard
            .insert_transit_gateway_attachment(vpc_attachment(&vpc_id))
            .expect("the store holds the seeded attachment");
        let other_attachment_id = guard
            .insert_transit_gateway_attachment(vpc_attachment(&vpc_id))
            .expect("the store holds the second seeded attachment");
        let domain_id = guard
            .insert_transit_gateway_multicast_domain(empty_domain())
            .expect("the store holds the seeded multicast domain");
        (attachment_id, other_attachment_id, domain_id)
    };

    let named: Vec<&str> = subnets.iter().map(String::as_str).collect();
    ok_body(
        "the fixture's associations",
        router,
        ASSOCIATE,
        &association_params(&domain_id, &attachment_id, &named),
    )
    .await;

    Fixture {
        domain_id,
        attachment_id,
        other_attachment_id,
        vpc_id,
        subnets,
        unassociated_subnet,
    }
}

/// The request members one associate and one disassociate both carry.
fn association_params(domain_id: &str, attachment_id: &str, subnet_ids: &[&str]) -> Vec<Param> {
    let mut params = vec![
        param("TransitGatewayMulticastDomainId", domain_id),
        param("TransitGatewayAttachmentId", attachment_id),
    ];
    params.extend(indexed("SubnetIds", subnet_ids));
    params
}

/// The associations one domain holds right now, as `(subnet id, state)` pairs read straight out
/// of the store, sorted so a comparison is about what is held and not about the order it
/// happens to be stored in.
fn stored_associations(engine: &engine::InMemoryEngine, domain_id: &str) -> Vec<(String, String)> {
    let mut held: Vec<(String, String)> = engine
        .state::<Ec2State>()
        .lock()
        .transit_gateway_multicast_domains
        .get(domain_id)
        .into_iter()
        .flat_map(|domain| domain.associations.iter())
        .map(|association| (association.subnet_id.clone(), association.state.clone()))
        .collect();
    held.sort();
    held
}

/// The subnets `GetTransitGatewayMulticastDomainAssociations` reports for `domain_id`, sorted.
async fn reported_subnets(case: &str, router: &MultiServiceRouter, domain_id: &str) -> Vec<String> {
    let mut reported = elements(&report_body(case, router, domain_id).await, "subnetId");
    reported.sort();
    reported
}

/// That same report's body: the call that reports a domain's associations is also what
/// MATERIALISES a move the clock owes one, so every poll below drives it rather than reading the
/// store.
async fn report_body(case: &str, router: &MultiServiceRouter, domain_id: &str) -> String {
    ok_body(
        case,
        router,
        REPORT_ASSOCIATIONS,
        &[param("TransitGatewayMulticastDomainId", domain_id)],
    )
    .await
}

/// Look again until every association the domain reports is in force — the state the clock owes
/// one an associate left being carried out — so nothing a case asserts depends on how fast the
/// host runs.
async fn poll_until_settled(case: &str, router: &MultiServiceRouter, domain_id: &str) {
    let waiting_for = format!("every association of {domain_id} to be in force");
    poll_until(case, &waiting_for, || async {
        let states = elements(&report_body(case, router, domain_id).await, "state");
        !states.is_empty()
            && states
                .iter()
                .all(|state| state == MULTICAST_ASSOCIATION_STATE_ASSOCIATED)
    })
    .await;
}

/// Look again until the domain reports exactly `expected` — which is how the REMOVAL the clock
/// owes a disassociated association is waited for.
async fn poll_until_reported(
    case: &str,
    router: &MultiServiceRouter,
    domain_id: &str,
    expected: &[String],
) {
    let waiting_for = format!("{domain_id} to report exactly {expected:?}");
    poll_until(case, &waiting_for, || async {
        reported_subnets(case, router, domain_id).await == expected
    })
    .await;
}

/// One row of the success table: which of the fixture's subnets the request names, by index,
/// which the answer must carry, and whether the associations are left to settle first.
struct Row {
    /// What distinguishes this row.
    case: &'static str,
    /// Indexes into [`Fixture::subnets`], in the order the request names them.
    named: &'static [usize],
    /// The indexes the answer must report, in order.
    expected: &'static [usize],
    /// Whether the row waits for the associate's own clock-owed move before taking the
    /// association down.
    settled_first: bool,
}

/// The rows: one subnet, two in an order that is not the store's, every subnet associated, one
/// subnet named twice — which asks for ONE disassociation, not two — and one taken down while
/// its association is still being carried out.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one subnet of the three associated",
            named: &[0],
            expected: &[0],
            settled_first: true,
        },
        Row {
            case: "two subnets, named in an order of the caller's own",
            named: &[2, 0],
            expected: &[2, 0],
            settled_first: true,
        },
        Row {
            case: "every subnet the domain holds an association for",
            named: &[0, 1, 2],
            expected: &[0, 1, 2],
            settled_first: true,
        },
        Row {
            case: "one subnet named twice",
            named: &[1, 1],
            expected: &[1],
            settled_first: true,
        },
        Row {
            case: "a subnet whose association has not been left to settle",
            named: &[1],
            expected: &[1],
            settled_first: false,
        },
    ]
}

/// The rule's write half, over every row: the call answers one entry per subnet named, in the
/// request's order and in the transient state, under the domain, the attachment and the
/// resource that attachment attaches; the store holds those associations in that state and
/// every other one untouched; the clock then takes each named record away; and the subnet it
/// freed can be associated again.
#[tokio::test]
async fn disassociating_subnets_takes_down_exactly_the_associations_named() {
    for row in rows() {
        let case = row.case;
        let (router, engine) = super::ec2_query::emulator();
        let seeded = fixture(&router, &engine).await;
        let named = seeded.named(row.named);
        let named_refs: Vec<&str> = named.iter().map(String::as_str).collect();
        let expected = seeded.named(row.expected);

        if row.settled_first {
            // An association is in force only once the move the clock owes it falls due: the
            // CONDITION is looked for again until it holds.
            poll_until_settled(case, &router, &seeded.domain_id).await;
        }

        let body = ok_body(
            case,
            &router,
            ACTION,
            &association_params(&seeded.domain_id, &seeded.attachment_id, &named_refs),
        )
        .await;

        assert_eq!(
            elements(&body, "subnetId"),
            expected,
            "case {case:?}: expected exactly the subnets the request named, got {body}"
        );
        assert_eq!(
            elements(&body, "state"),
            vec![MULTICAST_ASSOCIATION_STATE_DISASSOCIATING.to_string(); expected.len()],
            "case {case:?}: every association taken down must report the transient state, got \
             {body}"
        );
        assert_eq!(
            element(&body, "transitGatewayMulticastDomainId").as_deref(),
            Some(seeded.domain_id.as_str()),
            "case {case:?}: expected the domain's own id, got {body}"
        );
        assert_eq!(
            element(&body, "transitGatewayAttachmentId").as_deref(),
            Some(seeded.attachment_id.as_str()),
            "case {case:?}: expected the attachment's own id, got {body}"
        );
        assert_eq!(
            element(&body, "resourceId").as_deref(),
            Some(seeded.vpc_id.as_str()),
            "case {case:?}: expected the resource the attachment attaches, got {body}"
        );
        assert_eq!(
            element(&body, "resourceType").as_deref(),
            Some(TRANSIT_GATEWAY_ATTACHMENT_RESOURCE_TYPE_VPC),
            "case {case:?}: expected the attached resource's type, got {body}"
        );
        assert_eq!(
            element(&body, "resourceOwnerId").as_deref(),
            Some(engine::emulator_account_id()),
            "case {case:?}: expected the account that owns the attached resource, got {body}"
        );

        // The store holds exactly the named associations in the transient state; what the
        // request did not name is still there.
        let held = stored_associations(&engine, &seeded.domain_id);
        let taken_down: Vec<&(String, String)> = held
            .iter()
            .filter(|(_, state)| state == MULTICAST_ASSOCIATION_STATE_DISASSOCIATING)
            .collect();
        let mut owed = expected.clone();
        owed.sort();
        assert_eq!(
            taken_down
                .iter()
                .map(|(subnet_id, _)| subnet_id.clone())
                .collect::<Vec<String>>(),
            owed,
            "case {case:?}: the store must hold exactly the associations the call took down, got \
             {held:?}"
        );
        assert_eq!(
            held.len(),
            SUBNETS,
            "case {case:?}: an association the request did not name must be left as it was, got \
             {held:?}"
        );

        // The clock owes each the terminal state, which takes the record away whether or not
        // anybody calls again; the report of the domain's associations is what MATERIALISES the
        // move, so the condition is looked for through it.
        let left: Vec<String> = seeded
            .subnets
            .iter()
            .filter(|subnet_id| !expected.contains(subnet_id))
            .cloned()
            .collect();
        let mut remaining = left.clone();
        remaining.sort();
        poll_until_reported(case, &router, &seeded.domain_id, &remaining).await;
        assert_eq!(
            stored_associations(&engine, &seeded.domain_id).len(),
            left.len(),
            "case {case:?}: a disassociated association must be gone from the store too"
        );

        // The subnet the clock freed can be associated again — which is only true because the
        // record the first association wrote was released rather than parked.
        let again: Vec<&str> = expected.iter().map(String::as_str).collect();
        let reassociated = ok_body(
            case,
            &router,
            ASSOCIATE,
            &association_params(&seeded.domain_id, &seeded.attachment_id, &again),
        )
        .await;
        assert_eq!(
            elements(&reassociated, "subnetId"),
            expected,
            "case {case:?}: a freed subnet must be associable again, got {reassociated}"
        );
    }
}

/// One row of the refusal table: a request that cannot be served, and the code it is refused
/// with.
struct Refusal {
    /// What distinguishes this row.
    case: &'static str,
    /// The request, built from the seeded fixture.
    params: fn(&Fixture) -> Vec<Param>,
    /// The HTTP status the refusal carries.
    status: u16,
    /// The code the refusal carries.
    code: &'static str,
}

/// The rows: each resource unresolvable in turn, a value that is not an id of its kind for each
/// of the three id members, an attachment that holds no association of this domain, a subnet of
/// the same VPC that is not associated, a request mixing an associated subnet with one that is
/// not, a request naming no subnet at all, one past the batch ceiling, and two dry runs.
fn refusals() -> Vec<Refusal> {
    vec![
        Refusal {
            case: "a well-formed multicast domain id this account holds no domain for",
            params: |seeded| {
                association_params(
                    &unknown_id(ec2::state::TRANSIT_GATEWAY_MULTICAST_DOMAIN_ID_PREFIX),
                    &seeded.attachment_id,
                    &[seeded.subnets[0].as_str()],
                )
            },
            status: REFUSAL_STATUS,
            code: INVALID_TRANSIT_GATEWAY_MULTICAST_DOMAIN_ID_NOT_FOUND,
        },
        Refusal {
            case: "a value that is not a multicast domain id at all",
            params: |seeded| {
                association_params(
                    "tgw-mcast-domain-not-hex",
                    &seeded.attachment_id,
                    &[seeded.subnets[0].as_str()],
                )
            },
            status: REFUSAL_STATUS,
            code: INVALID_TRANSIT_GATEWAY_MULTICAST_DOMAIN_ID_MALFORMED,
        },
        Refusal {
            case: "a well-formed attachment id this account holds no attachment for",
            params: |seeded| {
                association_params(
                    &seeded.domain_id,
                    &unknown_id(ec2::state::TRANSIT_GATEWAY_ATTACHMENT_ID_PREFIX),
                    &[seeded.subnets[0].as_str()],
                )
            },
            status: REFUSAL_STATUS,
            code: INVALID_TRANSIT_GATEWAY_ATTACHMENT_ID_NOT_FOUND,
        },
        Refusal {
            case: "a value that is not a transit gateway attachment id at all",
            params: |seeded| {
                association_params(
                    &seeded.domain_id,
                    "tgw-attach-not-hex",
                    &[seeded.subnets[0].as_str()],
                )
            },
            status: REFUSAL_STATUS,
            code: INVALID_TRANSIT_GATEWAY_ATTACHMENT_ID_MALFORMED,
        },
        Refusal {
            // One id space serves every attachment, so this id names a real attachment of the
            // account — and still names no association of this domain.
            case: "an attachment this domain holds no association through",
            params: |seeded| {
                association_params(
                    &seeded.domain_id,
                    &seeded.other_attachment_id,
                    &[seeded.subnets[0].as_str()],
                )
            },
            status: REFUSAL_STATUS,
            code: INVALID_TRANSIT_GATEWAY_ATTACHMENT_ID_NOT_FOUND,
        },
        Refusal {
            case: "a subnet of the same VPC that is not associated with the domain",
            params: |seeded| {
                association_params(
                    &seeded.domain_id,
                    &seeded.attachment_id,
                    &[seeded.unassociated_subnet.as_str()],
                )
            },
            status: REFUSAL_STATUS,
            code: INVALID_PARAMETER_VALUE,
        },
        Refusal {
            case: "a well-formed subnet id this account holds no subnet for",
            params: |seeded| {
                association_params(
                    &seeded.domain_id,
                    &seeded.attachment_id,
                    &[&unknown_id("subnet")],
                )
            },
            status: REFUSAL_STATUS,
            code: INVALID_PARAMETER_VALUE,
        },
        Refusal {
            case: "a value that is not a subnet id at all",
            params: |seeded| {
                association_params(&seeded.domain_id, &seeded.attachment_id, &["not-a-subnet"])
            },
            status: REFUSAL_STATUS,
            code: ec2::state::INVALID_SUBNET_ID_MALFORMED,
        },
        Refusal {
            case: "one associated subnet and one the domain holds no association for",
            params: |seeded| {
                association_params(
                    &seeded.domain_id,
                    &seeded.attachment_id,
                    &[
                        seeded.subnets[0].as_str(),
                        seeded.unassociated_subnet.as_str(),
                    ],
                )
            },
            status: REFUSAL_STATUS,
            code: INVALID_PARAMETER_VALUE,
        },
        Refusal {
            // `SubnetIds` is `@required` but `clientOptional`, so where the refusal of a request
            // that names NO subnet comes from is worth pinning rather than assuming: over
            // ec2Query the boundary validator refuses it against the model's own `@required`
            // marking, so the handler's own empty-list guard is a safety net behind it and never
            // the wire answer.
            case: "a request naming no subnet at all",
            params: |seeded| {
                association_params(&seeded.domain_id, &seeded.attachment_id, &[])
            },
            status: REFUSAL_STATUS,
            code: BOUNDARY_MISSING_MEMBER,
        },
        Refusal {
            // The batch ceiling is the handler's own, the model publishing no length for the
            // list, so one id past it is refused for how many ids it names rather than for any
            // of them.
            case: "one subnet id past the batch ceiling",
            params: |seeded| {
                let ids: Vec<String> = (0..=ec2::state::MAX_RESOURCE_IDS)
                    .map(|index| format!("subnet-{index:017x}"))
                    .collect();
                let named: Vec<&str> = ids.iter().map(String::as_str).collect();
                association_params(&seeded.domain_id, &seeded.attachment_id, &named)
            },
            status: REFUSAL_STATUS,
            code: INVALID_PARAMETER_VALUE,
        },
        Refusal {
            case: "an authorized dry run of a request that would have succeeded",
            params: |seeded| {
                let mut params = association_params(
                    &seeded.domain_id,
                    &seeded.attachment_id,
                    &[seeded.subnets[0].as_str()],
                );
                params.push(param("DryRun", "true"));
                params
            },
            status: DRY_RUN_STATUS,
            code: ec2::state::DRY_RUN_OPERATION,
        },
        Refusal {
            case: "an authorized dry run naming a domain that does not exist",
            params: |seeded| {
                let mut params = association_params(
                    &unknown_id(ec2::state::TRANSIT_GATEWAY_MULTICAST_DOMAIN_ID_PREFIX),
                    &seeded.attachment_id,
                    &[seeded.subnets[0].as_str()],
                );
                params.push(param("DryRun", "true"));
                params
            },
            // The flag asks about PERMISSION, not about the resources the request names, so the
            // answer does not depend on whether they exist.
            status: DRY_RUN_STATUS,
            code: ec2::state::DRY_RUN_OPERATION,
        },
    ]
}

/// The rule's refusal half, over every row: the request is refused with the code of the resource
/// (or the member) at fault, and every association the domain held is left exactly as it was.
#[tokio::test]
async fn a_disassociation_that_cannot_be_served_is_refused_and_writes_nothing() {
    for refusal in refusals() {
        let case = refusal.case;
        let (router, engine) = super::ec2_query::emulator();
        let seeded = fixture(&router, &engine).await;

        let (status, body) = invoke(&router, ACTION, &(refusal.params)(&seeded)).await;
        assert_eq!(
            status, refusal.status,
            "case {case:?}: expected HTTP {expected}, got {status} with body {body}",
            expected = refusal.status
        );
        assert_eq!(
            error_code(&body),
            refusal.code,
            "case {case:?}: expected the code {expected:?}, got {body}",
            expected = refusal.code
        );
        let held = stored_associations(&engine, &seeded.domain_id);
        assert_eq!(
            held.iter()
                .filter(|(_, state)| state == MULTICAST_ASSOCIATION_STATE_DISASSOCIATING)
                .count(),
            0,
            "case {case:?}: a refused disassociation must take nothing down, got {held:?}"
        );
        assert_eq!(
            held.len(),
            SUBNETS,
            "case {case:?}: a refused disassociation must write nothing, got {held:?}"
        );
    }
}

/// An association already on its way out is not taken down twice: the second call is refused for
/// the state that association is in, and it neither restarts the clock nor reports a
/// disassociation it did not perform.
#[tokio::test]
async fn a_second_disassociation_of_a_settling_association_is_refused() {
    let case = "the same subnet twice, in two calls";
    let (router, engine) = super::ec2_query::emulator();
    let seeded = fixture(&router, &engine).await;
    let subnet_id = seeded.subnets[0].clone();
    let params = association_params(&seeded.domain_id, &seeded.attachment_id, &[&subnet_id]);

    ok_body(case, &router, ACTION, &params).await;
    let (status, body) = invoke(&router, ACTION, &params).await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {case:?}: expected HTTP {REFUSAL_STATUS} for an association already settling, got \
         {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        INCORRECT_STATE,
        "case {case:?}: expected the incorrect-state code, got {body}"
    );
    let message = error_message(&body);
    assert!(
        message.contains(&subnet_id)
            && message.contains(MULTICAST_ASSOCIATION_STATE_DISASSOCIATING),
        "case {case:?}: the refusal must name the subnet and the state it is in, got {message:?}"
    );
}

/// A group registration is reached THROUGH a subnet association, so once the clock has ended
/// that association the registration made through it is gone with it — read back through the
/// search that reports a domain's groups.
#[tokio::test]
async fn a_registration_made_through_an_association_goes_with_it() {
    let case = "a registered interface in a subnet that is disassociated";
    let (router, engine) = super::ec2_query::emulator();
    let seeded = fixture(&router, &engine).await;
    let subnet_id = seeded.subnets[0].clone();
    let interface_id = create_interface(&router, &subnet_id).await;

    // A register is admissible only through an association in force, so the condition is waited
    // for rather than a span.
    poll_until_settled(case, &router, &seeded.domain_id).await;
    let registered = ok_body(
        case,
        &router,
        REGISTER_MEMBERS,
        &[
            param("TransitGatewayMulticastDomainId", &seeded.domain_id),
            param("GroupIpAddress", GROUP_IP_ADDRESS),
            param("NetworkInterfaceIds.1", &interface_id),
        ],
    )
    .await;
    assert!(
        registered.contains(&interface_id),
        "case {case:?}: the register must report the interface it registered, got {registered}"
    );

    ok_body(
        case,
        &router,
        ACTION,
        &association_params(&seeded.domain_id, &seeded.attachment_id, &[&subnet_id]),
    )
    .await;
    let left: Vec<String> = seeded
        .subnets
        .iter()
        .filter(|reported| *reported != &subnet_id)
        .cloned()
        .collect();
    let mut remaining = left;
    remaining.sort();
    poll_until_reported(case, &router, &seeded.domain_id, &remaining).await;

    let searched = ok_body(
        case,
        &router,
        SEARCH_GROUPS,
        &[param("TransitGatewayMulticastDomainId", &seeded.domain_id)],
    )
    .await;
    assert!(
        !searched.contains(&interface_id),
        "case {case:?}: a registration made through an ended association must be gone, got \
         {searched}"
    );
}

