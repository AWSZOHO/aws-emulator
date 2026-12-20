// SPDX-License-Identifier: CC0-1.0

//! The VPC-lookup read path, over a network a stack deployed.
//!
//! RULE: a network a stack has created is real state in AMAZON EC2, so each read of the
//! VPC-lookup path resolves it from that state and answers: `DescribeVpcs` reports the VPC
//! the documented filters select (its tag, its block, its state, whether it is the account's
//! default) with the block it was created with, `DescribeSubnets` reports exactly that VPC's
//! subnets with the zone each sits in, `DescribeRouteTables` reports for a subnet the table
//! its association governs it through — "each subnet in your VPC must be associated with a
//! route table[;] if a subnet is not explicitly associated with any route table, it is
//! implicitly associated with the main route table[;] this command does not return the subnet
//! ID for implicit associations" (`DescribeRouteTables`) — and `DescribeAvailabilityZones`
//! reports those zones as zones of the Region. Every one of those reads is decided against
//! the identity-based policies in force on the caller at the instant of the call, so a
//! session of a lookup role is either served the answer or refused with HTTP 403
//! `UnauthorizedOperation`: never left without one.
//!
//! The rows differ along what the rule generalises over: how many subnets the network
//! carries and across how many zones, the size of the blocks, and whether a subnet is
//! associated with a table of the stack's own or left to the VPC's main table — and, in the
//! second case, whether the stack's table carries a route to an internet gateway, the route
//! that tells a lookup a subnet group reaches the internet.
//!
//! `ec2_network_stack_resources.rs` pins that the VPC and the subnets a stack declares exist
//! in Amazon EC2 at all; what is pinned HERE is the rest of the lookup path over such a
//! network — which table governs which subnet, and the zone catalogue the subnets' zones come
//! out of — read both by the account's own credential and by an assumed lookup role whose
//! permission is taken away mid-flight.

use std::sync::Arc;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::physical_resource_id;
use crate::stack_lifecycle::{
    create_stack, ec2, ec2_as, iam, settled_stack, sts, xml_text, xml_texts, ACCOUNT_ID,
    AMBIENT_ACCESS_KEY_ID, REGION,
};

/// The logical id of the `AWS::EC2::VPC` every row declares, and of the route table the rows
/// associate a subnet with.
const VPC_LOGICAL_ID: &str = "Net";
const TABLE_LOGICAL_ID: &str = "Table";
/// The logical id of the `AWS::EC2::InternetGateway` a row with an internet route declares.
const GATEWAY_LOGICAL_ID: &str = "Gateway";

/// The destination the declared internet route matches on.
const INTERNET_DESTINATION: &str = "0.0.0.0/0";

/// The four reads the VPC lookup walks, each its own `ec2:` action.
const READS: [&str; 4] = [
    "DescribeAvailabilityZones",
    "DescribeRouteTables",
    "DescribeSubnets",
    "DescribeVpcs",
];

/// Amazon EC2's error code for a caller whose policies do not allow the action.
const UNAUTHORIZED_OPERATION: &str = "UnauthorizedOperation";

/// One subnet a row declares.
struct Subnet {
    logical_id: &'static str,
    cidr_block: &'static str,
    availability_zone: &'static str,
    /// Whether the template associates it with the stack's own route table. A subnet it does
    /// not associate is governed by the VPC's main route table instead.
    associated: bool,
}

/// One deployed network the reads resolve.
struct NetworkRow {
    case: &'static str,
    stack: &'static str,
    /// The value of the `Name` tag the template puts on the VPC, which the tag-filtered read
    /// selects it by.
    name_tag: &'static str,
    vpc_cidr: &'static str,
    subnets: &'static [Subnet],
    /// Whether the stack's route table carries a route to an internet gateway.
    internet_route: bool,
}

const NETWORK_ROWS: &[NetworkRow] = &[
    NetworkRow {
        case: "one subnet of its own table, with a route to an internet gateway",
        stack: "vpc-lookup-public-network",
        name_tag: "lookup-public",
        vpc_cidr: "10.93.0.0/16",
        subnets: &[Subnet {
            logical_id: "SubnetA",
            cidr_block: "10.93.0.0/24",
            availability_zone: "us-east-1a",
            associated: true,
        }],
        internet_route: true,
    },
    NetworkRow {
        case: "two subnets across two zones, one of the stack's table and one left to the \
               main table",
        stack: "vpc-lookup-mixed-network",
        name_tag: "lookup-mixed",
        vpc_cidr: "172.21.0.0/20",
        subnets: &[
            Subnet {
                logical_id: "SubnetA",
                cidr_block: "172.21.1.0/24",
                availability_zone: "us-east-1b",
                associated: true,
            },
            Subnet {
                logical_id: "SubnetB",
                cidr_block: "172.21.8.0/21",
                availability_zone: "us-east-1c",
                associated: false,
            },
        ],
        internet_route: false,
    },
];

/// The emulator the rows drive: CloudFormation beside the services the rule spans on ONE
/// shared engine — Amazon EC2, which owns the network a stack deploys, and the IAM and STS
/// services that hold the lookup role, its policies and the session minted of it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(engine),
    );
    router
}

/// The template `row` deploys: the VPC carrying its `Name` tag, a route table of its own, the
/// subnets it declares, an association for each subnet the row associates, and — where the row
/// asks for one — an internet gateway attached to the VPC with the default route to it.
fn template(row: &NetworkRow) -> String {
    let mut resources = serde_json::Map::new();
    resources.insert(
        VPC_LOGICAL_ID.to_string(),
        json!({
            "Type": "AWS::EC2::VPC",
            "Properties": {
                "CidrBlock": row.vpc_cidr,
                "Tags": [{"Key": "Name", "Value": row.name_tag}]
            }
        }),
    );
    resources.insert(
        TABLE_LOGICAL_ID.to_string(),
        json!({
            "Type": "AWS::EC2::RouteTable",
            "Properties": {"VpcId": {"Ref": VPC_LOGICAL_ID}}
        }),
    );
    if row.internet_route {
        resources.insert(
            GATEWAY_LOGICAL_ID.to_string(),
            json!({"Type": "AWS::EC2::InternetGateway"}),
        );
        resources.insert(
            "Attachment".to_string(),
            json!({
                "Type": "AWS::EC2::VPCGatewayAttachment",
                "Properties": {
                    "VpcId": {"Ref": VPC_LOGICAL_ID},
                    "InternetGatewayId": {"Ref": GATEWAY_LOGICAL_ID}
                }
            }),
        );
        resources.insert(
            "DefaultRoute".to_string(),
            json!({
                "Type": "AWS::EC2::Route",
                "DependsOn": "Attachment",
                "Properties": {
                    "RouteTableId": {"Ref": TABLE_LOGICAL_ID},
                    "DestinationCidrBlock": INTERNET_DESTINATION,
                    "GatewayId": {"Ref": GATEWAY_LOGICAL_ID}
                }
            }),
        );
    }
    for subnet in row.subnets {
        resources.insert(
            subnet.logical_id.to_string(),
            json!({
                "Type": "AWS::EC2::Subnet",
                "Properties": {
                    "VpcId": {"Ref": VPC_LOGICAL_ID},
                    "CidrBlock": subnet.cidr_block,
                    "AvailabilityZone": subnet.availability_zone
                }
            }),
        );
        if subnet.associated {
            resources.insert(
                format!("{}Association", subnet.logical_id),
                json!({
                    "Type": "AWS::EC2::SubnetRouteTableAssociation",
                    "Properties": {
                        "SubnetId": {"Ref": subnet.logical_id},
                        "RouteTableId": {"Ref": TABLE_LOGICAL_ID}
                    }
                }),
            );
        }
    }
    json!({"Resources": resources}).to_string()
}

/// Deploy `row`'s network and wait for the create to settle, asserting it completed.
async fn deploy_network(router: &MultiServiceRouter, row: &NetworkRow) {
    let (status, created) = create_stack(router, row.stack, &template(row), &[]).await;
    assert_eq!(
        status, 200,
        "case {:?}: CreateStack must answer 200, got {status} {created}",
        row.case
    );
    let settled = settled_stack(router, row.case, row.stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {:?}: expected the network's create to complete, got {settled}",
        row.case
    );
}

/// The ids `row`'s deployed network published: its VPC, its own route table, and one id per
/// declared subnet, in the order the row declares them.
async fn deployed_ids(
    router: &MultiServiceRouter,
    row: &NetworkRow,
) -> (String, String, Vec<String>) {
    let vpc_id = physical_resource_id(router, row.case, row.stack, VPC_LOGICAL_ID).await;
    let table_id = physical_resource_id(router, row.case, row.stack, TABLE_LOGICAL_ID).await;
    let mut subnet_ids = Vec::new();
    for subnet in row.subnets {
        subnet_ids.push(physical_resource_id(router, row.case, row.stack, subnet.logical_id).await);
    }
    (vpc_id, table_id, subnet_ids)
}

/// One EC2 read that must be served, answered with its body.
async fn served(
    router: &MultiServiceRouter,
    case: &str,
    access_key_id: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (status, body) = ec2_as(router, access_key_id, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must be served, got {status} {body}"
    );
    body
}

/// Every distinct `<tag>` text of an answer, sorted: an ec2Query answer repeats an id inside
/// the nested sets of the resource that carries it (a route table's own id appears again on
/// each of its associations), so what a read REPORTED is the set of those texts.
fn distinct(body: &str, tag: &str) -> Vec<String> {
    let mut texts = xml_texts(body, tag);
    texts.sort();
    texts.dedup();
    texts
}

/// `values`, sorted — for comparing a reported set against the ids a stack published.
fn sorted(values: &[String]) -> Vec<String> {
    let mut sorted = values.to_vec();
    sorted.sort();
    sorted
}

/// RULE (the reporting half): every read of the lookup path resolves the deployed network out
/// of Amazon EC2's own state — the VPC its filters select, with the block, the state and the
/// default flag it was created with; the subnets of exactly that VPC, each in the zone it was
/// placed in; the table each subnet's association governs it through, which is the VPC's main
/// table for a subnet with no association of its own; and the zones those subnets sit in,
/// reported as zones of the Region.
#[tokio::test]
async fn the_lookup_reads_resolve_the_network_a_stack_deployed() {
    let router = emulator();
    for row in NETWORK_ROWS {
        let case = row.case;
        deploy_network(&router, row).await;
        let (vpc_id, table_id, subnet_ids) = deployed_ids(&router, row).await;

        // The VPC the lookup's tag filter selects is the one the stack created.
        let body = served(
            &router,
            case,
            AMBIENT_ACCESS_KEY_ID,
            "DescribeVpcs",
            &[
                ("Filter.1.Name", "tag:Name"),
                ("Filter.1.Value.1", row.name_tag),
            ],
        )
        .await;
        assert_eq!(
            distinct(&body, "vpcId"),
            vec![vpc_id.clone()],
            "case {case:?}: expected exactly {vpc_id} to carry the Name tag {:?}, got {body}",
            row.name_tag
        );
        assert_eq!(
            xml_text(&body, "cidrBlock").as_deref(),
            Some(row.vpc_cidr),
            "case {case:?}: expected the declared block {}, got {body}",
            row.vpc_cidr
        );

        // ...and it is the same VPC the block, the state and the default flag select, so what
        // the answer reports about it is what the read can be narrowed by.
        let body = served(
            &router,
            case,
            AMBIENT_ACCESS_KEY_ID,
            "DescribeVpcs",
            &[
                ("Filter.1.Name", "cidr"),
                ("Filter.1.Value.1", row.vpc_cidr),
                ("Filter.2.Name", "state"),
                ("Filter.2.Value.1", "available"),
                ("Filter.3.Name", "is-default"),
                ("Filter.3.Value.1", "false"),
            ],
        )
        .await;
        assert_eq!(
            distinct(&body, "vpcId"),
            vec![vpc_id.clone()],
            "case {case:?}: expected the available, non-default VPC of {} to be {vpc_id}, got \
             {body}",
            row.vpc_cidr
        );

        // The subnets of that VPC are exactly the ones the stack declared.
        let body = served(
            &router,
            case,
            AMBIENT_ACCESS_KEY_ID,
            "DescribeSubnets",
            &[("Filter.1.Name", "vpc-id"), ("Filter.1.Value.1", &vpc_id)],
        )
        .await;
        assert_eq!(
            distinct(&body, "subnetId"),
            sorted(&subnet_ids),
            "case {case:?}: expected the subnets of {vpc_id} to be {subnet_ids:?}, got {body}"
        );

        for (subnet, subnet_id) in row.subnets.iter().zip(&subnet_ids) {
            let case = format!("{case} / {}", subnet.logical_id);
            // The zone the subnet sits in, and the Region's catalogue that names that zone:
            // the two readings a lookup resolves a subnet group's zones through.
            let body = served(
                &router,
                &case,
                AMBIENT_ACCESS_KEY_ID,
                "DescribeSubnets",
                &[("SubnetId.1", subnet_id)],
            )
            .await;
            assert_eq!(
                xml_text(&body, "availabilityZone").as_deref(),
                Some(subnet.availability_zone),
                "case {case:?}: expected the declared zone {}, got {body}",
                subnet.availability_zone
            );
            assert_eq!(
                xml_text(&body, "cidrBlock").as_deref(),
                Some(subnet.cidr_block),
                "case {case:?}: expected the declared block {}, got {body}",
                subnet.cidr_block
            );
            let zones = served(
                &router,
                &case,
                AMBIENT_ACCESS_KEY_ID,
                "DescribeAvailabilityZones",
                &[("ZoneName.1", subnet.availability_zone)],
            )
            .await;
            assert_eq!(
                distinct(&zones, "zoneName"),
                vec![subnet.availability_zone.to_string()],
                "case {case:?}: expected {} among the Region's zones, got {zones}",
                subnet.availability_zone
            );
            assert_eq!(
                xml_text(&zones, "zoneState").as_deref(),
                Some("available"),
                "case {case:?}: expected the zone to be available, got {zones}"
            );
            assert_eq!(
                xml_text(&zones, "regionName").as_deref(),
                Some(REGION),
                "case {case:?}: expected the zone to be reported in {REGION}, got {zones}"
            );

            // Which table governs the subnet: the stack's own where the template associated
            // it, and no table at all where it did not — an implicit association carries no
            // subnet id, so the subnet-filtered read reports nothing for one.
            let tables = served(
                &router,
                &case,
                AMBIENT_ACCESS_KEY_ID,
                "DescribeRouteTables",
                &[
                    ("Filter.1.Name", "association.subnet-id"),
                    ("Filter.1.Value.1", subnet_id),
                ],
            )
            .await;
            if subnet.associated {
                assert_eq!(
                    distinct(&tables, "routeTableId"),
                    vec![table_id.clone()],
                    "case {case:?}: expected {subnet_id} to be associated with {table_id}, got \
                     {tables}"
                );
                assert_eq!(
                    distinct(&tables, "subnetId"),
                    vec![subnet_id.clone()],
                    "case {case:?}: expected the association to name {subnet_id}, got {tables}"
                );
            } else {
                assert!(
                    distinct(&tables, "routeTableId").is_empty(),
                    "case {case:?}: an implicit association names no subnet, so this read must \
                     report no table, got {tables}"
                );
            }
        }

        // The main route table of the VPC: the one a subnet with no association of its own is
        // implicitly associated with, which is not the table the stack created.
        let main = served(
            &router,
            case,
            AMBIENT_ACCESS_KEY_ID,
            "DescribeRouteTables",
            &[
                ("Filter.1.Name", "vpc-id"),
                ("Filter.1.Value.1", &vpc_id),
                ("Filter.2.Name", "association.main"),
                ("Filter.2.Value.1", "true"),
            ],
        )
        .await;
        let main_tables = distinct(&main, "routeTableId");
        assert_eq!(
            main_tables.len(),
            1,
            "case {case:?}: expected {vpc_id} to have exactly one main route table, got {main}"
        );
        assert_ne!(
            main_tables[0], table_id,
            "case {case:?}: the table the stack created is associated with a subnet, not the \
             VPC's main table, got {main}"
        );

        // The route the template declared is really in the stack's table, which is what tells
        // a lookup that the subnet group reaches the internet.
        if row.internet_route {
            let gateway_id =
                physical_resource_id(&router, case, row.stack, GATEWAY_LOGICAL_ID).await;
            let routed = served(
                &router,
                case,
                AMBIENT_ACCESS_KEY_ID,
                "DescribeRouteTables",
                &[
                    ("Filter.1.Name", "route.gateway-id"),
                    ("Filter.1.Value.1", &gateway_id),
                ],
            )
            .await;
            assert_eq!(
                distinct(&routed, "routeTableId"),
                vec![table_id.clone()],
                "case {case:?}: expected {table_id} to hold the route to {gateway_id}, got {routed}"
            );
            assert!(
                xml_texts(&routed, "destinationCidrBlock")
                    .iter()
                    .any(|destination| destination == INTERNET_DESTINATION),
                "case {case:?}: expected the route to match on {INTERNET_DESTINATION}, got {routed}"
            );
        }
    }
}

/// A trust policy admitting this account's own principals, which is what lets the published
/// credential mint a session of the lookup role.
fn trust_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{ACCOUNT_ID}:root")},
            "Action": "sts:AssumeRole"
        }]
    })
    .to_string()
}

/// A one-statement identity-based document: `effect` on `action` over every resource, which is
/// the only scope an EC2 `Describe` is judged at.
fn statement(effect: &str, action: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{"Effect": effect, "Action": action, "Resource": "*"}]
    })
    .to_string()
}

/// Create `role` carrying `document` as its one inline policy and assume it: answers the access
/// key id of the session STS minted and the ARN a refusal of its calls must name.
async fn session_of(
    router: &MultiServiceRouter,
    case: &str,
    role: &str,
    document: &str,
    session_name: &str,
) -> (String, String) {
    let (status, created) = iam(
        router,
        "CreateRole",
        &[("RoleName", role), ("AssumeRolePolicyDocument", &trust_policy())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole({role}) must answer 200, got {status} {created}"
    );
    let (status, put) = iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", role),
            ("PolicyName", "lookup-grant"),
            ("PolicyDocument", document),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy({role}) must answer 200, got {status} {put}"
    );
    let (status, assumed) = sts(
        router,
        "AssumeRole",
        &[
            ("RoleArn", &format!("arn:aws:iam::{ACCOUNT_ID}:role/{role}")),
            ("RoleSessionName", session_name),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AssumeRole({role}) must answer 200, got {status} {assumed}"
    );
    let access_key_id = xml_text(&assumed, "AccessKeyId")
        .unwrap_or_else(|| panic!("case {case:?}: AssumeRole minted no AccessKeyId: {assumed}"));
    let principal = xml_text(&assumed, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: AssumeRole reported no session ARN: {assumed}"));
    (access_key_id, principal)
}

/// RULE (the deciding half): each read of the lookup path is decided against the identity-based
/// policies in force on the caller AT THE INSTANT OF THE CALL, so a lookup-role session is
/// served the deployed network while its policies allow the read and refused with HTTP 403
/// `UnauthorizedOperation` — naming the session, the action and the rule the decision was taken
/// under — once a statement denying that one read is stored on the role, with the reads the
/// statement does not name still resolving the same network, and the read served again once
/// the statement is gone.
#[tokio::test]
async fn a_lookup_role_session_is_answered_for_the_deployed_network_either_way() {
    let router = emulator();
    let row = &NETWORK_ROWS[0];
    let case = "a lookup role whose permission is taken away";
    deploy_network(&router, row).await;
    let (vpc_id, table_id, subnet_ids) = deployed_ids(&router, row).await;

    let role = "vpc-lookup-role";
    let (access_key_id, principal) = session_of(
        &router,
        case,
        role,
        &statement("Allow", "ec2:Describe*"),
        "lookup-session",
    )
    .await;

    // While the role's grant is in force, every read of the path answers.
    for read in READS {
        served(&router, case, &access_key_id, read, &[]).await;
    }
    let body = served(
        &router,
        case,
        &access_key_id,
        "DescribeVpcs",
        &[
            ("Filter.1.Name", "tag:Name"),
            ("Filter.1.Value.1", row.name_tag),
        ],
    )
    .await;
    assert_eq!(
        distinct(&body, "vpcId"),
        vec![vpc_id.clone()],
        "case {case:?}: expected the session to resolve {vpc_id}, got {body}"
    );

    // The lookup role's permission for ONE of the reads is removed.
    let (status, put) = iam(
        &router,
        "PutRolePolicy",
        &[
            ("RoleName", role),
            ("PolicyName", "deny-describe-vpcs"),
            ("PolicyDocument", &statement("Deny", "ec2:DescribeVpcs")),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the deny must be stored, got {status} {put}"
    );

    let (status, refused) = ec2_as(
        &router,
        &access_key_id,
        "DescribeVpcs",
        &[
            ("Filter.1.Name", "tag:Name"),
            ("Filter.1.Value.1", row.name_tag),
        ],
    )
    .await;
    assert_eq!(
        status, 403,
        "case {case:?}: expected the denied read to be refused with HTTP 403, got {status} \
         {refused}"
    );
    assert_eq!(
        xml_text(&refused, "Code").as_deref(),
        Some(UNAUTHORIZED_OPERATION),
        "case {case:?}: expected {UNAUTHORIZED_OPERATION}, got {refused}"
    );
    let message = xml_text(&refused, "Message").unwrap_or_default();
    for expected in [
        principal.as_str(),
        "is not authorized to perform: ec2:DescribeVpcs",
        "with an explicit deny in an identity-based policy",
    ] {
        assert!(
            message.contains(expected),
            "case {case:?}: expected the refusal to carry {expected:?}, got {message:?}"
        );
    }
    assert!(
        !refused.contains(&vpc_id),
        "case {case:?}: a refused read discloses no VPC of the account, got {refused}"
    );

    // The reads the statement does not name still resolve the same network, which is what a
    // client holding a resolved context goes on reading.
    let subnets = served(
        &router,
        case,
        &access_key_id,
        "DescribeSubnets",
        &[("Filter.1.Name", "vpc-id"), ("Filter.1.Value.1", &vpc_id)],
    )
    .await;
    assert_eq!(
        distinct(&subnets, "subnetId"),
        sorted(&subnet_ids),
        "case {case:?}: expected the subnets of {vpc_id} to be {subnet_ids:?}, got {subnets}"
    );
    let tables = served(
        &router,
        case,
        &access_key_id,
        "DescribeRouteTables",
        &[("Filter.1.Name", "vpc-id"), ("Filter.1.Value.1", &vpc_id)],
    )
    .await;
    assert!(
        distinct(&tables, "routeTableId").contains(&table_id),
        "case {case:?}: expected {table_id} among the tables of {vpc_id}, got {tables}"
    );
    served(&router, case, &access_key_id, "DescribeAvailabilityZones", &[]).await;

    // ...and with the statement gone the denied read is served again, reporting what it did
    // before.
    let (status, deleted) = iam(
        &router,
        "DeleteRolePolicy",
        &[("RoleName", role), ("PolicyName", "deny-describe-vpcs")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the deny must be deletable, got {status} {deleted}"
    );
    let body = served(
        &router,
        case,
        &access_key_id,
        "DescribeVpcs",
        &[
            ("Filter.1.Name", "tag:Name"),
            ("Filter.1.Value.1", row.name_tag),
        ],
    )
    .await;
    assert_eq!(
        distinct(&body, "vpcId"),
        vec![vpc_id.clone()],
        "case {case:?}: expected the session to resolve {vpc_id} again, got {body}"
    );

    // The account's own credential reads the same network throughout: a refused call changed
    // nothing about it.
    let (status, reported) = ec2(&router, "DescribeVpcs", &[("VpcId.1", &vpc_id)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the account's own read must be served, got {status} {reported}"
    );
    assert_eq!(
        distinct(&reported, "vpcId"),
        vec![vpc_id.clone()],
        "case {case:?}: expected {vpc_id} to still be reported, got {reported}"
    );
}
