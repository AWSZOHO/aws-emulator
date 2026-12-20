// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation estate that joins an Amazon ECS service, a Memcached ElastiCache cluster
//! and a transit gateway SETTLES: the stack reaches its terminal create status, every service
//! that owns one of its resources reports that resource settled, and the teardown takes the
//! estate away again.
//!
//! RULE: **a stack's operation concludes — it reaches a TERMINAL status — once each declared
//! resource's own clock-owed provisioning has come due in the service that owns it, and those
//! spans are owed from the call that started each resource rather than accumulated per
//! resource**, so a client polling `DescribeStacks` and the owning services' reads
//! (`DescribeCacheClusters` reporting `available`, `DescribeTransitGatewayAttachments`
//! reporting `available`, `DescribeServices` reporting `ACTIVE`) gets a terminal answer inside
//! an ordinary wait however many services and however many sibling resources the estate joins
//! — and `DeleteStack` concludes the same way, leaving the resources gone in those same
//! services. An estate that never concluded would leave every one of those reads describing a
//! resource still coming up, so nothing about the estate could be diagnosed at all.
//!
//! Four crates have to agree for that to hold (CloudFormation makes every call, Amazon EC2
//! serves the networks, the gateway, its attachments and its route tables, Amazon ElastiCache
//! serves the cache subnet group and the cluster, Amazon ECS serves the cluster and the
//! service), so the suite lives beside the router. Nothing reaches into a state struct: every
//! assertion is a wire answer from the service that owns the resource.
//!
//! The rows differ along what the rule generalises over: how many transit gateway route tables
//! the estate declares and so whether the cache attachment is associated with a table of its
//! own or with the one the client side uses, how many nodes the cluster is asked for, how many
//! subnets each side of the estate declares, and whether a static transit gateway route stands
//! in the table the diagnosis searches.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{
    block_of, blocks_of, element, elements, form_encode, opt_element, outputs_of,
};

/// The Region every request below is signed for, and so the Region every resource of the
/// estate belongs to.
const REGION: &str = "us-east-1";

/// The API version each query wire carries beside `Action`.
const CLOUDFORMATION_API_VERSION: &str = "2010-05-15";
const ELASTICACHE_API_VERSION: &str = "2015-02-02";
const EC2_API_VERSION: &str = "2016-11-15";

/// The `X-Amz-Target` prefix of Amazon ECS's `awsJson1_1` operations.
const ECS_TARGET_PREFIX: &str = "AmazonEC2ContainerServiceV20141113";

/// How long this suite is willing to wait for a stack operation to conclude, and how often it
/// looks again. Generous, and the wait is for the CONDITION — the stack resting in a status no
/// operation is in flight in — never for a fixed time: the estate's resources each owe a
/// clock-owed transition in the service that owns them, and a loaded machine may take longer
/// over all of them than a quiet one.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(100);

/// The CIDR each side of the estate is built on: the client side the ECS service runs in, and
/// the cache side the cluster sits in.
const ECS_VPC_CIDR: &str = "10.131.0.0/16";
const CACHE_VPC_CIDR: &str = "10.137.0.0/24";

/// The port a Memcached cluster serves on, which is the port the cache security group admits
/// from the client side.
const MEMCACHED_PORT: &str = "11211";

/// The engine the cluster of this estate runs: `CreateCacheCluster$Engine` ("Valid values for
/// this parameter are: memcached | redis"), of which Memcached is the one this estate's
/// template declares.
const ENGINE: &str = "memcached";

/// The status Amazon ElastiCache reports a usable cluster in, Amazon EC2 a usable gateway,
/// attachment and association in, and Amazon ECS a usable service in.
const CLUSTER_AVAILABLE: &str = "available";
const GATEWAY_AVAILABLE: &str = "available";
const ATTACHMENT_AVAILABLE: &str = "available";
const ASSOCIATION_ASSOCIATED: &str = "associated";
const SERVICE_ACTIVE: &str = "ACTIVE";

/// The terminal statuses this suite holds the two stack operations to.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// The error code and the sentence CloudFormation answers a read of a stack it no longer holds
/// with: `ValidationError` and the fixed text `Stack with id ` + ` does not exist`, with the
/// name taken from the request.
const VALIDATION_ERROR: &str = "ValidationError";

/// The emulator with the four services this estate spans, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_elasticache_amazonelasticachev9::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one query-protocol operation of `service`, at `version`, with these form members.
async fn query(
    router: &MultiServiceRouter,
    service: &str,
    version: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{service}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(service))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one CloudFormation operation over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    query(
        router,
        "cloudformation",
        CLOUDFORMATION_API_VERSION,
        action,
        members,
    )
    .await
}

/// Call one Amazon ElastiCache operation over its awsQuery wire.
async fn elasticache(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    query(
        router,
        "elasticache",
        ELASTICACHE_API_VERSION,
        action,
        members,
    )
    .await
}

/// Call one Amazon EC2 operation over its ec2Query wire.
async fn ec2(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    query(router, "ec2", EC2_API_VERSION, action, members).await
}

/// Call one Amazon ECS operation over its `awsJson1_1` wire.
async fn ecs(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ecs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{ECS_TARGET_PREFIX}.{operation}"))
        .header("authorization", authorization("ecs"))
        .body(Bytes::from(
            serde_json::to_vec(&body).expect("serialize the request body"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        serde_json::from_slice(response.body()).unwrap_or(Value::Null),
    )
}

/// One row: the estate one deployment declares.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The `ClusterName` the template states for the cache cluster, which is the identifier
    /// every ElastiCache call addresses it by.
    cluster_name: &'static str,
    /// How many nodes the Memcached cluster is asked for.
    cache_nodes: u32,
    /// How many subnets each side of the estate declares.
    subnets_per_side: usize,
    /// Whether the cache attachment is associated with a transit gateway route table OF ITS
    /// OWN, or with the one the client side's attachment uses.
    cache_table_of_its_own: bool,
    /// Whether a static transit gateway route for the cache CIDR stands in the table the
    /// cache attachment is associated with.
    static_route: bool,
}

/// The rows: the axis is the estate's own breadth — how many route tables and subnets stand in
/// it, how many nodes the cluster has, and whether the searched table carries a route — so the
/// rule is not keyed to one estate's shape.
const ROWS: &[Row] = &[
    Row {
        case: "two subnets a side, a transit gateway route table a side, a two-node cluster",
        stack: "tgwc-cache-estate-wide",
        cluster_name: "tgwc-estate-wide",
        cache_nodes: 2,
        subnets_per_side: 2,
        cache_table_of_its_own: true,
        static_route: false,
    },
    Row {
        case: "one subnet a side, one shared route table, a single-node cluster and a route",
        stack: "tgwc-cache-estate-narrow",
        cluster_name: "tgwc-estate-narrow",
        cache_nodes: 1,
        subnets_per_side: 1,
        cache_table_of_its_own: false,
        static_route: true,
    },
];

/// The logical id of the transit gateway route table the cache attachment is associated with,
/// which is the table the diagnosis searches.
fn cache_route_table_logical_id(row: &Row) -> &'static str {
    if row.cache_table_of_its_own {
        "CacheTgwRouteTable"
    } else {
        "ClientTgwRouteTable"
    }
}

/// The subnets of one side: `(logical id, CIDR, Availability Zone)` for each.
fn side_subnets(row: &Row, side: &str, third_octet_base: u32) -> Vec<(String, String, String)> {
    (0..row.subnets_per_side)
        .map(|index| {
            let zone = format!("{REGION}{}", char::from(b'a' + index as u8));
            let cidr = if side == "Ecs" {
                format!("10.131.{}.0/24", third_octet_base + index as u32)
            } else {
                format!("10.137.0.{}/26", 64 * index as u32)
            };
            (format!("{side}Subnet{index}"), cidr, zone)
        })
        .collect()
}

/// The template one row deploys: the two networks, the gateway that joins them, the cache the
/// stack places on the cache side, and the Amazon ECS service that would reach it.
fn template_of(row: &Row) -> String {
    let ecs_subnets = side_subnets(row, "Ecs", 1);
    let cache_subnets = side_subnets(row, "Cache", 0);
    let mut resources = serde_json::Map::new();

    resources.insert(
        "EcsVpc".to_string(),
        json!({"Type": "AWS::EC2::VPC", "Properties": {"CidrBlock": ECS_VPC_CIDR}}),
    );
    resources.insert(
        "CacheVpc".to_string(),
        json!({"Type": "AWS::EC2::VPC", "Properties": {"CidrBlock": CACHE_VPC_CIDR}}),
    );
    for (side, vpc, subnets) in [
        ("Ecs", "EcsVpc", &ecs_subnets),
        ("Cache", "CacheVpc", &cache_subnets),
    ] {
        resources.insert(
            format!("{side}RouteTable"),
            json!({
                "Type": "AWS::EC2::RouteTable",
                "Properties": {"VpcId": {"Ref": vpc}}
            }),
        );
        for (logical_id, cidr, zone) in subnets.iter() {
            resources.insert(
                logical_id.clone(),
                json!({
                    "Type": "AWS::EC2::Subnet",
                    "Properties": {
                        "VpcId": {"Ref": vpc},
                        "CidrBlock": cidr,
                        "AvailabilityZone": zone
                    }
                }),
            );
            resources.insert(
                format!("{logical_id}RouteTableAssociation"),
                json!({
                    "Type": "AWS::EC2::SubnetRouteTableAssociation",
                    "Properties": {
                        "SubnetId": {"Ref": logical_id},
                        "RouteTableId": {"Ref": format!("{side}RouteTable")}
                    }
                }),
            );
        }
    }

    resources.insert(
        "EcsSecurityGroup".to_string(),
        json!({
            "Type": "AWS::EC2::SecurityGroup",
            "Properties": {
                "GroupDescription": "the group the estate runs its tasks in",
                "VpcId": {"Ref": "EcsVpc"}
            }
        }),
    );
    // The cache side admits the Memcached port from the whole client side, which is what the
    // diagnosis reads back off the group.
    resources.insert(
        "CacheSecurityGroup".to_string(),
        json!({
            "Type": "AWS::EC2::SecurityGroup",
            "Properties": {
                "GroupDescription": "the group the estate puts its cache in",
                "VpcId": {"Ref": "CacheVpc"},
                "SecurityGroupIngress": [{
                    "IpProtocol": "tcp",
                    "FromPort": 11211,
                    "ToPort": 11211,
                    "CidrIp": ECS_VPC_CIDR
                }]
            }
        }),
    );
    resources.insert(
        "CacheSubnetGroup".to_string(),
        json!({
            "Type": "AWS::ElastiCache::SubnetGroup",
            "Properties": {
                "Description": "the subnets the estate puts its cache in",
                "SubnetIds": cache_subnets
                    .iter()
                    .map(|(logical_id, _, _)| json!({"Ref": logical_id}))
                    .collect::<Vec<Value>>()
            }
        }),
    );
    resources.insert(
        "Cache".to_string(),
        json!({
            "Type": "AWS::ElastiCache::CacheCluster",
            "Properties": {
                "ClusterName": row.cluster_name,
                "Engine": ENGINE,
                "CacheNodeType": "cache.t3.micro",
                "NumCacheNodes": row.cache_nodes,
                "Port": 11211,
                "CacheSubnetGroupName": {"Ref": "CacheSubnetGroup"},
                "VpcSecurityGroupIds": [{"Fn::GetAtt": ["CacheSecurityGroup", "GroupId"]}]
            }
        }),
    );

    resources.insert(
        "Gateway".to_string(),
        json!({
            "Type": "AWS::EC2::TransitGateway",
            "Properties": {
                "Description": "the estate's hub",
                "DefaultRouteTableAssociation": "disable",
                "DefaultRouteTablePropagation": "disable"
            }
        }),
    );
    resources.insert(
        "ClientTgwRouteTable".to_string(),
        json!({
            "Type": "AWS::EC2::TransitGatewayRouteTable",
            "Properties": {"TransitGatewayId": {"Ref": "Gateway"}}
        }),
    );
    if row.cache_table_of_its_own {
        resources.insert(
            "CacheTgwRouteTable".to_string(),
            json!({
                "Type": "AWS::EC2::TransitGatewayRouteTable",
                "Properties": {"TransitGatewayId": {"Ref": "Gateway"}}
            }),
        );
    }
    for (side, vpc, subnets) in [
        ("Ecs", "EcsVpc", &ecs_subnets),
        ("Cache", "CacheVpc", &cache_subnets),
    ] {
        resources.insert(
            format!("{side}Attachment"),
            json!({
                "Type": "AWS::EC2::TransitGatewayVpcAttachment",
                "Properties": {
                    "TransitGatewayId": {"Ref": "Gateway"},
                    "VpcId": {"Ref": vpc},
                    "SubnetIds": [{"Ref": subnets[0].0.clone()}]
                }
            }),
        );
    }
    resources.insert(
        "EcsAssociation".to_string(),
        json!({
            "Type": "AWS::EC2::TransitGatewayRouteTableAssociation",
            "Properties": {
                "TransitGatewayRouteTableId": {"Ref": "ClientTgwRouteTable"},
                "TransitGatewayAttachmentId": {"Ref": "EcsAttachment"}
            }
        }),
    );
    resources.insert(
        "CacheAssociation".to_string(),
        json!({
            "Type": "AWS::EC2::TransitGatewayRouteTableAssociation",
            "Properties": {
                "TransitGatewayRouteTableId": {"Ref": cache_route_table_logical_id(row)},
                "TransitGatewayAttachmentId": {"Ref": "CacheAttachment"}
            }
        }),
    );
    resources.insert(
        "CachePropagation".to_string(),
        json!({
            "Type": "AWS::EC2::TransitGatewayRouteTablePropagation",
            "Properties": {
                "TransitGatewayRouteTableId": {"Ref": "ClientTgwRouteTable"},
                "TransitGatewayAttachmentId": {"Ref": "CacheAttachment"}
            }
        }),
    );
    if row.static_route {
        resources.insert(
            "CacheRoute".to_string(),
            json!({
                "Type": "AWS::EC2::TransitGatewayRoute",
                "Properties": {
                    "TransitGatewayRouteTableId": {"Ref": cache_route_table_logical_id(row)},
                    "TransitGatewayAttachmentId": {"Ref": "CacheAttachment"},
                    "DestinationCidrBlock": CACHE_VPC_CIDR
                }
            }),
        );
    }

    resources.insert(
        "EcsCluster".to_string(),
        json!({
            "Type": "AWS::ECS::Cluster",
            "Properties": {"ClusterName": format!("{}-cluster", row.cluster_name)}
        }),
    );
    resources.insert(
        "TaskDefinition".to_string(),
        json!({
            "Type": "AWS::ECS::TaskDefinition",
            "Properties": {
                "Family": format!("{}-family", row.cluster_name),
                "Cpu": "256",
                "Memory": "512",
                "NetworkMode": "awsvpc",
                "RequiresCompatibilities": ["FARGATE"],
                "ContainerDefinitions": [{
                    "Name": "client",
                    "Image": "public.ecr.aws/nginx/nginx:latest",
                    "Essential": true
                }]
            }
        }),
    );
    resources.insert(
        "EcsService".to_string(),
        json!({
            "Type": "AWS::ECS::Service",
            "Properties": {
                "Cluster": {"Ref": "EcsCluster"},
                "TaskDefinition": {"Ref": "TaskDefinition"},
                "DesiredCount": 0,
                "LaunchType": "FARGATE",
                "NetworkConfiguration": {
                    "AwsvpcConfiguration": {
                        "Subnets": ecs_subnets
                            .iter()
                            .map(|(logical_id, _, _)| json!({"Ref": logical_id}))
                            .collect::<Vec<Value>>(),
                        "SecurityGroups": [{"Ref": "EcsSecurityGroup"}]
                    }
                }
            }
        }),
    );

    let outputs = json!({
        "EcsServiceArn": {"Value": {"Ref": "EcsService"}},
        "EcsServiceName": {"Value": {"Fn::GetAtt": ["EcsService", "Name"]}},
        "EcsClusterName": {"Value": {"Ref": "EcsCluster"}},
        "ElastiCacheClusterId": {"Value": {"Ref": "Cache"}},
        "CacheSubnetGroupName": {"Value": {"Ref": "CacheSubnetGroup"}},
        "ElastiCacheSecurityGroupId": {
            "Value": {"Fn::GetAtt": ["CacheSecurityGroup", "GroupId"]}
        },
        "TransitGatewayId": {"Value": {"Ref": "Gateway"}},
        "EcsVpcId": {"Value": {"Ref": "EcsVpc"}},
        "CacheVpcId": {"Value": {"Ref": "CacheVpc"}},
        "EcsSubnetId": {"Value": {"Ref": ecs_subnets[0].0.clone()}},
        "EcsPrivateRouteTableId": {"Value": {"Ref": "EcsRouteTable"}},
        "CachePrivateRouteTableId": {"Value": {"Ref": "CacheRouteTable"}},
        "EcsVpcTgwAttachmentId": {"Value": {"Ref": "EcsAttachment"}},
        "CacheVpcTgwAttachmentId": {"Value": {"Ref": "CacheAttachment"}},
        "EcsClientTgwRouteTableId": {"Value": {"Ref": "ClientTgwRouteTable"}},
        "CacheTgwRouteTableId": {"Value": {"Ref": cache_route_table_logical_id(row)}}
    });

    json!({"Resources": Value::Object(resources), "Outputs": outputs}).to_string()
}

/// What a stack's resources failed with, as CloudFormation records it on the stack's own
/// events: `(logical id, reason)` for every event in a failed status — quoted in an assertion
/// message, so a stack that did not complete says what the owning service refused rather than
/// only that it rolled back.
async fn failure_reasons(router: &MultiServiceRouter, stack: &str) -> Vec<(String, String)> {
    let (_, body) = cloudformation(router, "DescribeStackEvents", &[("StackName", stack)]).await;
    blocks_of(&body, "member")
        .into_iter()
        .filter_map(|event| {
            let status = opt_element(event, "ResourceStatus")?;
            if !status.ends_with("_FAILED") {
                return None;
            }
            Some((
                opt_element(event, "LogicalResourceId").unwrap_or_default(),
                opt_element(event, "ResourceStatusReason").unwrap_or_default(),
            ))
        })
        .collect()
}

/// The `DescribeStacks` body once the stack rests in a status no operation is in flight in, or
/// the last one read when the deadline passes — and `None` once the stack is gone, which is
/// what a deleted stack's read answers.
///
/// Waits for the CONDITION, looking again until the stack has settled, and holds every status
/// it sees on the way to the operation it is in: a create that is not complete may only be in
/// progress, never a failure or a rollback.
async fn settled_stack(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    operation: &str,
) -> Option<String> {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
        if status != 200 {
            // Only a DELETE ever leaves the stack unreadable, and only once it concluded.
            assert_eq!(
                operation, "DELETE",
                "case {case:?}: expected DescribeStacks to answer 200 during the {operation}, \
                 got {status} with body {body}"
            );
            return None;
        }
        let stack_status = opt_element(&body, "StackStatus").unwrap_or_default();
        assert!(
            stack_status.starts_with(operation),
            "case {case:?}: expected the {operation} to report only its own statuses, got \
             {stack_status:?} with the failure reasons {:?}",
            failure_reasons(router, stack)
                .await
                .into_iter()
                .filter(|(_, reason)| !reason.starts_with("The following resource"))
                .collect::<Vec<(String, String)>>()
        );
        if !stack_status.ends_with("_IN_PROGRESS") {
            return Some(body);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the {operation} to conclude, it still reports \
             {stack_status:?}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The identifier prefix each published handle must carry: the shape the OWNING service mints
/// an identifier of that resource under, which is what makes the handle usable in a call to
/// that service. A generated `<stack>-<logical id>-<suffix>` name carries none of them.
const PUBLISHED_IDENTIFIER_PREFIXES: &[(&str, &str)] = &[
    ("TransitGatewayId", "tgw-"),
    ("EcsVpcId", "vpc-"),
    ("CacheVpcId", "vpc-"),
    ("EcsSubnetId", "subnet-"),
    ("EcsPrivateRouteTableId", "rtb-"),
    ("CachePrivateRouteTableId", "rtb-"),
    ("EcsVpcTgwAttachmentId", "tgw-attach-"),
    ("CacheVpcTgwAttachmentId", "tgw-attach-"),
    ("EcsClientTgwRouteTableId", "tgw-rtb-"),
    ("CacheTgwRouteTableId", "tgw-rtb-"),
    ("ElastiCacheSecurityGroupId", "sg-"),
    ("EcsServiceArn", "arn:aws:ecs:"),
];

/// Read one output the settled stack published.
fn published(case: &str, outputs: &BTreeMap<String, String>, key: &str) -> String {
    outputs
        .get(key)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the stack published no {key} in {outputs:?}"))
}

/// The handles one estate publishes, as the snapshot below addresses its resources by.
struct EstateHandles<'a> {
    service_arn: &'a str,
    ecs_cluster: &'a str,
    cluster_id: &'a str,
    gateway_id: &'a str,
    cache_attachment: &'a str,
    cache_tgw_route_table: &'a str,
}

/// What the diagnosis reads about the estate, as the values it decides on: the service's
/// status, the cluster's status, the gateway's state, the cache attachment's state and the
/// table it is associated with, and the destinations the searched table routes.
///
/// Taken twice around the read-only comparison, so a read that moved a status or consumed
/// something would make the two differ.
async fn estate_snapshot(
    router: &MultiServiceRouter,
    case: &str,
    handles: &EstateHandles<'_>,
) -> Vec<(&'static str, String)> {
    let (_, described) = ecs(
        router,
        "DescribeServices",
        json!({"cluster": handles.ecs_cluster, "services": [handles.service_arn]}),
    )
    .await;
    let service_status = described
        .get("services")
        .and_then(Value::as_array)
        .and_then(|services| services.first())
        .and_then(|service| service.get("status"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let (_, clusters) = elasticache(
        router,
        "DescribeCacheClusters",
        &[("CacheClusterId", handles.cluster_id)],
    )
    .await;
    let (_, gateways) = ec2(
        router,
        "DescribeTransitGateways",
        &[("TransitGatewayIds.1", handles.gateway_id)],
    )
    .await;
    let (_, attachments) = ec2(
        router,
        "DescribeTransitGatewayAttachments",
        &[("TransitGatewayAttachmentIds.1", handles.cache_attachment)],
    )
    .await;
    let (_, routes) = ec2(
        router,
        "SearchTransitGatewayRoutes",
        &[
            ("TransitGatewayRouteTableId", handles.cache_tgw_route_table),
            ("Filter.1.Name", "state"),
            ("Filter.1.Value.1", "active"),
            ("Filter.1.Value.2", "blackhole"),
        ],
    )
    .await;
    let association = block_of(&attachments, "association")
        .unwrap_or_else(|| panic!("case {case:?}: no association in {attachments}"));
    vec![
        ("the service's status", service_status),
        (
            "the cluster's status",
            opt_element(&clusters, "CacheClusterStatus").unwrap_or_default(),
        ),
        (
            "the gateway's state",
            opt_element(&gateways, "state").unwrap_or_default(),
        ),
        (
            "the attachment's state",
            opt_element(&attachments, "state").unwrap_or_default(),
        ),
        (
            "the associated route table",
            opt_element(association, "transitGatewayRouteTableId").unwrap_or_default(),
        ),
        (
            "the routes of that table",
            elements(&routes, "destinationCidrBlock").join(","),
        ),
    ]
}

/// Deploy one row's estate, assert the whole trajectory a connectivity diagnosis reads it back
/// with answers off the owning services, and tear it down again.
async fn the_estate_settles_and_reads_back(row: &Row) {
    let case = row.case;
    let router = build_router();

    let (status, body) = cloudformation(
        &router,
        "CreateStack",
        &[
            ("StackName", row.stack),
            ("TemplateBody", &template_of(row)),
            ("OnFailure", "ROLLBACK"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );

    // THE RULE, first half: the create CONCLUDES, in the terminal status a completed create
    // rests in.
    let settled = settled_stack(&router, case, row.stack, "CREATE")
        .await
        .unwrap_or_else(|| panic!("case {case:?}: a create never leaves the stack unreadable"));
    assert_eq!(
        opt_element(&settled, "StackStatus").as_deref(),
        Some(CREATE_COMPLETE),
        "case {case:?}: expected the estate to complete, got {settled} with the failure \
         reasons {:?}",
        failure_reasons(&router, row.stack).await
    );

    // Every handle the estate publishes is the OWNING service's own identifier, which is what
    // the reads below address each resource by.
    let outputs = outputs_of(&settled);
    for (key, prefix) in PUBLISHED_IDENTIFIER_PREFIXES {
        let value = published(case, &outputs, key);
        assert!(
            value.starts_with(prefix),
            "case {case:?}: expected {key} to publish the owning service's identifier \
             ({prefix}…), got {value:?}"
        );
    }

    let service_arn = published(case, &outputs, "EcsServiceArn");
    let service_name = published(case, &outputs, "EcsServiceName");
    let ecs_cluster = published(case, &outputs, "EcsClusterName");
    let cluster_id = published(case, &outputs, "ElastiCacheClusterId");
    let subnet_group = published(case, &outputs, "CacheSubnetGroupName");
    let cache_group_id = published(case, &outputs, "ElastiCacheSecurityGroupId");
    let gateway_id = published(case, &outputs, "TransitGatewayId");
    let ecs_vpc = published(case, &outputs, "EcsVpcId");
    let cache_vpc = published(case, &outputs, "CacheVpcId");
    let ecs_subnet = published(case, &outputs, "EcsSubnetId");
    let ecs_route_table = published(case, &outputs, "EcsPrivateRouteTableId");
    let cache_attachment = published(case, &outputs, "CacheVpcTgwAttachmentId");
    let cache_tgw_route_table = published(case, &outputs, "CacheTgwRouteTableId");

    // READ 1, Amazon ECS: the service the estate declared is the one that service holds, under
    // the name the stack published, running the count the template asked for.
    let (status, described) = ecs(
        &router,
        "DescribeServices",
        json!({"cluster": ecs_cluster, "services": [service_arn]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeServices to answer 200, got {status} with {described}"
    );
    let service = described
        .get("services")
        .and_then(Value::as_array)
        .and_then(|services| services.first())
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        (
            service.get("status").and_then(Value::as_str),
            service.get("serviceName").and_then(Value::as_str),
            service.get("desiredCount").and_then(Value::as_u64),
        ),
        (Some(SERVICE_ACTIVE), Some(service_name.as_str()), Some(0)),
        "case {case:?}: expected the estate's service active under its published name with no \
         task asked for, got {described}"
    );

    // READ 2, Amazon EC2: the subnet the service places its interface in belongs to the client
    // side's own VPC.
    let (status, subnets) = ec2(&router, "DescribeSubnets", &[("SubnetId.1", &ecs_subnet)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeSubnets to answer 200, got {status} with {subnets}"
    );
    assert_eq!(
        opt_element(&subnets, "vpcId").as_deref(),
        Some(ecs_vpc.as_str()),
        "case {case:?}: expected the service's subnet in the client VPC, got {subnets}"
    );

    // READ 3, Amazon EC2: the route table the client side's subnets are associated with is the
    // one the stack created, and it routes its own CIDR locally and nothing through the gateway
    // — which is what makes a diagnosis of this estate report the cache CIDR unrouted.
    let (status, route_tables) = ec2(
        &router,
        "DescribeRouteTables",
        &[
            ("Filter.1.Name", "association.subnet-id"),
            ("Filter.1.Value.1", &ecs_subnet),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeRouteTables to answer 200, got {status} with \
         {route_tables}"
    );
    // The table is reported once as the association's and once as its own, so the reading is
    // of the DISTINCT tables the filter matched.
    let mut reported_tables: Vec<String> = elements(&route_tables, "routeTableId");
    reported_tables.sort();
    reported_tables.dedup();
    assert_eq!(
        reported_tables,
        vec![ecs_route_table.clone()],
        "case {case:?}: expected the stack's own route table for the service's subnet, got \
         {route_tables}"
    );
    assert_eq!(
        elements(&route_tables, "destinationCidrBlock"),
        vec![ECS_VPC_CIDR.to_string()],
        "case {case:?}: expected the client route table to carry only its local route, got \
         {route_tables}"
    );
    assert!(
        !route_tables.contains(&gateway_id),
        "case {case:?}: expected no route through the gateway in the client route table, got \
         {route_tables}"
    );

    // READ 4, Amazon ElastiCache: the cluster the estate created is AVAILABLE — the status the
    // whole deploy was held open for — on the port and with the node count declared.
    let (status, clusters) = elasticache(
        &router,
        "DescribeCacheClusters",
        &[
            ("CacheClusterId", &cluster_id),
            ("ShowCacheNodeInfo", "true"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeCacheClusters to answer 200, got {status} with \
         {clusters}"
    );
    let cluster = block_of(&clusters, "CacheCluster")
        .unwrap_or_else(|| panic!("case {case:?}: no CacheCluster in {clusters}"));
    assert_eq!(
        (
            opt_element(cluster, "CacheClusterStatus"),
            opt_element(cluster, "Engine"),
            opt_element(cluster, "NumCacheNodes"),
        ),
        (
            Some(CLUSTER_AVAILABLE.to_string()),
            Some(ENGINE.to_string()),
            Some(row.cache_nodes.to_string()),
        ),
        "case {case:?}: expected the estate's cluster available as declared, got {cluster}"
    );
    assert_eq!(
        opt_element(cluster, "Port").as_deref(),
        Some(MEMCACHED_PORT),
        "case {case:?}: expected the cluster's endpoint on the declared port, got {cluster}"
    );

    // READ 5, Amazon ElastiCache: the cache subnet group the stack published holds the cache
    // side's subnets, in the cache side's VPC.
    let (status, groups) = elasticache(
        &router,
        "DescribeCacheSubnetGroups",
        &[("CacheSubnetGroupName", &subnet_group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeCacheSubnetGroups to answer 200, got {status} with \
         {groups}"
    );
    assert_eq!(
        opt_element(&groups, "VpcId").as_deref(),
        Some(cache_vpc.as_str()),
        "case {case:?}: expected the cache subnet group in the cache VPC, got {groups}"
    );
    assert_eq!(
        elements(&groups, "SubnetIdentifier").len(),
        row.subnets_per_side,
        "case {case:?}: expected the group to hold the cache side's subnets, got {groups}"
    );

    // READ 6, Amazon EC2: the cache security group admits the Memcached port from the client
    // side's CIDR, which is the rule the estate was built to be diagnosed on.
    let (status, security_groups) = ec2(
        &router,
        "DescribeSecurityGroups",
        &[("GroupId.1", &cache_group_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeSecurityGroups to answer 200, got {status} with \
         {security_groups}"
    );
    let permission = block_of(&security_groups, "ipPermissions")
        .unwrap_or_else(|| panic!("case {case:?}: no ipPermissions in {security_groups}"));
    assert_eq!(
        (
            opt_element(permission, "ipProtocol"),
            opt_element(permission, "fromPort"),
            opt_element(permission, "toPort"),
            opt_element(permission, "cidrIp"),
        ),
        (
            Some("tcp".to_string()),
            Some(MEMCACHED_PORT.to_string()),
            Some(MEMCACHED_PORT.to_string()),
            Some(ECS_VPC_CIDR.to_string()),
        ),
        "case {case:?}: expected the declared ingress on the cache group, got \
         {security_groups}"
    );

    // READ 7, Amazon EC2: the gateway the estate joins its two sides with is available.
    let (status, gateways) = ec2(
        &router,
        "DescribeTransitGateways",
        &[("TransitGatewayIds.1", &gateway_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeTransitGateways to answer 200, got {status} with \
         {gateways}"
    );
    assert_eq!(
        opt_element(&gateways, "state").as_deref(),
        Some(GATEWAY_AVAILABLE),
        "case {case:?}: expected the estate's gateway available, got {gateways}"
    );

    // READ 8, Amazon EC2: both VPC attachments are available, and the cache attachment is
    // associated with the route table the template named for it.
    let (status, attachments) = ec2(
        &router,
        "DescribeTransitGatewayAttachments",
        &[
            ("Filter.1.Name", "transit-gateway-id"),
            ("Filter.1.Value.1", &gateway_id),
            ("Filter.2.Name", "resource-type"),
            ("Filter.2.Value.1", "vpc"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeTransitGatewayAttachments to answer 200, got {status} \
         with {attachments}"
    );
    let mut attached: Vec<String> = elements(&attachments, "resourceId");
    attached.sort();
    let mut both_vpcs = vec![cache_vpc.clone(), ecs_vpc.clone()];
    both_vpcs.sort();
    assert_eq!(
        attached, both_vpcs,
        "case {case:?}: expected one attachment per side of the estate, got {attachments}"
    );
    let cache_entry = blocks_of(&attachments, "item")
        .into_iter()
        .find(|item| {
            opt_element(item, "transitGatewayAttachmentId").as_deref() == Some(&cache_attachment)
        })
        .unwrap_or_else(|| panic!("case {case:?}: no cache attachment in {attachments}"));
    assert_eq!(
        opt_element(cache_entry, "state").as_deref(),
        Some(ATTACHMENT_AVAILABLE),
        "case {case:?}: expected the cache attachment available, got {cache_entry}"
    );
    let association = block_of(cache_entry, "association")
        .unwrap_or_else(|| panic!("case {case:?}: no association in {cache_entry}"));
    assert_eq!(
        (
            opt_element(association, "transitGatewayRouteTableId"),
            opt_element(association, "state"),
        ),
        (
            Some(cache_tgw_route_table.clone()),
            Some(ASSOCIATION_ASSOCIATED.to_string()),
        ),
        "case {case:?}: expected the cache attachment associated with the table the template \
         named, got {cache_entry}"
    );

    // READ 9, Amazon EC2: the table that attachment is associated with carries exactly the
    // routes the template declared in it — none for the row that declares none.
    let (status, routes) = ec2(
        &router,
        "SearchTransitGatewayRoutes",
        &[
            ("TransitGatewayRouteTableId", &cache_tgw_route_table),
            ("Filter.1.Name", "state"),
            ("Filter.1.Value.1", "active"),
            ("Filter.1.Value.2", "blackhole"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected SearchTransitGatewayRoutes to answer 200, got {status} with \
         {routes}"
    );
    let expected_destinations: Vec<String> = if row.static_route {
        vec![CACHE_VPC_CIDR.to_string()]
    } else {
        Vec::new()
    };
    assert_eq!(
        elements(&routes, "destinationCidrBlock"),
        expected_destinations,
        "case {case:?}: expected the searched table to carry exactly its declared routes, got \
         {routes}"
    );

    // The trajectory is a DIAGNOSIS: every call it makes is a read, so running it again
    // reports the same estate. Two snapshots taken through those same reads have to be equal
    // — a read that had moved a status or consumed something would show up here — and the
    // service the template asked for no task is running none.
    let handles = EstateHandles {
        service_arn: &service_arn,
        ecs_cluster: &ecs_cluster,
        cluster_id: &cluster_id,
        gateway_id: &gateway_id,
        cache_attachment: &cache_attachment,
        cache_tgw_route_table: &cache_tgw_route_table,
    };
    let before = estate_snapshot(&router, case, &handles).await;
    let again = estate_snapshot(&router, case, &handles).await;
    assert_eq!(
        again, before,
        "case {case:?}: expected the diagnosis to leave the estate unchanged, it read \
         {before:?} and then {again:?}"
    );
    let (status, tasks) = ecs(
        &router,
        "ListTasks",
        json!({"cluster": ecs_cluster, "serviceName": service_name}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListTasks to answer 200, got {status} with {tasks}"
    );
    assert_eq!(
        tasks
            .get("taskArns")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default(),
        0,
        "case {case:?}: expected no task for a service asked for none, got {tasks}"
    );

    // THE RULE, second half: the teardown concludes too, and the services that held the
    // estate's resources no longer hold them.
    let (status, body) = cloudformation(&router, "DeleteStack", &[("StackName", row.stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
    );
    if let Some(after) = settled_stack(&router, case, row.stack, "DELETE").await {
        assert_eq!(
            opt_element(&after, "StackStatus").as_deref(),
            Some(DELETE_COMPLETE),
            "case {case:?}: expected the teardown to conclude, got {after}"
        );
    }

    // The cluster goes with the stack. ElastiCache leaves a deleted cluster `deleting` until
    // the removal its clock owes comes due, so this waits for the CONDITION — the cluster being
    // gone — rather than for a fixed time.
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, reported) = elasticache(
            &router,
            "DescribeCacheClusters",
            &[("CacheClusterId", &cluster_id)],
        )
        .await;
        if status != 200 {
            assert_eq!(
                opt_element(&reported, "Code").as_deref(),
                Some("CacheClusterNotFound"),
                "case {case:?}: expected the modelled not-found code, got {reported}"
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the cluster to be gone with the stack, last read {reported}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }

    // And the gateway the estate built is gone from Amazon EC2 as well, so the teardown
    // released the resources rather than only forgetting them.
    let (status, gateways) = ec2(
        &router,
        "DescribeTransitGateways",
        &[("TransitGatewayIds.1", &gateway_id)],
    )
    .await;
    let remaining: Vec<String> = elements(&gateways, "state")
        .into_iter()
        .filter(|state| state != "deleted" && state != "deleting")
        .collect();
    assert!(
        status != 200 || remaining.is_empty(),
        "case {case:?}: expected the gateway taken down with the stack, got {status} with \
         {gateways}"
    );

    // A stack CloudFormation no longer holds is refused by name, with the sentence that
    // service words a read of a stack that does not exist with.
    let (status, refused) = cloudformation(
        &router,
        "DescribeStackResources",
        &[("StackName", row.stack)],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the deleted stack's read to be refused, got {status} with \
         {refused}"
    );
    assert_eq!(
        (
            element(&refused, "Code"),
            element(&refused, "Message"),
        ),
        (
            VALIDATION_ERROR.to_string(),
            format!("Stack with id {} does not exist", row.stack),
        ),
        "case {case:?}: expected the modelled refusal of a stack that does not exist, got \
         {refused}"
    );
}

/// RULE: the wider estate — two subnets a side, a transit gateway route table a side and a
/// two-node cluster — concludes its deploy, reads back off every owning service, and concludes
/// its teardown.
#[tokio::test]
async fn the_wide_transit_gateway_cache_estate_settles_and_reads_back() {
    the_estate_settles_and_reads_back(&ROWS[0]).await;
}

/// RULE (the same rule over a narrower estate): one subnet a side, both attachments on ONE
/// transit gateway route table, a single-node cluster and a static route in the searched table
/// settle exactly the same way.
#[tokio::test]
async fn the_narrow_transit_gateway_cache_estate_settles_and_reads_back() {
    the_estate_settles_and_reads_back(&ROWS[1]).await;
}
