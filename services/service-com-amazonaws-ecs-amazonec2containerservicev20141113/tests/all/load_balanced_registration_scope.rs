// SPDX-License-Identifier: CC0-1.0

//! WHICH Elastic Load Balancing v2 target groups an Amazon ECS service's running tasks become
//! targets of — the scope of the registration, rather than the fact of it.
//!
//! The rule under test, over the whole class rather than one service:
//!
//! > A running task of an ACTIVE service is registered as a target of exactly the target
//! > groups that service's own `loadBalancers` bindings name — one registration per (task,
//! > binding) at the task's own address on the binding's `containerPort`, in every group the
//! > service binds and in no other group — so a service that binds no target group registers
//! > nothing anywhere, and a group is never reached by the tasks of a service that does not
//! > bind it. How the load balancer comes to forward to a group (a listener's default action,
//! > a rule of that listener, a load balancer of its own) decides nothing about this.
//!
//! `CreateService$loadBalancers` is where AWS states it: "When a task from this service is
//! placed on a container instance, the container instance and port combination is registered
//! as a target in the target group that's specified here" — the group SPECIFIED, which is
//! what makes the set of registrations a function of the bindings alone.
//! `LoadBalancer$targetGroupArn` is what such a task is registered AS: "If your service's
//! task definition uses the `awsvpc` network mode, you must choose `ip` as the target type …
//! because tasks that use the `awsvpc` network mode are associated with an elastic network
//! interface, not an Amazon EC2 instance", so each row's group is an `ip` group and each
//! registration is at the private IPv4 address the task's interface attachment reports.
//!
//! The rows differ along what the rule generalises over: HOW MANY services share the wiring
//! (two behind one load balancer, two behind one each, one on its own), the PATH by which the
//! load balancer reaches a group (a listener's default action and a path-pattern rule of that
//! same listener, which is what path-based routing to several services is built out of), how
//! many groups ONE service binds (one, two), how many tasks each service places (one, two),
//! and whether a service carries a binding AT ALL — the last being the contrast that tells
//! "registered nowhere" apart from "registered somewhere else".
//!
//! `TargetHealth$State`'s own value set is asserted on every registration, so a target this
//! reports is one reported in a modelled state rather than an entry with no health at all
//! (`smithy_query(query="shape",shape="TargetHealthStateEnum",
//! model_path="services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/smithy-model/com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10.json")`).
//!
//! Nothing here reaches into a state struct: the target groups, their load balancers, the
//! listener and its rule are created through the Elastic Load Balancing v2 API on the one
//! shared engine, the services through the ECS front door, and every value asserted is read
//! back through `ListTasks`, `DescribeTasks` and `DescribeTargetHealth`.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{create_cluster, list, ok, poll_until, string};
use crate::load_balancer_target_groups::{
    attach_load_balancer, create_unattached_target_group, elb_call, emulator, first_text,
    member_blocks, target_health_of,
};
use crate::task_lifecycle::container;

/// The container every revision below declares, and the port it declares — the one every
/// binding attaches, since a binding may only name a port the revision has.
const CONTAINER: &str = "web";
const CONTAINER_PORT: i64 = 80;

/// The `Task$lastStatus` a task is registered at: "the number of tasks in the cluster that are
/// in the RUNNING state".
const RUNNING: &str = "RUNNING";

/// The subnet every `awsvpc` placement of this suite names, and the two the load balancers are
/// created across — the ids the shared harness holds in the account's Amazon VPC records
/// ([`crate::ecs_wire::seed_awsvpc_subnets`]).
const TASK_SUBNET: &str = "subnet-0abc1234ecs0lb";
const LOAD_BALANCER_SUBNETS: [&str; 2] = ["subnet-0abc1234ecs0lb0", "subnet-0abc1234ecs0lb1"];

/// Every value of `TargetHealthStateEnum`, spelled out from the ELBv2 model rather than
/// imported, so a wrong constant in the implementation cannot make this pass.
const TARGET_HEALTH_STATES: [&str; 7] = [
    "initial",
    "healthy",
    "unhealthy",
    "unhealthy.draining",
    "unused",
    "draining",
    "unavailable",
];

/// One service of a row: how many tasks it places, and which of the row's target groups its
/// `loadBalancers` bind.
struct Wired {
    /// Names the service and its task-definition family.
    label: &'static str,
    desired: i64,
    /// Indexes into [`Row::groups`] this service's bindings name — empty for a service
    /// created with an explicitly empty `loadBalancers` list.
    binds: &'static [usize],
}

/// One row: the groups it creates, how a load balancer reaches them, and the services that
/// run against them.
struct Row {
    case: &'static str,
    /// Names this row's cluster.
    label: &'static str,
    /// One name per `ip` target group the row creates, in the order the indexes in
    /// [`Wired::binds`] refer to them.
    groups: &'static [&'static str],
    /// Whether ONE load balancer reaches every group of the row — the first on its listener's
    /// default action and each later one on a path-pattern rule of that same listener, which
    /// is how traffic is routed by path to several services — or each group has a load
    /// balancer and listener of its own.
    shared_load_balancer: bool,
    services: &'static [Wired],
}

impl Row {
    /// How many registrations the group at `index` must end up holding: one per task of every
    /// service that binds it, and none at all for a group no service binds.
    fn expected_count(&self, index: usize) -> usize {
        self.services
            .iter()
            .filter(|wired| wired.binds.contains(&index))
            .map(|wired| usize::try_from(wired.desired).unwrap_or_default())
            .sum()
    }
}

const ROWS: [Row; 4] = [
    Row {
        // The recorded shape of path-based routing to several services: two groups behind ONE
        // load balancer, the second reached only through a rule of its listener.
        case: "two services behind one load balancer, one on the listener's default action \
               and one on a path-pattern rule of it",
        label: "lbscopepath",
        groups: &["lbscopepatha", "lbscopepathb"],
        shared_load_balancer: true,
        services: &[
            Wired {
                label: "deflt",
                desired: 1,
                binds: &[0],
            },
            Wired {
                label: "ruled",
                desired: 2,
                binds: &[1],
            },
        ],
    },
    Row {
        // The contrast: a service created with an empty `loadBalancers` list beside one that
        // binds a group, with a group of its own standing ready. Its tasks run, and nothing
        // is registered for them — here or in the sibling's group.
        case: "a bound service beside one that binds no target group at all",
        label: "lbscopenone",
        groups: &["lbscopenonea", "lbscopenoneb"],
        shared_load_balancer: false,
        services: &[
            Wired {
                label: "bound",
                desired: 1,
                binds: &[0],
            },
            Wired {
                label: "unbound",
                desired: 1,
                binds: &[],
            },
        ],
    },
    Row {
        // One service, TWO bindings: a registration is made per binding, so both groups hold
        // the same task's address.
        case: "one service binding two target groups",
        label: "lbscopepair",
        groups: &["lbscopepaira", "lbscopepairb"],
        shared_load_balancer: false,
        services: &[Wired {
            label: "both",
            desired: 1,
            binds: &[0, 1],
        }],
    },
    Row {
        // Two services behind a load balancer each, the first placing more than one task: the
        // scope is the binding's, not the load balancer's.
        case: "two services behind a load balancer each",
        label: "lbscopeapart",
        groups: &["lbscopeaparta", "lbscopeapartb"],
        shared_load_balancer: false,
        services: &[
            Wired {
                label: "left",
                desired: 2,
                binds: &[0],
            },
            Wired {
                label: "right",
                desired: 1,
                binds: &[1],
            },
        ],
    },
];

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

/// Create one internet-facing load balancer across the two subnets this suite builds in, and
/// answer its ARN.
async fn create_load_balancer(router: &MultiServiceRouter, name: &str, case: &str) -> String {
    let body = elb_ok(
        router,
        "CreateLoadBalancer",
        &[
            ("Name", name),
            ("Subnets.member.1", LOAD_BALANCER_SUBNETS[0]),
            ("Subnets.member.2", LOAD_BALANCER_SUBNETS[1]),
        ],
        case,
    )
    .await;
    first_text(&body, "LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {case:?}: the create answers the load balancer's ARN"))
}

/// Create a listener on `load_balancer` whose default action forwards to `target_group`, and
/// answer the listener's ARN.
async fn create_listener(
    router: &MultiServiceRouter,
    load_balancer: &str,
    target_group: &str,
    case: &str,
) -> String {
    let body = elb_ok(
        router,
        "CreateListener",
        &[
            ("LoadBalancerArn", load_balancer),
            ("Protocol", "HTTP"),
            ("Port", "80"),
            ("DefaultActions.member.1.Type", "forward"),
            ("DefaultActions.member.1.TargetGroupArn", target_group),
        ],
        case,
    )
    .await;
    first_text(&body, "ListenerArn")
        .unwrap_or_else(|| panic!("case {case:?}: the create answers the listener's ARN"))
}

/// Create a rule on `listener` forwarding the path prefix of `ordinal` to `target_group` —
/// the path-based routing a group reached by no default action is reached through.
async fn create_path_rule(
    router: &MultiServiceRouter,
    listener: &str,
    target_group: &str,
    ordinal: usize,
    case: &str,
) {
    let priority = ordinal.to_string();
    let path = format!("/{ordinal}/*");
    elb_ok(
        router,
        "CreateRule",
        &[
            ("ListenerArn", listener),
            ("Priority", &priority),
            ("Conditions.member.1.Field", "path-pattern"),
            ("Conditions.member.1.Values.member.1", &path),
            ("Actions.member.1.Type", "forward"),
            ("Actions.member.1.TargetGroupArn", target_group),
        ],
        case,
    )
    .await;
}

/// Create this row's `ip` target groups and the load balancing that reaches them, and answer
/// their ARNs in the order [`Row::groups`] names them.
///
/// The load balancer is part of the fixture rather than an extra: a target group no load
/// balancer forwards to cannot be bound to a service at all, so a group this row means a
/// service to bind has to be reached by one — which [`attach_load_balancer`] asserts for the
/// one group its own load balancer forwards to, and which is asserted here for the groups ONE
/// load balancer reaches through its listener's rules.
async fn wire_groups(router: &MultiServiceRouter, row: &Row) -> Vec<String> {
    let case = row.case;
    let mut arns = Vec::new();
    for name in row.groups {
        arns.push(create_unattached_target_group(router, name, "ip", case).await);
    }
    if !row.shared_load_balancer {
        // A group reached by a load balancer of its own is wired by the shared fixture every
        // suite of this binary uses, which asserts the association it made.
        for (name, arn) in row.groups.iter().zip(&arns) {
            attach_load_balancer(router, name, arn, case).await;
        }
        return arns;
    }
    let load_balancer = create_load_balancer(router, &format!("{}-alb", row.label), case).await;
    let listener = create_listener(router, &load_balancer, &arns[0], case).await;
    for (ordinal, arn) in arns.iter().enumerate().skip(1) {
        create_path_rule(router, &listener, arn, ordinal, case).await;
    }
    for (name, arn) in row.groups.iter().zip(&arns) {
        let described = elb_ok(
            router,
            "DescribeTargetGroups",
            &[("TargetGroupArns.member.1", arn)],
            case,
        )
        .await;
        assert!(
            described.contains(load_balancer.as_str()),
            "case {case:?}: the group {name} must be one the load balancer {load_balancer} \
             forwards to, got {described}"
        );
    }
    arns
}

/// Register the revision one service of the row runs: an `awsvpc`, Fargate-compatible revision
/// whose single container declares the port the bindings attach.
async fn register_definition(router: &MultiServiceRouter, wired: &Wired, case: &str) {
    let mut web = container(CONTAINER, "public.ecr.aws/nginx/nginx:latest");
    web["portMappings"] = json!([{ "containerPort": CONTAINER_PORT, "protocol": "tcp" }]);
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": wired.label,
            "networkMode": "awsvpc",
            "cpu": "256",
            "memory": "512",
            "requiresCompatibilities": ["FARGATE"],
            "containerDefinitions": [web],
        }),
        case,
    )
    .await;
}

/// Create one service of the row, bound to exactly the groups [`Wired::binds`] names.
async fn create_service(
    router: &MultiServiceRouter,
    row: &Row,
    wired: &Wired,
    groups: &[String],
    case: &str,
) {
    let bindings: Vec<Value> = wired
        .binds
        .iter()
        .map(|index| {
            json!({
                "targetGroupArn": groups[*index],
                "containerName": CONTAINER,
                "containerPort": CONTAINER_PORT,
            })
        })
        .collect();
    let created = ok(
        router,
        "CreateService",
        json!({
            "cluster": row.label,
            "serviceName": wired.label,
            "taskDefinition": wired.label,
            "desiredCount": wired.desired,
            "launchType": "FARGATE",
            "networkConfiguration": {
                "awsvpcConfiguration": { "subnets": [TASK_SUBNET] },
            },
            "loadBalancers": bindings,
        }),
        case,
    )
    .await;
    assert_eq!(
        list(&created["service"], "loadBalancers", case).len(),
        wired.binds.len(),
        "case {case:?}: the created service {} must hold the bindings the create asked for, \
         got {created}",
        wired.label
    );
}

/// Every task of one service, as `(lastStatus, the address its interface attachment reports)`.
async fn service_tasks(
    router: &MultiServiceRouter,
    cluster: &str,
    service: &str,
    case: &str,
) -> Vec<Value> {
    let listed = ok(
        router,
        "ListTasks",
        json!({ "cluster": cluster, "serviceName": service }),
        case,
    )
    .await;
    let arns = list(&listed, "taskArns", case);
    if arns.is_empty() {
        return Vec::new();
    }
    let described = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": cluster, "tasks": arns }),
        case,
    )
    .await;
    list(&described, "tasks", case)
        .into_iter()
        .map(|task| {
            let address = list(&task, "attachments", case)
                .into_iter()
                .flat_map(|attachment| list(&attachment, "details", case))
                .find(|detail| detail["name"] == json!("privateIPv4Address"))
                .and_then(|detail| detail["value"].as_str().map(str::to_string))
                .unwrap_or_default();
            json!({ "status": string(&task, "lastStatus", case), "address": address })
        })
        .collect()
}

/// Every registration of one target group, as `DescribeTargetHealth` reports it.
///
/// The state is read out of the description's OWN `TargetHealth` block
/// ([`target_health_of`]), because a description also carries an `AdministrativeOverride`
/// whose members are named `State`, `Reason` and `Description` too.
async fn group_targets(router: &MultiServiceRouter, group: &str, case: &str) -> Vec<Value> {
    let body = elb_ok(
        router,
        "DescribeTargetHealth",
        &[("TargetGroupArn", group)],
        case,
    )
    .await;
    member_blocks(&body)
        .into_iter()
        .map(|description| {
            json!({
                "id": first_text(description, "Id").unwrap_or_default(),
                "port": first_text(description, "Port").unwrap_or_default(),
                "state": first_text(target_health_of(description), "State").unwrap_or_default(),
            })
        })
        .collect()
}

/// One reading of everything this row asserts over: each service's tasks, and each group's
/// registrations.
///
/// The TASKS are read before the registrations, so a group found without a running task's
/// registration was already missing it when the task was read.
async fn reading(router: &MultiServiceRouter, row: &Row, groups: &[String]) -> Value {
    let mut services = serde_json::Map::new();
    for wired in row.services {
        services.insert(
            wired.label.to_string(),
            Value::Array(service_tasks(router, row.label, wired.label, row.case).await),
        );
    }
    let mut targets = serde_json::Map::new();
    for (name, arn) in row.groups.iter().zip(groups) {
        targets.insert(
            (*name).to_string(),
            Value::Array(group_targets(router, arn, row.case).await),
        );
    }
    json!({ "services": services, "targets": targets })
}

/// The tasks of one service in a reading.
fn tasks_of(reading: &Value, wired: &Wired) -> Vec<Value> {
    reading["services"][wired.label]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The registrations of one group in a reading.
fn targets_of(reading: &Value, group: &str) -> Vec<Value> {
    reading["targets"][group].as_array().cloned().unwrap_or_default()
}

/// Whether this row has converged: every service placed the tasks it was asked for and runs
/// them, and every group some service binds holds the registration count those tasks owe it.
///
/// A group NO service binds is left out of this: a count that is zero from the first reading
/// is no evidence of convergence, so its emptiness is asserted against the settled reading
/// instead — once the service that binds nothing is already running its tasks.
fn settled(row: &Row, reading: &Value) -> bool {
    let running = row.services.iter().all(|wired| {
        let tasks = tasks_of(reading, wired);
        tasks.len() == usize::try_from(wired.desired).unwrap_or_default()
            && tasks.iter().all(|task| task["status"] == json!(RUNNING))
    });
    let registered = row
        .groups
        .iter()
        .enumerate()
        .filter(|(index, _)| row.expected_count(*index) > 0)
        .all(|(index, name)| targets_of(reading, name).len() == row.expected_count(index));
    running && registered
}

/// RULE: a running task of a service is a target of exactly the groups that service's
/// `loadBalancers` name — one registration per binding at the task's own address and the
/// binding's container port — and of no other group, whichever way a load balancer reaches
/// those groups and whether or not the service binds any at all.
///
/// The rows share nothing — each builds its own engine, cluster and wiring — so they run
/// CONCURRENTLY: every one of them waits out the start of an `awsvpc` task, and waiting those
/// starts out one after another would be their sum.
#[tokio::test]
async fn a_task_is_registered_in_every_group_its_service_binds_and_in_no_other() {
    let (first, second, third, fourth) = (&ROWS[0], &ROWS[1], &ROWS[2], &ROWS[3]);
    tokio::join!(
        one_row(first),
        one_row(second),
        one_row(third),
        one_row(fourth),
    );
}

/// One row of the table, end to end.
async fn one_row(row: &Row) {
    let case = row.case;
    let router = emulator();
    let groups = wire_groups(&router, row).await;
    create_cluster(&router, row.label, case).await;
    for wired in row.services {
        register_definition(&router, wired, case).await;
        create_service(&router, row, wired, &groups, case).await;
    }

    let settled_reading = poll_until(
        case,
        "every service to run the tasks it was asked for, each registered in the groups it \
         binds",
        || reading(&router, row, &groups),
        |reading| settled(row, reading),
    )
    .await;

    // Every address the row's running tasks hold, per service — and no two tasks anywhere in
    // the row at one address, which is what makes the membership assertions below meaningful.
    let mut every_address: BTreeSet<String> = BTreeSet::new();
    let mut addresses: Vec<BTreeSet<String>> = Vec::new();
    for wired in row.services {
        let tasks = tasks_of(&settled_reading, wired);
        assert_eq!(
            tasks.len(),
            usize::try_from(wired.desired).unwrap_or_default(),
            "case {case:?}: expected the service {} to place the {} task(s) it was asked for, \
             got {tasks:?}",
            wired.label,
            wired.desired
        );
        let mut held = BTreeSet::new();
        for task in &tasks {
            assert_eq!(
                task["status"], json!(RUNNING),
                "case {case:?}: expected every task of the service {} to be {RUNNING}, got \
                 {task}",
                wired.label
            );
            let address = task["address"].as_str().unwrap_or_default().to_string();
            assert!(
                !address.is_empty(),
                "case {case:?}: an awsvpc task is reached at the address its interface \
                 attachment reports, got {task}"
            );
            assert!(
                every_address.insert(address.clone()),
                "case {case:?}: expected every task of the row at its own address, got {address} \
                 twice among {settled_reading}"
            );
            held.insert(address);
        }
        addresses.push(held);
    }

    // And each group holds EXACTLY the registrations the bindings owe it: one per task of
    // every service that binds it, at that task's address on the binding's container port,
    // and nothing at all where no service binds it.
    let port = CONTAINER_PORT.to_string();
    for (index, name) in row.groups.iter().enumerate() {
        let expected: BTreeSet<(String, String)> = row
            .services
            .iter()
            .enumerate()
            .filter(|(_, wired)| wired.binds.contains(&index))
            .flat_map(|(ordinal, _)| {
                addresses[ordinal]
                    .iter()
                    .map(|address| (address.clone(), port.clone()))
            })
            .collect();
        let reported = targets_of(&settled_reading, name);
        let held: BTreeSet<(String, String)> = reported
            .iter()
            .map(|target| {
                (
                    target["id"].as_str().unwrap_or_default().to_string(),
                    target["port"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        assert_eq!(
            held, expected,
            "case {case:?}: expected the group {name} to hold exactly the targets its bindings \
             owe it, got {reported:?} against the tasks {settled_reading}"
        );
        assert_eq!(
            reported.len(),
            expected.len(),
            "case {case:?}: expected one registration per task binding the group {name}, got \
             {reported:?}"
        );
        for target in &reported {
            let state = target["state"].as_str().unwrap_or_default();
            assert!(
                TARGET_HEALTH_STATES.contains(&state),
                "case {case:?}: a registration of the group {name} is reported in a modelled \
                 state, got {target} among {TARGET_HEALTH_STATES:?}"
            );
        }
    }
}
