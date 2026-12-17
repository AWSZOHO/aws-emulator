// SPDX-License-Identifier: CC0-1.0

//! A security-group rule that REFERENCES a group of a PEERED VPC, driven over the wire the
//! service actually speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body
//! carries `Action=…`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The RULE under test: a security group rule may reference a security group of ANOTHER VPC of
//! the account when a VPC peering connection joins the two networks in the one state that
//! carries traffic between them — "a security group and the referenced security group must be in
//! the same VPC, or in peered VPCs" (the EC2 User Guide's security group rules) — whether or not
//! the request names the connection, since "the ID of the VPC peering connection, if applicable"
//! (`UserIdGroupPair$VpcPeeringConnectionId`) is a fact of the reference the service fills in.
//! The rule then RECORDS that network and that connection, which is what makes the referenced
//! group's own report name them ("describes the VPCs on the other side of a VPC peering …
//! connection that are referencing the security groups you've specified in this request",
//! `DescribeSecurityGroupReferences`), and the report is empty again once the rule is revoked. A
//! reference across networks no connection joins stays refused.
//!
//! The first table's rows are the WHOLE modelled `VpcPeeringConnectionStateReasonCode` catalog
//! rather than any one state, read from the model's own value list, so no row is the
//! specification; the states no implemented operation leaves a connection in are seeded through
//! the store the operations write into. Every row is driven through BOTH authorizes, which share
//! the one reference resolution. The second test drives the same rule end to end over the
//! operations alone — create, peer, accept, authorize, read back, revoke — in both directions of
//! the peering.

use std::time::{Duration, Instant};

use ec2::ops::types::{
    VPC_PEERING_CONNECTION_STATE_REASON_CODE_VALUES, VpcPeeringConnectionStateReason,
};
use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, TRANSITION_DELAY,
    VPC_PEERING_CONNECTION_STATE_ACTIVE, vpc_peering_connection_state_message,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, error_code, error_message};
use super::wire::{Param, child_text, document, param, set_items};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The two authorizes that store a rule, which share the one reference resolution, beside the
/// revoke that takes each back.
const AUTHORIZE_INGRESS: &str = "AuthorizeSecurityGroupIngress";
const AUTHORIZE_EGRESS: &str = "AuthorizeSecurityGroupEgress";
const REVOKE_INGRESS: &str = "RevokeSecurityGroupIngress";

/// The sentence EC2 answers a request naming two resources of different networks, spelled out
/// HERE rather than read from the service: a test that re-asserted the service's own constant
/// would pass however that constant were worded.
const DIFFERENT_NETWORKS_SENTENCE: &str =
    "You have specified two resources that belong to different networks.";

/// The class EC2 answers a reference its own network cannot see, spelled out here for the same
/// reason.
const INVALID_GROUP_NOT_FOUND: &str = "InvalidGroup.NotFound";

/// The deadline a poll gives up at: a large multiple of the service's own transition span, so an
/// assertion is about the state the clock owes and never about how fast the host runs.
fn move_deadline() -> Duration {
    TRANSITION_DELAY * 60
}

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One element of a response body, or a panic naming the case.
fn member(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// One VPC of `cidr_block` and one security group inside it: the two ids.
async fn network(case: &str, router: &MultiServiceRouter, cidr_block: &str) -> (String, String) {
    let created = ok(case, router, "CreateVpc", &[param("CidrBlock", cidr_block)]).await;
    let vpc_id = member(case, &created, "vpcId");
    let group = ok(
        case,
        router,
        "CreateSecurityGroup",
        &[
            param("VpcId", &vpc_id),
            param("GroupName", &format!("group-in-{cidr_block}")),
            param("GroupDescription", "a group a peered rule may reference"),
        ],
    )
    .await;
    let group_id = member(case, &group, "groupId");
    (vpc_id, group_id)
}

/// Peer `requester` with `accepter` and answer the `VpcPeeringConnectionId` the service minted.
async fn peer(
    case: &str,
    router: &MultiServiceRouter,
    requester: &str,
    accepter: &str,
) -> String {
    let body = ok(
        case,
        router,
        "CreateVpcPeeringConnection",
        &[param("VpcId", requester), param("PeerVpcId", accepter)],
    )
    .await;
    member(case, &body, "vpcPeeringConnectionId")
}

/// Write `code` into the stored connection `id`, the way the operation that moves a connection
/// into that state would — through the store those operations write into, which is what lets the
/// table below cover every member of the catalog, including the ones no implemented operation
/// reaches.
fn seed_status(engine: &engine::InMemoryEngine, id: &str, code: &str) {
    let store = engine.state::<Ec2State>();
    let mut guard = store.lock();
    let record = guard
        .vpc_peering_connections
        .get_mut(id)
        .unwrap_or_else(|| panic!("the store holds no peering connection {id}"));
    record.view.status = Some(VpcPeeringConnectionStateReason {
        code: Some(code.to_string()),
        // Through the service's own mapping from a status to the sentence beside it, so a seeded
        // connection is worded exactly as one an operation moved there.
        message: vpc_peering_connection_state_message(code, engine::emulator_account_id()),
    });
    // A connection parked in a state for a row owes the clock nothing: what is under test is the
    // state it IS in.
    record.pending = None;
}

/// The parameters one authorize of a rule referencing `referenced` on `port` carries.
fn reference_params(group_id: &str, referenced: &str, port: u16) -> Vec<Param> {
    vec![
        param("GroupId", group_id),
        param("IpPermissions.1.IpProtocol", "tcp"),
        param("IpPermissions.1.FromPort", &port.to_string()),
        param("IpPermissions.1.ToPort", &port.to_string()),
        param("IpPermissions.1.Groups.1.GroupId", referenced),
    ]
}

/// One reference the referenced group's own report names.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct ReferenceRow {
    /// "The ID of your security group" (`SecurityGroupReference$GroupId`) — the group that is
    /// referenced.
    group_id: String,
    /// "The ID of the VPC with the referencing security group"
    /// (`SecurityGroupReference$ReferencingVpcId`).
    referencing_vpc_id: Option<String>,
    /// "The ID of the VPC peering connection (if applicable)"
    /// (`SecurityGroupReference$VpcPeeringConnectionId`).
    vpc_peering_connection_id: Option<String>,
}

/// Every reference `DescribeSecurityGroupReferences` reports for `group_id`, sorted.
async fn referenced_by(
    case: &str,
    router: &MultiServiceRouter,
    group_id: &str,
) -> Vec<ReferenceRow> {
    let body = ok(
        case,
        router,
        "DescribeSecurityGroupReferences",
        &[param("GroupId.1", group_id)],
    )
    .await;
    let parsed = document(case, &body);
    let mut rows: Vec<ReferenceRow> = set_items(parsed.root_element(), "securityGroupReferenceSet")
        .into_iter()
        .map(|item| ReferenceRow {
            group_id: child_text(item, "groupId").unwrap_or_default(),
            referencing_vpc_id: child_text(item, "referencingVpcId"),
            vpc_peering_connection_id: child_text(item, "vpcPeeringConnectionId"),
        })
        .collect();
    rows.sort();
    rows
}

/// One referenced group as the rule that names it records it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct ReferencedPair {
    /// "The ID of the security group" (`UserIdGroupPair$GroupId`).
    group_id: String,
    /// "The ID of the VPC for the referenced security group, if applicable"
    /// (`UserIdGroupPair$VpcId`).
    vpc_id: Option<String>,
    /// "The ID of the VPC peering connection, if applicable"
    /// (`UserIdGroupPair$VpcPeeringConnectionId`).
    vpc_peering_connection_id: Option<String>,
    /// "The status of a VPC peering connection, if applicable"
    /// (`UserIdGroupPair$PeeringStatus`).
    peering_status: Option<String>,
}

/// What the group `group_id` reports about the groups its INBOUND rules reference — read off
/// `DescribeSecurityGroups`, so the rule the authorize stored is what is read back.
async fn referenced_pairs(
    case: &str,
    router: &MultiServiceRouter,
    group_id: &str,
) -> Vec<ReferencedPair> {
    let body = ok(
        case,
        router,
        "DescribeSecurityGroups",
        &[param("GroupId.1", group_id)],
    )
    .await;
    let parsed = document(case, &body);
    let group = parsed
        .descendants()
        .find(|node| {
            node.is_element() && child_text(*node, "groupId").as_deref() == Some(group_id)
        })
        .unwrap_or_else(|| panic!("case {case:?}: no group {group_id} in {body}"));
    let mut pairs: Vec<ReferencedPair> = set_items(group, "ipPermissions")
        .into_iter()
        .flat_map(|permission| set_items(permission, "groups"))
        .map(|pair| ReferencedPair {
            group_id: child_text(pair, "groupId").unwrap_or_default(),
            vpc_id: child_text(pair, "vpcId"),
            vpc_peering_connection_id: child_text(pair, "vpcPeeringConnectionId"),
            peering_status: child_text(pair, "peeringStatus"),
        })
        .collect();
    pairs.sort();
    pairs
}

/// Over the WHOLE peering-state catalog: a rule referencing a group of the peer VPC is stored
/// while the connection is `active` and refused in every other state, through both authorizes.
#[tokio::test]
async fn a_reference_across_a_peering_is_admitted_only_while_it_is_active() {
    for code in VPC_PEERING_CONNECTION_STATE_REASON_CODE_VALUES {
        let case = *code;
        let (router, engine) = super::ec2_query::emulator();
        let (referencing_vpc, referencing_group) = network(case, &router, "10.214.0.0/16").await;
        let (referenced_vpc, referenced_group) = network(case, &router, "10.215.0.0/16").await;
        let connection = peer(case, &router, &referencing_vpc, &referenced_vpc).await;
        seed_status(&engine, &connection, code);

        let served = *code == VPC_PEERING_CONNECTION_STATE_ACTIVE;
        let mut port = 7000;
        for action in [AUTHORIZE_INGRESS, AUTHORIZE_EGRESS] {
            port += 1;
            let params = reference_params(&referencing_group, &referenced_group, port);
            let (status, body) = call(&router, action, &params).await;
            if served {
                assert_eq!(
                    status, 200,
                    "case {case:?} through {action}: a peering in {code:?} joins the two \
                     networks, so the rule must be stored; got {status} with body {body}"
                );
                continue;
            }
            assert_eq!(
                status, 400,
                "case {case:?} through {action}: a peering in {code:?} carries nothing between \
                 the two networks, so the reference must be refused; got {status} with body \
                 {body}"
            );
            assert_eq!(
                error_code(&body).as_str(),
                INVALID_GROUP_NOT_FOUND,
                "case {case:?} through {action}: expected the not-found class EC2 answers a \
                 reference it cannot see, got {body}"
            );
            assert_eq!(
                error_message(&body),
                DIFFERENT_NETWORKS_SENTENCE,
                "case {case:?} through {action}: expected EC2's generic different-networks \
                 sentence, got {body}"
            );
        }

        // The referenced group's own report follows from the rules that were stored: it names
        // the referencing VPC and the connection only where the authorize was served.
        let reported = referenced_by(case, &router, &referenced_group).await;
        let expected: Vec<ReferenceRow> = if served {
            vec![ReferenceRow {
                group_id: referenced_group.clone(),
                referencing_vpc_id: Some(referencing_vpc.clone()),
                vpc_peering_connection_id: Some(connection.clone()),
            }]
        } else {
            Vec::new()
        };
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the referenced group's report to follow from the rules that \
             were stored, got {reported:?}"
        );
    }
}

/// End to end, over the operations alone: the reference is refused before the peering is active,
/// accepted once it is, reported by the referenced group with the connection it reaches over, and
/// gone again after the revoke — in both directions of the peering.
#[tokio::test]
async fn the_reference_appears_with_the_active_peering_and_clears_on_revoke() {
    // (case, whether the rule is held by the REQUESTER's group — the other row holds it in the
    //  accepter's, since a peering is between two VPCs rather than from one to the other)
    let rows: [(&str, bool); 2] = [
        ("a rule of the requester VPC referencing the accepter's group", true),
        ("a rule of the accepter VPC referencing the requester's group", false),
    ];

    for (case, from_requester) in rows {
        let (router, _engine) = super::ec2_query::emulator();
        let (requester_vpc, requester_group) = network(case, &router, "10.216.0.0/16").await;
        let (accepter_vpc, accepter_group) = network(case, &router, "10.217.0.0/16").await;
        let connection = peer(case, &router, &requester_vpc, &accepter_vpc).await;
        let (holder_vpc, holder_group, referenced_group) = if from_requester {
            (&requester_vpc, &requester_group, &accepter_group)
        } else {
            (&accepter_vpc, &accepter_group, &requester_group)
        };

        // Nobody has accepted the request yet, so the two networks are not joined and the
        // reference is one this network cannot see.
        let params = reference_params(holder_group, referenced_group, 443);
        let (status, body) = call(&router, AUTHORIZE_INGRESS, &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a peering nobody has accepted joins no networks, so the reference \
             must be refused; got {status} with body {body}"
        );
        assert_eq!(
            error_message(&body),
            DIFFERENT_NETWORKS_SENTENCE,
            "case {case:?}: expected EC2's generic different-networks sentence, got {body}"
        );

        ok(
            case,
            &router,
            "AcceptVpcPeeringConnection",
            &[param("VpcPeeringConnectionId", &connection)],
        )
        .await;

        // The acceptance STARTS the peering, which becomes active as the move the clock owes it
        // falls due: the CONDITION is looked for again until it holds, never waited out.
        let deadline = Instant::now() + move_deadline();
        let stored = loop {
            let (status, body) = call(&router, AUTHORIZE_INGRESS, &params).await;
            if status == 200 {
                break body;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the authorize was never served, last saw {status} with body \
                 {body}"
            );
            tokio::time::sleep(TRANSITION_DELAY / 10).await;
        };
        assert_eq!(
            element(&stored, "return").as_deref(),
            Some("true"),
            "case {case:?}: expected the authorize to answer true, got {stored}"
        );

        // The rule RECORDS the network it reaches into and the connection it reaches over,
        // without the request having named either.
        let pairs = referenced_pairs(case, &router, holder_group).await;
        assert_eq!(
            pairs,
            vec![ReferencedPair {
                group_id: referenced_group.clone(),
                vpc_id: Some(if from_requester {
                    accepter_vpc.clone()
                } else {
                    requester_vpc.clone()
                }),
                vpc_peering_connection_id: Some(connection.clone()),
                peering_status: Some(VPC_PEERING_CONNECTION_STATE_ACTIVE.to_string()),
            }],
            "case {case:?}: expected the stored rule to name the peer VPC and the connection"
        );

        let reported = referenced_by(case, &router, referenced_group).await;
        assert_eq!(
            reported,
            vec![ReferenceRow {
                group_id: referenced_group.clone(),
                referencing_vpc_id: Some(holder_vpc.clone()),
                vpc_peering_connection_id: Some(connection.clone()),
            }],
            "case {case:?}: expected the referenced group to name the referencing VPC and the \
             connection, got {reported:?}"
        );

        ok(case, &router, REVOKE_INGRESS, &params).await;
        let after = referenced_by(case, &router, referenced_group).await;
        assert!(
            after.is_empty(),
            "case {case:?}: expected the revoke to leave the referenced group with no \
             references, got {after:?}"
        );
    }
}
