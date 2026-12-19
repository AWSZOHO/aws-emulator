// SPDX-License-Identifier: CC0-1.0

//! One container of a service bound to TWO target groups, on two of the ports it publishes.
//!
//! RULE under test: **a service may bind several `loadBalancers` entries for ONE container, each
//! naming a different `containerPort` and a different target group, and a task of such a service
//! is registered in EVERY one of those groups — at its own interface address, on the port its
//! entry names — before it reaches `RUNNING`.**
//!
//! The grounds. `CreateService$loadBalancers` is a list, and the shape it holds pairs a target
//! group with the container and port its traffic arrives on: "If the service is using the
//! `ECS` deployment controller, you are limited to 5 target groups", so more than one entry per
//! service is the normal shape — and `LoadBalancer$containerPort` is "the port on the container
//! to associate with the load balancer", which a container that publishes two ports has two of.
//! The registration itself is the task-level work Amazon ECS finishes before a task is running
//! ("`ACTIVATING`: after a task has reached the RUNNING state, any container-level and task-level
//! work is being performed"), so a task that owes two of them is running once both are made —
//! never one that owes a registration nothing is ever going to hold.
//!
//! Three crates are mounted on ONE shared engine for it, the way the production router mounts
//! them. The registrations are read back through Elastic Load Balancing's own
//! `DescribeTargetHealth`, so what this pins is what a client of that service sees.
//!
//! The rows differ along what the rule generalises over: the PORTS the container publishes and
//! the entries name — the published port beside a second one, and two ports neither of which is
//! the first — and whether the two groups take the same traffic port as the entries name or one
//! of their own.

use std::time::{Duration, Instant};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::default_network_alb_service::{gatewayed_vpc, security_group};
use crate::ecs_wire::{create_cluster, ec2_form, ok, string, AWSVPC_START};
use crate::load_balancer_target_groups::{all_texts, elb_call, first_text};

/// The cluster every service below runs in, and the one container every revision declares.
const CLUSTER: &str = "multiport";
const CONTAINER: &str = "app";

/// An image whose own server serves a directory of its filesystem.
const IMAGE: &str = "public.ecr.aws/docker/library/nginx:alpine";

/// The network these services run in.
const VPC_CIDR: &str = "10.94.0.0/16";
const SUBNET_CIDRS: [&str; 2] = ["10.94.1.0/24", "10.94.2.0/24"];

/// How long one clock-owed move is waited for, and how often it is looked at again.
const DEADLINE: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(100);

/// The emulator this suite drives.
fn emulator() -> MultiServiceRouter {
    let engine: std::sync::Arc<engine::InMemoryEngine> =
        std::sync::Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            std::sync::Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        std::sync::Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// One Elastic Load Balancing v2 call that must succeed, as the body it answered.
async fn elb_ok(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, &str)],
    case: &str,
) -> String {
    let (status, body) = elb_call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {action} to answer 200, got {status} with {body}"
    );
    body
}

/// One row: the two ports the container publishes and the entries name, and the port the groups
/// themselves carry.
struct Row {
    case: &'static str,
    label: &'static str,
    ports: [i64; 2],
    /// The `Port` each target group is created with, which a registration that names its own
    /// port overrides ("you can override the port for a target when you register it").
    group_ports: [i64; 2],
}

const ROWS: &[Row] = &[
    Row {
        case: "the published port beside an admin port, each group on its own",
        label: "appadmin",
        ports: [80, 8080],
        group_ports: [80, 8080],
    },
    Row {
        case: "two ports neither of which is the published one, both groups on one port",
        label: "twoother",
        ports: [9000, 9001],
        group_ports: [9000, 9000],
    },
];

/// RULE: a task of a service bound to two groups for one container is registered in both, on the
/// port its own entry names, and reaches `RUNNING`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_container_bound_twice_is_registered_in_both_groups_on_its_own_ports() {
    let router = emulator();
    let setup = "a service binding one container to two target groups";
    let (vpc, subnets) = gatewayed_vpc(&router, setup, VPC_CIDR, SUBNET_CIDRS).await;
    let load_balancer_group =
        security_group(&router, &vpc, "multiport-alb", "the load balancers own group", setup).await;
    let task_group =
        security_group(&router, &vpc, "multiport-task", "the tasks own group", setup).await;
    ec2_form(
        &router,
        "AuthorizeSecurityGroupIngress",
        &[
            ("GroupId", &task_group),
            ("IpPermissions.1.IpProtocol", "tcp"),
            ("IpPermissions.1.FromPort", "1"),
            ("IpPermissions.1.ToPort", "65535"),
            ("IpPermissions.1.Groups.1.GroupId", &load_balancer_group),
        ],
        setup,
    )
    .await;
    create_cluster(&router, CLUSTER, setup).await;

    for row in ROWS {
        let case = row.case;
        // The two groups, and one load balancer forwarding to each of them: a group no listener
        // forwards to cannot be bound to a service at all.
        let balanced = elb_ok(
            &router,
            "CreateLoadBalancer",
            &[
                ("Name", row.label),
                ("Type", "application"),
                ("Scheme", "internet-facing"),
                ("Subnets.member.1", &subnets[0]),
                ("Subnets.member.2", &subnets[1]),
                ("SecurityGroups.member.1", &load_balancer_group),
            ],
            case,
        )
        .await;
        let balancer = first_text(&balanced, "LoadBalancerArn")
            .unwrap_or_else(|| panic!("case {case:?}: the load balancer must be created"));
        let mut groups = Vec::new();
        for (index, port) in row.group_ports.iter().enumerate() {
            let created = elb_ok(
                &router,
                "CreateTargetGroup",
                &[
                    ("Name", &format!("{}-{index}", row.label)),
                    ("Protocol", "HTTP"),
                    ("Port", &port.to_string()),
                    ("TargetType", "ip"),
                    ("VpcId", &vpc),
                    ("HealthCheckProtocol", "HTTP"),
                    ("HealthCheckPath", "/"),
                ],
                case,
            )
            .await;
            let group = first_text(&created, "TargetGroupArn")
                .unwrap_or_else(|| panic!("case {case:?}: the target group must be created"));
            elb_ok(
                &router,
                "CreateListener",
                &[
                    ("LoadBalancerArn", &balancer),
                    ("Protocol", "HTTP"),
                    ("Port", &row.ports[index].to_string()),
                    ("DefaultActions.member.1.Type", "forward"),
                    ("DefaultActions.member.1.TargetGroupArn", &group),
                ],
                case,
            )
            .await;
            groups.push(group);
        }

        // One container publishing both ports, bound to both groups.
        let program = format!(
            "mkdir -p /srv && echo served > /srv/index.html && nginx -g 'daemon off;' & \
             python3 -m http.server {} --directory /srv",
            row.ports[1],
        );
        let registered = ok(
            &router,
            "RegisterTaskDefinition",
            json!({
                "family": row.label,
                "networkMode": "awsvpc",
                "cpu": "256",
                "memory": "512",
                "requiresCompatibilities": ["FARGATE"],
                "containerDefinitions": [{
                    "name": CONTAINER,
                    "image": IMAGE,
                    "memory": 128,
                    "portMappings": [
                        { "containerPort": row.ports[0] },
                        { "containerPort": row.ports[1] },
                    ],
                    "command": ["/bin/sh", "-c", program],
                }],
            }),
            case,
        )
        .await;
        let revision = string(&registered["taskDefinition"], "taskDefinitionArn", case);
        ok(
            &router,
            "CreateService",
            json!({
                "cluster": CLUSTER,
                "serviceName": row.label,
                "taskDefinition": revision,
                "desiredCount": 1,
                "launchType": "FARGATE",
                "networkConfiguration": {
                    "awsvpcConfiguration": {
                        "subnets": [subnets[0]],
                        "securityGroups": [task_group],
                        "assignPublicIp": "ENABLED",
                    }
                },
                "loadBalancers": [
                    {
                        "targetGroupArn": groups[0],
                        "containerName": CONTAINER,
                        "containerPort": row.ports[0],
                    },
                    {
                        "targetGroupArn": groups[1],
                        "containerName": CONTAINER,
                        "containerPort": row.ports[1],
                    },
                ],
            }),
            case,
        )
        .await;

        // The task RUNS — which it does only once both registrations it owes are in place — and
        // each group holds it at the port that group's own entry names.
        let address = running_task_address(&router, row.label, case).await;
        for (index, group) in groups.iter().enumerate() {
            let registered = registrations_reaching(&router, group, 1, case).await;
            assert_eq!(
                registered,
                vec![(address.clone(), row.ports[index].to_string())],
                "case {case:?}: expected the task registered in group {index} on port {}, got \
                 {registered:?}",
                row.ports[index]
            );
        }
    }
}

/// The interface address of the one RUNNING task of `service`, polled for until it has one.
async fn running_task_address(
    router: &MultiServiceRouter,
    service: &str,
    case: &str,
) -> String {
    let deadline = Instant::now() + AWSVPC_START + DEADLINE;
    loop {
        let listed = ok(
            router,
            "ListTasks",
            json!({ "cluster": CLUSTER, "serviceName": service, "desiredStatus": "RUNNING" }),
            case,
        )
        .await;
        let arns: Vec<String> = listed["taskArns"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|arn| arn.as_str().map(str::to_string))
            .collect();
        if !arns.is_empty() {
            let described = ok(
                router,
                "DescribeTasks",
                json!({ "cluster": CLUSTER, "tasks": arns.clone() }),
                case,
            )
            .await;
            let running = described["tasks"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|task| task["lastStatus"].as_str() == Some("RUNNING"))
                .and_then(|task| {
                    task["attachments"]
                        .as_array()?
                        .iter()
                        .filter_map(|attachment| attachment["details"].as_array())
                        .flatten()
                        .find(|detail| detail["name"].as_str() == Some("privateIPv4Address"))
                        .and_then(|detail| detail["value"].as_str())
                        .map(str::to_string)
                });
            if let Some(address) = running {
                return address;
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the service's task to reach RUNNING with an interface \
             address, it last listed {arns:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Look again at `group` until it reports `expected` registrations, and answer them as the
/// `(Id, Port)` pairs `DescribeTargetHealth` carries.
async fn registrations_reaching(
    router: &MultiServiceRouter,
    group: &str,
    expected: usize,
    case: &str,
) -> Vec<(String, String)> {
    let deadline = Instant::now() + AWSVPC_START + DEADLINE;
    loop {
        let body = elb_ok(
            router,
            "DescribeTargetHealth",
            &[("TargetGroupArn", group)],
            case,
        )
        .await;
        let ports = all_texts(&body, "Port");
        let held: Vec<(String, String)> = all_texts(&body, "Id")
            .into_iter()
            .enumerate()
            .map(|(at, id)| (id, ports.get(at).cloned().unwrap_or_default()))
            .collect();
        if held.len() == expected {
            return held;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {expected} registration(s) in the target group, got {held:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}
