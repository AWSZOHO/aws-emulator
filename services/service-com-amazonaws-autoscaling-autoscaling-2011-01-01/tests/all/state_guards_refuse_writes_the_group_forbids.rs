// SPDX-License-Identifier: CC0-1.0

//! The writes a group's own recorded state FORBIDS, over the awsQuery wire.
//!
//! RULE under test, over the four operations that have such a state to consult rather than
//! over one recorded request: **a write whose effect the state the service has already
//! recorded for the group rules out is REFUSED, with the error class the model binds to that
//! operation (or, where the model binds none for the state, the service-common
//! `ValidationError`) and Amazon EC2 Auto Scaling's own sentence for it, and the refusal is
//! INERT — nothing of the group, its warm pool, its capacity, its instances or its activity
//! log moves, and the same call is served once the state that forbade it has passed.** The
//! four states, each read from where this service already keeps it:
//!
//! 1. a warm pool a delete is taking down (reported under the one `Status` the model's
//!    `WarmPoolStatus` enum publishes) takes no `PutWarmPool`;
//! 2. a group whose delete is in progress (reported under the `AutoScalingGroup$Status` the
//!    model carries for exactly that) takes no `SuspendProcesses`;
//! 3. a group inside the cooldown that followed its last scaling activity takes no
//!    `SetDesiredCapacity` that asks for the cooldown to be honoured;
//! 4. an instance a launch lifecycle hook is holding mid-launch — owned by the launch activity
//!    that is still running — takes no `TerminateInstanceInAutoScalingGroup`.
//!
//! Why it matters: each of these is a call a client makes while another actor (or its own
//! earlier call) is mid-way through changing the same resource, and the refusal is the only
//! signal it gets. A success instead tells the client its write took effect: the warm-pool
//! configuration it thinks it stored vanishes with the pool being torn down, the group it
//! records as reconfigured is already gone, the cooldown it asked to be honoured protects
//! nothing — so it can flap the group far faster than the cooldown permits — and the instance
//! it believes it terminated is still coming into service under a second activity racing the
//! first.
//!
//! Each table spans what the rule generalises over: the sizes and states the warm pool carries
//! into its delete and WHICH put is then refused (the identical one, and one changing every
//! member it can); which processes a suspension names (one, several, and the member left out,
//! which names them all); which direction the refused capacity change goes in (out, in, and
//! the capacity the group already holds) crossed with whether the caller asked for the
//! cooldown to be honoured at all; and how a termination names its instance (the single-id
//! form and the list form) crossed with whether it asks for the capacity to be decremented.
//!
//! Nothing here waits for a span: every state the clock owes is looked for AGAIN until it
//! holds, with a generous deadline.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;

use crate::support::{
    borrowed, create_launch_template, emulator, list_members, p, query, seed_subnets, tag_value,
    tag_values, xml_unescape,
};

/// How long a condition the clock owes is looked for before it is called a failure. A
/// BACKSTOP, not a wait: every loop below looks again until the condition holds.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long one look waits before looking again.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The launch template the groups of this suite launch from.
const TEMPLATE: &str = "lt-state-guards";

/// The wire error codes the refusals here travel under. Written out rather than taken from the
/// crate, so a wrong constant in the implementation cannot make a row pass: `ValidationError`
/// is the service-common code, and `ScalingActivityInProgress` is the `awsQueryError` code of
/// the `ScalingActivityInProgressFault` the model binds to `SetDesiredCapacity` and
/// `TerminateInstanceInAutoScalingGroup`
/// (`smithy_query(query="operation",operation="SetDesiredCapacity,TerminateInstanceInAutoScalingGroup")`).
const VALIDATION_ERROR: &str = "ValidationError";
const SCALING_ACTIVITY_IN_PROGRESS: &str = "ScalingActivityInProgress";

/// The `WarmPoolConfiguration$Status` of a pool marked for deletion, the one value the model's
/// own `WarmPoolStatus` enum publishes
/// (`smithy_query(query="shape",shape="WarmPoolStatus")`).
const PENDING_DELETE: &str = "PendingDelete";

/// The `AutoScalingGroup$Status` of a group whose delete is in progress.
const DELETE_IN_PROGRESS: &str = "Delete in progress";

/// The sentences Amazon EC2 Auto Scaling states for the four refusals, written out here rather
/// than imported for the same reason the codes above are.
const POOL_DELETING_SENTENCE: &str = "You cannot update a warm pool while it is deleting.";
const PENDING_DELETE_SENTENCE: &str =
    "Processes may not be suspended while the AutoScaling group is pending delete";
/// The cooldown's own sentence: the slot the blocking activity's id fills is EMPTY here,
/// because a cooldown follows the activity that started it rather than being one — hence the
/// doubled space.
const COOLDOWN_SENTENCE: &str = "Scaling activity  is in progress and blocks this action";

/// And the sentence naming the activity that is still running the instance's launch.
fn activity_in_progress_sentence(activity_id: &str) -> String {
    format!("Activity {activity_id} is in progress.")
}

/// The `(code, message)` of a refused answer, with the message unescaped.
fn refusal_of(body: &str) -> (String, String) {
    (
        tag_value(body, "Code"),
        xml_unescape(&tag_value(body, "Message")),
    )
}

/// Create one group that launches from the suite's template into `subnet`.
async fn create_group(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    subnet: &str,
    bounds: (i32, i32, i32),
    extra: &[(String, String)],
) {
    let (min_size, max_size, desired) = bounds;
    let mut params = vec![
        p("AutoScalingGroupName", group),
        p("LaunchTemplate.LaunchTemplateName", TEMPLATE),
        p("MinSize", min_size.to_string()),
        p("MaxSize", max_size.to_string()),
        p("DesiredCapacity", desired.to_string()),
        p("VPCZoneIdentifier", subnet),
    ];
    params.extend_from_slice(extra);
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the group {group:?} must be created, got {status} with {body}"
    );
}

/// What `DescribeAutoScalingGroups` answers for one group.
async fn described(router: &MultiServiceRouter, case: &str, group: &str) -> String {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the group {group:?} must be readable, got {status} with {body}"
    );
    body
}

/// The `WarmPoolConfiguration` the service reports for one group (empty where it reports no
/// pool) and the instance ids beside it.
async fn described_pool(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
) -> (String, Vec<String>) {
    let (status, body) = query(
        router,
        "DescribeWarmPool",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeWarmPool({group}) must answer, got {status} with {body}"
    );
    (
        tag_value(&body, "WarmPoolConfiguration"),
        tag_values(&body, "InstanceId"),
    )
}

/// One `PutWarmPool` with the members given.
async fn put_warm_pool(
    router: &MultiServiceRouter,
    group: &str,
    min_size: i32,
    pool_state: &str,
) -> (u16, String) {
    let params = vec![
        p("AutoScalingGroupName", group),
        p("MinSize", min_size.to_string()),
        p("MaxGroupPreparedCapacity", min_size.to_string()),
        p("PoolState", pool_state),
    ];
    query(router, "PutWarmPool", &borrowed(&params)).await
}

/// One row of the warm-pool table: what the pool carries into its delete.
struct PoolRow {
    case: &'static str,
    group: &'static str,
    /// How many instances the pool maintains, which is also its `MinSize`.
    size: i32,
    pool_state: &'static str,
    /// The state the refused put asks for, which differs from the stored one.
    other_state: &'static str,
}

/// RULE 1: a warm pool a forced delete is taking down is reported marked for deletion, takes no
/// put while it is, and the identical put is served — creating a fresh pool — once the delete
/// has finished.
#[tokio::test]
async fn a_put_is_refused_while_the_groups_warm_pool_is_deleting() {
    // The rows differ in what the pool carries into the delete: how many instances it
    // maintains, and which of the published pool states it settles them in.
    let rows = [
        PoolRow {
            case: "a pool of one, stopped",
            group: "asg-pool-deleting-1",
            size: 1,
            pool_state: "Stopped",
            other_state: "Running",
        },
        PoolRow {
            case: "a pool of two, running",
            group: "asg-pool-deleting-2",
            size: 2,
            pool_state: "Running",
            other_state: "Hibernated",
        },
    ];

    let (router, engine) = emulator();
    let subnet = seed_subnets(&engine, 1)
        .first()
        .expect("one seeded subnet")
        .id
        .clone();
    create_launch_template(&router, TEMPLATE).await;

    for row in &rows {
        let case = row.case;
        create_group(
            &router,
            case,
            row.group,
            &subnet,
            (0, row.size, 0),
            &Vec::new(),
        )
        .await;
        let (status, body) = put_warm_pool(&router, row.group, row.size, row.pool_state).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the put must be served, got {status} with {body}"
        );

        // The pool prepares what it maintains on the clock, so the delete below is one that
        // has instances to take down.
        let wanted = usize::try_from(row.size).expect("a non-negative pool size");
        let deadline = Instant::now() + DEADLINE;
        loop {
            let (_, instances) = described_pool(&router, case, row.group).await;
            if instances.len() == wanted {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the pool must warm {wanted} instance(s), it holds {instances:?}"
            );
            tokio::time::sleep(LOOK_AGAIN).await;
        }

        let (status, body) = query(
            &router,
            "DeleteWarmPool",
            &[
                ("AutoScalingGroupName", row.group),
                ("ForceDelete", "true"),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the forced delete must be served, got {status} with {body}"
        );

        // The pool is being taken down: it is reported under the status the model publishes for
        // exactly that, keeping the sizes and the state it was configured with.
        let (configuration, _) = described_pool(&router, case, row.group).await;
        assert_eq!(
            (
                tag_value(&configuration, "Status"),
                tag_value(&configuration, "MinSize"),
                tag_value(&configuration, "PoolState")
            ),
            (
                PENDING_DELETE.to_string(),
                row.size.to_string(),
                row.pool_state.to_string()
            ),
            "case {case:?}: expected the pool to be reported {PENDING_DELETE}, got \
             {configuration:?}"
        );

        // Neither the identical put nor one changing every member it can is taken, and the
        // sentence is the same fixed text for both: nothing of either request is in it.
        for (spelling, min_size, pool_state) in [
            ("the identical put", row.size, row.pool_state),
            ("a put changing every member it can", 0, row.other_state),
        ] {
            let case = format!("{case}, refusing {spelling}");
            let (status, body) = put_warm_pool(&router, row.group, min_size, pool_state).await;
            assert_eq!(
                status, 400,
                "case {case:?}: the put must be refused, got {status} with {body}"
            );
            let (code, message) = refusal_of(&body);
            assert_eq!(
                (code.as_str(), message.as_str()),
                (VALIDATION_ERROR, POOL_DELETING_SENTENCE),
                "case {case:?}: unexpected refusal, got {body}"
            );
            assert!(
                !message.contains(row.group)
                    && !message.contains(pool_state)
                    && !message.contains(&min_size.to_string()),
                "case {case:?}: the sentence must carry no part of the request, got {message:?}"
            );
            // ...and the refusal moved nothing: the pool is the one the delete marked.
            let (configuration, _) = described_pool(&router, &case, row.group).await;
            assert_eq!(
                (
                    tag_value(&configuration, "Status"),
                    tag_value(&configuration, "MinSize"),
                    tag_value(&configuration, "PoolState")
                ),
                (
                    PENDING_DELETE.to_string(),
                    row.size.to_string(),
                    row.pool_state.to_string()
                ),
                "case {case:?}: a refused put must leave the deleting pool alone, got \
                 {configuration:?}"
            );
        }

        // Once the delete has finished the group holds no pool at all...
        let deadline = Instant::now() + DEADLINE;
        loop {
            let (configuration, instances) = described_pool(&router, case, row.group).await;
            if configuration.is_empty() && instances.is_empty() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the deleted pool must go away, it reports {configuration:?} with \
                 {instances:?}"
            );
            tokio::time::sleep(LOOK_AGAIN).await;
        }

        // ...and the identical put is served, creating a FRESH pool: it carries the members the
        // request named and no deletion status at all.
        let (status, body) = put_warm_pool(&router, row.group, row.size, row.pool_state).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the put must be served once the delete has finished, got {status} \
             with {body}"
        );
        let (configuration, _) = described_pool(&router, case, row.group).await;
        assert_eq!(
            (
                tag_value(&configuration, "MinSize"),
                tag_value(&configuration, "PoolState"),
                tag_value(&configuration, "Status")
            ),
            (
                row.size.to_string(),
                row.pool_state.to_string(),
                String::new()
            ),
            "case {case:?}: expected a fresh pool, got {configuration:?}"
        );
    }
}

/// RULE 2: a group whose delete is in progress takes no suspension, whichever processes the
/// request names, and keeps exactly the suspensions it carried into its delete.
#[tokio::test]
async fn suspending_a_process_is_refused_while_the_group_is_pending_delete() {
    // The rows differ in which processes the request names: one, several, and the member left
    // out altogether — which "specifies all processes"
    // (`smithy_query(query="doc",shape="ScalingProcessQuery",member="ScalingProcesses")`).
    let rows: &[(&str, &str, &[&str])] = &[
        (
            "one process",
            "asg-pending-delete-one",
            &["AlarmNotification"],
        ),
        (
            "several processes",
            "asg-pending-delete-several",
            &["Launch", "Terminate"],
        ),
        ("every process", "asg-pending-delete-all", &[]),
    ];

    let (router, engine) = emulator();
    let subnet = seed_subnets(&engine, 1)
        .first()
        .expect("one seeded subnet")
        .id
        .clone();
    create_launch_template(&router, TEMPLATE).await;

    for (case, group, processes) in rows {
        // A group holding a member, so its forced delete has something to wait for and the
        // group goes on being reported while that member ends.
        create_group(&router, case, group, &subnet, (0, 1, 1), &Vec::new()).await;
        let deadline = Instant::now() + DEADLINE;
        loop {
            let body = described(&router, case, group).await;
            if tag_values(&body, "LifecycleState") == vec!["InService".to_string()] {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the group must hold a member in service, got {body}"
            );
            tokio::time::sleep(LOOK_AGAIN).await;
        }

        // The one suspension the group carries INTO its delete, which is what must survive the
        // refusal below.
        let (status, body) = query(
            &router,
            "SuspendProcesses",
            &[
                ("AutoScalingGroupName", group),
                ("ScalingProcesses.member.1", "AZRebalance"),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first suspension must be served, got {status} with {body}"
        );

        let (status, body) = query(
            &router,
            "DeleteAutoScalingGroup",
            &[("AutoScalingGroupName", group), ("ForceDelete", "true")],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the forced delete must be served, got {status} with {body}"
        );
        let body = described(&router, case, group).await;
        assert_eq!(
            tag_value(&body, "Status"),
            DELETE_IN_PROGRESS,
            "case {case:?}: expected the group to report {DELETE_IN_PROGRESS:?}, got {body}"
        );

        let mut params = vec![p("AutoScalingGroupName", *group)];
        for (index, process) in processes.iter().enumerate() {
            params.push(p(&format!("ScalingProcesses.member.{}", index + 1), *process));
        }
        let (status, body) = query(&router, "SuspendProcesses", &borrowed(&params)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the suspension must be refused, got {status} with {body}"
        );
        let (code, message) = refusal_of(&body);
        assert_eq!(
            (code.as_str(), message.as_str()),
            (VALIDATION_ERROR, PENDING_DELETE_SENTENCE),
            "case {case:?}: unexpected refusal, got {body}"
        );
        assert!(
            !message.contains(group) && !processes.iter().any(|process| message.contains(process)),
            "case {case:?}: the sentence must carry no part of the request, got {message:?}"
        );

        // The refusal is INERT: the group holds exactly the process it held before its delete.
        let body = described(&router, case, group).await;
        assert_eq!(
            tag_values(&body, "ProcessName"),
            vec!["AZRebalance".to_string()],
            "case {case:?}: a refused suspension must suspend nothing, got {body}"
        );
    }
}

/// One row of the cooldown table.
struct CooldownRow {
    case: &'static str,
    group: &'static str,
    /// The capacity the row's change asks for, against the 1 the group holds.
    requested: i32,
    honor_cooldown: bool,
    /// Whether the service serves it.
    served: bool,
}

/// RULE 3: a capacity change that asks for the group's running cooldown to be honoured is
/// refused and moves nothing — not the capacity, and not the activity log — while the same
/// change that does not ask for it is served.
#[tokio::test]
async fn a_capacity_change_honouring_a_running_cooldown_is_refused() {
    // The rows differ in which direction the change goes and whether it asks for the cooldown
    // to be honoured at all: the member decides the answer, not the direction.
    let rows = [
        CooldownRow {
            case: "a scale-out honouring the cooldown",
            group: "asg-cooldown-out",
            requested: 3,
            honor_cooldown: true,
            served: false,
        },
        CooldownRow {
            case: "a scale-in honouring the cooldown",
            group: "asg-cooldown-in",
            requested: 0,
            honor_cooldown: true,
            served: false,
        },
        CooldownRow {
            case: "the capacity the group already holds, honouring the cooldown",
            group: "asg-cooldown-restated",
            requested: 1,
            honor_cooldown: true,
            served: false,
        },
        CooldownRow {
            case: "a scale-out not honouring the cooldown",
            group: "asg-cooldown-out-unhonoured",
            requested: 3,
            honor_cooldown: false,
            served: true,
        },
        CooldownRow {
            case: "a scale-in not honouring the cooldown",
            group: "asg-cooldown-in-unhonoured",
            requested: 0,
            honor_cooldown: false,
            served: true,
        },
    ];

    let (router, engine) = emulator();
    let subnet = seed_subnets(&engine, 1)
        .first()
        .expect("one seeded subnet")
        .id
        .clone();
    create_launch_template(&router, TEMPLATE).await;

    for row in &rows {
        let case = row.case;
        // A cooldown long enough that it is certainly still running when the row's change is
        // made, whatever the host is doing: what the row is about is the member, not the span.
        create_group(
            &router,
            case,
            row.group,
            &subnet,
            (0, 3, 0),
            &[p("DefaultCooldown", "100000")],
        )
        .await;
        // `Launch` and `Terminate` suspended, so the capacities these rows move through
        // provision nothing: what is under test is the cooldown, not the instances.
        let (status, body) = query(
            &router,
            "SuspendProcesses",
            &[
                ("AutoScalingGroupName", row.group),
                ("ScalingProcesses.member.1", "Launch"),
                ("ScalingProcesses.member.2", "Terminate"),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the suspension must be served, got {status} with {body}"
        );
        // The change that MOVES the capacity, which is what starts the group's cooldown.
        let (status, body) = query(
            &router,
            "SetDesiredCapacity",
            &[("AutoScalingGroupName", row.group), ("DesiredCapacity", "1")],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first capacity change must be served, got {status} with {body}"
        );
        let activities_before = reported_activities(&router, case, row.group).await;

        let mut params = vec![
            p("AutoScalingGroupName", row.group),
            p("DesiredCapacity", row.requested.to_string()),
        ];
        if row.honor_cooldown {
            params.push(p("HonorCooldown", "true"));
        }
        let (status, body) = query(&router, "SetDesiredCapacity", &borrowed(&params)).await;

        if row.served {
            assert_eq!(
                status, 200,
                "case {case:?}: the change must be served, got {status} with {body}"
            );
            let reported = described(&router, case, row.group).await;
            assert_eq!(
                tag_value(&reported, "DesiredCapacity"),
                row.requested.to_string(),
                "case {case:?}: the served change must be applied, got {reported}"
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {case:?}: the change must be refused, got {status} with {body}"
        );
        let (code, message) = refusal_of(&body);
        assert_eq!(
            (code.as_str(), message.as_str()),
            (SCALING_ACTIVITY_IN_PROGRESS, COOLDOWN_SENTENCE),
            "case {case:?}: unexpected refusal, got {body}"
        );
        assert!(
            !message.contains(row.group) && !message.contains(&row.requested.to_string()),
            "case {case:?}: the sentence must carry no part of the request, got {message:?}"
        );
        // The refusal is INERT: the capacity is the one the group held, and the refused call
        // recorded no activity of its own.
        let reported = described(&router, case, row.group).await;
        assert_eq!(
            tag_value(&reported, "DesiredCapacity"),
            "1",
            "case {case:?}: a refused change must leave the capacity where it was, got \
             {reported}"
        );
        let activities_after = reported_activities(&router, case, row.group).await;
        assert_eq!(
            activities_after, activities_before,
            "case {case:?}: a refused change must record no scaling activity"
        );
    }
}

/// The `ActivityId` of every activity the group reports, newest first as the read orders them.
async fn reported_activities(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
) -> Vec<String> {
    let (status, body) = query(
        router,
        "DescribeScalingActivities",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeScalingActivities({group}) must answer, got {status} with {body}"
    );
    tag_values(&body, "ActivityId")
}

/// The id of the activity the group is still running for `instance_id`: the one naming that
/// instance whose `StatusCode` is none of the terminal ones the model's own
/// `ScalingActivityStatusCode` enum ends an activity in
/// (`smithy_query(query="shape",shape="ScalingActivityStatusCode")`).
async fn unfinished_activity_of(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    instance_id: &str,
) -> String {
    let (status, body) = query(
        router,
        "DescribeScalingActivities",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeScalingActivities({group}) must answer, got {status} with {body}"
    );
    let finished = ["Successful", "Failed", "Cancelled"];
    let found = list_members(&body, "Activities")
        .into_iter()
        .find(|member| {
            tag_value(member, "Description").contains(instance_id)
                && !finished.contains(&tag_value(member, "StatusCode").as_str())
        })
        .map(|member| tag_value(member, "ActivityId"));
    found.unwrap_or_else(|| {
        panic!("case {case:?}: the group must report an unfinished activity for {instance_id}: {body}")
    })
}

/// RULE 4: an instance a launch lifecycle hook is holding mid-launch cannot be terminated — the
/// refusal names the activity this service itself recorded for that launch — and the same
/// termination is served once the callback has released it.
#[tokio::test]
async fn terminating_an_instance_held_mid_launch_is_refused() {
    // The rows differ in how the request names its instance and whether it asks for the
    // capacity to be decremented: neither changes the answer.
    let rows: &[(&str, &str, bool, bool)] = &[
        (
            "the single-id form, decrementing the capacity",
            "asg-held-terminate-single",
            false,
            true,
        ),
        (
            "the list form, leaving the capacity alone",
            "asg-held-terminate-list",
            true,
            false,
        ),
    ];

    let (router, engine) = emulator();
    let subnet = seed_subnets(&engine, 1)
        .first()
        .expect("one seeded subnet")
        .id
        .clone();
    create_launch_template(&router, TEMPLATE).await;

    for (case, group, as_list, decrement) in rows {
        create_group(&router, case, group, &subnet, (0, 1, 0), &Vec::new()).await;
        let (status, body) = query(
            &router,
            "PutLifecycleHook",
            &[
                ("AutoScalingGroupName", group),
                ("LifecycleHookName", "hold-the-launch"),
                (
                    "LifecycleTransition",
                    "autoscaling:EC2_INSTANCE_LAUNCHING",
                ),
                ("DefaultResult", "CONTINUE"),
                ("HeartbeatTimeout", "300"),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the hook must be stored, got {status} with {body}"
        );
        let (status, body) = query(
            &router,
            "SetDesiredCapacity",
            &[("AutoScalingGroupName", group), ("DesiredCapacity", "1")],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the capacity change must be served, got {status} with {body}"
        );

        // The hook holds the instance mid-launch, which is the state the rule is about.
        let deadline = Instant::now() + DEADLINE;
        let instance_id = loop {
            let body = described(&router, case, group).await;
            let states = tag_values(&body, "LifecycleState");
            if states == vec!["Pending:Wait".to_string()] {
                break tag_values(&body, "InstanceId")
                    .first()
                    .cloned()
                    .expect("the held instance");
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the hook must hold the instance at Pending:Wait, got {body}"
            );
            tokio::time::sleep(LOOK_AGAIN).await;
        };
        let holding = unfinished_activity_of(&router, case, group, &instance_id).await;
        let activities_before = reported_activities(&router, case, group).await;

        let mut params = vec![p("ShouldDecrementDesiredCapacity", decrement.to_string())];
        if *as_list {
            params.push(p("AutoScalingGroupName", *group));
            params.push(p("InstanceIds.member.1", instance_id.clone()));
        } else {
            params.push(p("InstanceId", instance_id.clone()));
        }
        let (status, body) = query(
            &router,
            "TerminateInstanceInAutoScalingGroup",
            &borrowed(&params),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the termination must be refused, got {status} with {body}"
        );
        let (code, message) = refusal_of(&body);
        assert_eq!(
            (code, message),
            (
                SCALING_ACTIVITY_IN_PROGRESS.to_string(),
                activity_in_progress_sentence(&holding)
            ),
            "case {case:?}: unexpected refusal, got {body}"
        );

        // The refusal is INERT: the instance is still held mid-launch, the capacity is
        // untouched, and no activity was recorded for the termination that did not happen.
        let reported = described(&router, case, group).await;
        assert_eq!(
            (
                tag_values(&reported, "LifecycleState"),
                tag_value(&reported, "DesiredCapacity")
            ),
            (vec!["Pending:Wait".to_string()], "1".to_string()),
            "case {case:?}: a refused termination must move nothing, got {reported}"
        );
        assert_eq!(
            reported_activities(&router, case, group).await,
            activities_before,
            "case {case:?}: a refused termination must record no scaling activity"
        );

        // Released by the callback, the instance comes into service and the identical
        // termination is served — under a NEW activity of its own.
        let token = held_token(&engine, group, &instance_id);
        let (status, body) = query(
            &router,
            "CompleteLifecycleAction",
            &[
                ("AutoScalingGroupName", group),
                ("LifecycleHookName", "hold-the-launch"),
                ("LifecycleActionToken", token.as_str()),
                ("LifecycleActionResult", "CONTINUE"),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the callback must be served, got {status} with {body}"
        );
        let deadline = Instant::now() + DEADLINE;
        loop {
            let body = described(&router, case, group).await;
            if tag_values(&body, "LifecycleState") == vec!["InService".to_string()] {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the released instance must come into service, got {body}"
            );
            tokio::time::sleep(LOOK_AGAIN).await;
        }
        let (status, body) = query(
            &router,
            "TerminateInstanceInAutoScalingGroup",
            &borrowed(&params),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the termination must be served once the launch is over, got \
             {status} with {body}"
        );
        let answered = tag_value(&body, "ActivityId");
        assert!(
            !answered.is_empty() && answered != holding,
            "case {case:?}: the served termination must answer a NEW activity, got \
             {answered:?} against the launch's {holding:?}"
        );
    }
}

/// The `LifecycleActionToken` the store holds for `instance_id` of `group`.
///
/// Read off the store because the token is published to the account's event bus and nowhere in
/// this service's own API: it is taken from where the handler wrote it and passed back over the
/// wire, which is the only way a callback can address the action at all.
fn held_token(
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    group: &str,
    instance_id: &str,
) -> String {
    let state = autoscaling::state::service_state(&**engine)
        .expect("the Auto Scaling store is mounted on this engine");
    let store = state.lock();
    store
        .groups
        .get(group)
        .and_then(|stored| {
            stored
                .instances
                .iter()
                .find(|instance| instance.instance_id == instance_id)
        })
        .and_then(|instance| instance.pending_lifecycle_actions.first())
        .map(|action| action.token.clone())
        .unwrap_or_else(|| panic!("the instance {instance_id} of {group} must hold an action"))
}
