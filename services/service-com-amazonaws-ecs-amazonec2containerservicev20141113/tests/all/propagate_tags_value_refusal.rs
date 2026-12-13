// SPDX-License-Identifier: CC0-1.0

//! What Amazon ECS SAYS when a request names a tag source `propagateTags` cannot carry,
//! driven end to end over the shared wire harness in [`crate::ecs_wire`] — the same front
//! door a client uses, so nothing reaches into the state struct.
//!
//! The rule under test: a `propagateTags` value the member cannot carry is refused HTTP 400
//! with the modelled `InvalidParameterException` and the ONE sentence `Invalid value for
//! propagateTags` — the fixed words and the member as the API publishes its name, with
//! neither the value the request stated nor the set the member accepts in it. It holds for
//! BOTH conditions the member has: a value outside the set its own enum publishes, and a
//! value that set does publish which the operation does not take
//! (`RunTask$propagateTags`: "An error will be received if you specify the SERVICE option
//! when running a task"), so one member's refusals do not read two different ways.
//!
//! The rule is a property of that MEMBER, not of one operation or one spelling of a wrong
//! value, so the table spans every operation whose input carries it — `smithy_query(
//! query="operation", operation="CreateService,UpdateService,RunTask,StartTask")`, each
//! with a `propagateTags` targeting `com.amazonaws.ecs#PropagateTags`, whose values are
//! TASK_DEFINITION, SERVICE and NONE (`smithy_query(query="shape",
//! shape="PropagateTags")`) — and the form of the value it carries: a lower-case spelling
//! of a member, a mixed-case one, a truncation, a value of each OTHER tag-propagation enum
//! this API publishes, an empty string, a padded one, and the in-set SERVICE a standalone
//! placement will not take. The recorded divergence — an out-of-set `propagateTags` on
//! `StartTask` — is one row.
//!
//! The contrast rows pin what the sentence is NOT: the same condition on a member of
//! another enum keeps the wording that member's own surface states it in, so this is one
//! member's sentence rather than a rename of every enum refusal. The `propagateTags` of a
//! GATEWAY and of a managed-instances provider — other members of this API that share the
//! NAME while their enums publish other sets — are pinned beside their own surfaces in
//! `crate::gateway_identity_and_enum_refusals` and
//! `crate::managed_instances_provider_members`, and a row for each is here too.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    cluster_with_capacity, list, ok, refusal, register_definition, register_instance, service,
    string, ACCOUNT, SIGNED_REGION,
};
use crate::express_gateway_services::infrastructure_role;

/// The error code every refusal below carries: the one validation error this service's
/// operations model.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The cluster every request below names.
const CLUSTER: &str = "propagateplane";

/// The task-definition family every placement below runs.
const FAMILY: &str = "propagatefamily";

/// The service the `UpdateService` rows act on.
const SERVICE_NAME: &str = "propagate-service";

/// The EC2 instance the `StartTask` rows place on.
const INSTANCE_ID: &str = "i-0a1b2c3d4e5f60718";

/// The whole sentence a `propagateTags` value the member cannot carry earns.
const INVALID_VALUE: &str = "Invalid value for propagateTags";

/// A router holding the cluster with capacity, one revision of [`FAMILY`] and one service,
/// so every row is refused for the value under test rather than for a resource it could not
/// resolve. Answers the container instance the `StartTask` rows name.
async fn fixture() -> (MultiServiceRouter, String) {
    let router = service();
    cluster_with_capacity(&router, CLUSTER, "fixture").await;
    let host = register_instance(&router, CLUSTER, INSTANCE_ID, "fixture").await;
    register_definition(&router, FAMILY, "fixture").await;
    ok(
        &router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": SERVICE_NAME,
            "taskDefinition": FAMILY,
            "desiredCount": 0,
        }),
        "fixture",
    )
    .await;
    (router, host)
}

/// The request each operation carries `propagateTags` in: the members that operation
/// requires, plus the value under test.
fn request(operation: &str, name: &str, host: &str, value: &str) -> Value {
    let mut request = match operation {
        "CreateService" => json!({
            "cluster": CLUSTER,
            "serviceName": name,
            "taskDefinition": FAMILY,
            "desiredCount": 0,
        }),
        "UpdateService" => json!({ "cluster": CLUSTER, "service": SERVICE_NAME }),
        "RunTask" => json!({ "cluster": CLUSTER, "taskDefinition": FAMILY, "count": 1 }),
        "StartTask" => json!({
            "cluster": CLUSTER,
            "taskDefinition": FAMILY,
            "containerInstances": [host],
        }),
        other => panic!("no request shape for {other}"),
    };
    request["propagateTags"] = json!(value);
    request
}

/// The values the four operations above are driven with: every form of a value the member
/// cannot carry. The three enum members themselves are the ACCEPTED control below, except
/// for SERVICE, which the standalone placements refuse for the operation.
const REFUSED_VALUES: [(&str, &str); 8] = [
    ("the lower-case spelling of a member", "service"),
    ("a mixed-case spelling of a member", "Task_Definition"),
    ("a truncated member", "TASK_DEFINITIO"),
    // The values the OTHER tag-propagation enums of this API publish, each outside this
    // member's own set: `PropagateGatewayTags` -> GATEWAY, `DaemonPropagateTags` -> DAEMON,
    // `PropagateMITags` -> CAPACITY_PROVIDER.
    ("a gateway's tag source", "GATEWAY"),
    ("a daemon's tag source", "DAEMON"),
    ("a capacity provider's tag source", "CAPACITY_PROVIDER"),
    ("no value at all", ""),
    ("a member padded with spaces", " NONE "),
];

#[tokio::test]
async fn a_propagate_tags_value_the_member_cannot_carry_names_the_member_and_nothing_else() {
    let (router, host) = fixture().await;

    for operation in ["CreateService", "UpdateService", "RunTask", "StartTask"] {
        for (index, (what, value)) in REFUSED_VALUES.iter().enumerate() {
            let case = format!("{operation}, {what}");
            let name = format!("propagatesvc{index}");
            let (code, message) = refusal(
                &router,
                operation,
                request(operation, &name, &host, value),
                &case,
            )
            .await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (INVALID_PARAMETER, INVALID_VALUE),
                "case {case:?}: expected the member-naming refusal, got {code} with {message:?}"
            );
            // The two things the sentence never carries: the value the request stated, and
            // the set the member accepts.
            assert!(
                !message.contains('[') && (value.trim().is_empty() || !message.contains(value)),
                "case {case:?}: the sentence must carry neither the value nor the set, got \
                 {message:?}"
            );
        }
    }

    // The in-set value a standalone placement will not take earns the SAME sentence: one
    // member, one way of saying its value is not one it can carry here.
    for operation in ["RunTask", "StartTask"] {
        let case = format!("{operation}, a service's tag source on a standalone placement");
        let (code, message) = refusal(
            &router,
            operation,
            request(operation, "propagatesvcservice", &host, "SERVICE"),
            &case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, INVALID_VALUE),
            "case {case:?}: expected the member-naming refusal, got {code} with {message:?}"
        );
    }
}

#[tokio::test]
async fn the_sentence_is_this_members_own_and_not_every_enum_refusal() {
    let (router, _host) = fixture().await;

    // One row per contrast: the member, the request that breaks its set, and the whole
    // sentence that member's own surface states the condition in.
    let rows: [(&str, &str, Value, &str); 4] = [
        (
            // Another member of the SAME operation, whose own enum is another set.
            "assignPublicIp on a create",
            "CreateService",
            json!({
                "cluster": CLUSTER,
                "serviceName": "propagatecontrastassign",
                "taskDefinition": FAMILY,
                "desiredCount": 0,
                "networkConfiguration": { "awsvpcConfiguration": {
                    "subnets": ["subnet-0123456789abcdef0"],
                    "assignPublicIp": "enabled",
                } },
            }),
            "assign public ip should be one of [DISABLED,ENABLED]",
        ),
        (
            "schedulingStrategy on a create",
            "CreateService",
            json!({
                "cluster": CLUSTER,
                "serviceName": "propagatecontraststrategy",
                "taskDefinition": FAMILY,
                "desiredCount": 0,
                "schedulingStrategy": "replica",
            }),
            "scheduling strategy should be one of [DAEMON,REPLICA]",
        ),
        (
            // The `propagateTags` of a DAEMON: the same member NAME, whose enum publishes
            // DAEMON and NONE, so it keeps the sentence that surface states.
            "a daemon's propagateTags",
            "CreateDaemon",
            json!({
                "clusterArn": CLUSTER,
                "daemonName": "propagatecontrastdaemon",
                "daemonTaskDefinitionArn": format!(
                    "arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:daemon-task-definition/contrast:1"
                ),
                "capacityProviderArns": [format!(
                    "arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:capacity-provider/contrast"
                )],
                "propagateTags": "SERVICE",
            }),
            "propagate tags should be one of [DAEMON,NONE]",
        ),
        (
            // And the `propagateTags` of a GATEWAY, whose surface words every out-of-set
            // value from the request.
            "a gateway's propagateTags",
            "CreateGateway",
            json!({
                "name": "propagatecontrastgateway",
                "infrastructureRoleArn": infrastructure_role(),
                "configuration": { "hostSharedAlb": {} },
                "propagateTags": "SERVICE",
            }),
            "Invalid propagateTags 'SERVICE'. Valid values are: [GATEWAY, NONE]",
        ),
    ];

    for (case, operation, body, expected) in rows {
        let (code, message) = refusal(&router, operation, body, case).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, expected),
            "case {case:?}: expected {expected:?}, got {code} with {message:?}"
        );
    }
}

#[tokio::test]
async fn a_refused_propagate_tags_stores_nothing_and_each_member_of_the_set_is_served() {
    let (router, host) = fixture().await;
    let refused_name = "propagate-refused";

    let case = "a create carrying a value outside the set";
    let (code, message) = refusal(
        &router,
        "CreateService",
        request("CreateService", refused_name, &host, "task_definition"),
        case,
    )
    .await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        (INVALID_PARAMETER, INVALID_VALUE),
        "case {case:?}: expected the member-naming refusal, got {code} with {message:?}"
    );
    let described = ok(
        &router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [refused_name] }),
        case,
    )
    .await;
    assert!(
        list(&described, "services", case).is_empty(),
        "case {case:?}: a refused create must leave no service, got {described}"
    );

    // Every value the member's own set publishes is served where the operation takes it,
    // and the stored value reads back through `DescribeServices` — so the rows above were
    // refused for the value and not for the member being carried at all.
    for value in ["NONE", "SERVICE", "TASK_DEFINITION"] {
        let case = format!("a create propagating {value}");
        let name = format!("propagate-set-{}", value.to_ascii_lowercase());
        let created = ok(
            &router,
            "CreateService",
            request("CreateService", &name, &host, value),
            &case,
        )
        .await;
        assert_eq!(
            string(&created["service"], "propagateTags", &case),
            value,
            "case {case:?}: expected the created service to carry the value, got {created}"
        );
        let described = ok(
            &router,
            "DescribeServices",
            json!({ "cluster": CLUSTER, "services": [name.clone()] }),
            &case,
        )
        .await;
        let services = list(&described, "services", &case);
        assert_eq!(
            services.len(),
            1,
            "case {case:?}: expected the created service described, got {described}"
        );
        assert_eq!(
            string(&services[0], "propagateTags", &case),
            value,
            "case {case:?}: expected the stored value back, got {described}"
        );
    }

    // And a placement taking the two values a standalone task may propagate runs: the
    // refusals above are the value's, not the member's.
    for value in ["NONE", "TASK_DEFINITION"] {
        let case = format!("a placement propagating {value}");
        let placed = ok(
            &router,
            "RunTask",
            request("RunTask", "unused", &host, value),
            &case,
        )
        .await;
        assert_eq!(
            list(&placed, "tasks", &case).len(),
            1,
            "case {case:?}: expected the task placed, got {placed}"
        );
    }
}
