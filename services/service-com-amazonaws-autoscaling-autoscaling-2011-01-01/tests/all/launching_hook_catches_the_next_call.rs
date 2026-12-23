// SPDX-License-Identifier: CC0-1.0

//! A LAUNCHING lifecycle hook stored by the call that FOLLOWS a capacity change, which is the
//! order the service's own documentation lays the sequence out in: change the capacity, add the
//! hook, then do the custom work while the instance sits in the wait state ("Create a launch
//! template or launch configuration with a user data script that runs while an instance is in a
//! wait state due to a lifecycle hook. … If you need more time, record the lifecycle action
//! heartbeat to keep the instance in a wait state using the RecordLifecycleActionHeartbeat API
//! call. If you finish before the timeout period ends, send a callback by using the
//! CompleteLifecycleAction API call",
//! `smithy_query(query="operation",operation="PutLifecycleHook")`).
//!
//! The rules under test, each asserted over a SET of inputs rather than one recorded case:
//!
//! 1. A hook stored for the launching transition is in front of every launch of its group that
//!    has not COMPLETED — the launches the group still reports `Pending`, which is what it
//!    reports for a launch whose admission to service nothing has settled yet. So a hook stored
//!    by the call that follows a capacity change holds every instance that change launched,
//!    whichever call made the change and however many instances it placed. Nothing in the first
//!    rows drives the clock: the hold has to be reachable at the pace a client actually runs.
//! 2. A launch the group has already ADMITTED to service is one a hook stored afterwards is in
//!    front of no longer: a client that read those launches in service read the end of the
//!    group's own provisioning work, so the hook it then stores holds nothing and leaves the
//!    group's members serving. However the launches were settled, and however long ago.
//! 3. A hold ends at its own deadline with the hook's `DefaultResult` ("The action the Auto
//!    Scaling group takes when the lifecycle hook timeout elapses … Valid values: CONTINUE |
//!    ABANDON", `PutLifecycleHookType$DefaultResult`) — an abandoned launch gives the instance
//!    back and the group is short of the capacity again, a continued one comes into service —
//!    while a `RecordLifecycleActionHeartbeat` RESTARTS that window ("If you need more time,
//!    record the lifecycle action heartbeat to keep the instance in a wait state"), so the
//!    instance it names is still `Pending:Wait` past the ORIGINAL deadline, addressed by its
//!    token or by its instance id alike.
//! 4. A `CompleteLifecycleAction` carrying `CONTINUE` then admits THAT SAME instance id to
//!    `InService`.
//!
//! The hold harness itself — the group, hook and callback writers and the readers the holds are
//! asserted through — belongs to `lifecycle_hook_execution.rs`, which owns it for this crate;
//! this suite drives those helpers rather than keeping a second copy, and adds only what is its
//! own: the capacity paths a hook can arrive after, and the clock drivers rules 1 and 3 need.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;

use crate::lifecycle_hook_execution::{
    complete, create_group, fixture, held_actions, poll_states, poll_until_state_of,
    reported_states, set_capacity, state_of, ABANDON, CONTINUE, IN_SERVICE, LAUNCHING, PENDING_WAIT,
};
use crate::support::query;

/// How long a `LifecycleActionToken` is: `@length(min: 36, max: 36)` on the model's own
/// `LifecycleActionToken` shape.
const TOKEN_LENGTH: usize = 36;

/// The two ends of the range `HeartbeatTimeout` is published with, and one value inside it:
/// "The range is from 30 to 7200 seconds"
/// (`smithy_query(query="operation",operation="PutLifecycleHook")`), so a row at each published
/// bound and one in between.
const SHORTEST_HEARTBEAT: i32 = 30;
const LONGEST_HEARTBEAT: i32 = 7200;

/// How far from a deadline a row that is ABOUT that deadline stands while it makes its calls.
///
/// A row drives the stored deadlines rather than waiting for them, and then makes a call or
/// two before it reads the result: this is the room those calls have, so a loaded host takes
/// its time over them instead of crossing the deadline the row placed. Only the deadline the
/// row is testing is tight; every other wait here is the harness's own generous one.
const MARGIN: Duration = Duration::from_secs(5);

/// Store one launching hook on the group, stating its own `HeartbeatTimeout` and
/// `DefaultResult`, and assert it was stored.
///
/// A hook of its own here rather than the harness writer, because these rows are ABOUT the
/// deadline the hook states.
async fn put_launching_hook(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    hook: &str,
    default_result: &str,
    heartbeat_timeout: i32,
) {
    let timeout = heartbeat_timeout.to_string();
    let (status, body) = query(
        router,
        "PutLifecycleHook",
        &[
            ("AutoScalingGroupName", group),
            ("LifecycleHookName", hook),
            ("LifecycleTransition", LAUNCHING),
            ("DefaultResult", default_result),
            ("HeartbeatTimeout", timeout.as_str()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the hook {hook:?} must be stored, got {status} with {body:?}"
    );
}

/// Ask for `desired` capacity through `UpdateAutoScalingGroup`, which must be accepted.
async fn update_capacity(router: &MultiServiceRouter, case: &str, group: &str, desired: i32) {
    let capacity = desired.to_string();
    let (status, body) = query(
        router,
        "UpdateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", group),
            ("DesiredCapacity", capacity.as_str()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateAutoScalingGroup {desired} must be accepted, got {status} with \
         {body:?}"
    );
}

/// The deadline each hold of the group is standing on, as `instance id -> heartbeat deadline`.
///
/// Read off the store because a hold's own deadline is reported nowhere in this service's API:
/// what a client sees of it is the state the instance is in when it runs out, which is what the
/// rows below assert. One hold per instance here, since each group carries one hook.
fn hold_deadlines(
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    group: &str,
) -> BTreeMap<String, SystemTime> {
    let state = autoscaling::state::service_state(&**engine)
        .expect("the Auto Scaling store is mounted on this engine");
    let store = state.lock();
    let mut deadlines = BTreeMap::new();
    let Some(stored) = store.groups.get(group) else {
        return deadlines;
    };
    for instance in &stored.instances {
        for action in &instance.pending_lifecycle_actions {
            deadlines.insert(instance.instance_id.clone(), action.heartbeat_due);
        }
    }
    deadlines
}

/// Drive the clock the holds of `group` are standing on: move every deadline they carry `by`
/// closer, which is what the passage of that much time does to them.
///
/// The shortest `HeartbeatTimeout` the service accepts (30 seconds) outlives any wait a test may
/// make, so a row about what a hold's own deadline does drives the stored instant instead of
/// waiting for it — the way the hook suite times a hold out — and then lets the service
/// materialise what that instant made due on its own.
fn age_every_hold(engine: &std::sync::Arc<engine::InMemoryEngine>, group: &str, by: Duration) {
    let state = autoscaling::state::service_state(&**engine)
        .expect("the Auto Scaling store is mounted on this engine");
    let mut store = state.lock();
    let stored = store
        .groups
        .get_mut(group)
        .unwrap_or_else(|| panic!("the group {group:?} must be stored"));
    for instance in &mut stored.instances {
        for action in &mut instance.pending_lifecycle_actions {
            action.heartbeat_due -= by;
            action.global_due -= by;
        }
    }
}

/// Drive the clock the group's LAUNCHES stand on: move the instant each of its instances was
/// launched at `by` further into the past, which is what the passage of that much time does to
/// it.
///
/// What a row about the AGE of a launch drives: the age of a launch the group has already
/// admitted to service decides nothing about the hook stored after it (rule 2), and that is
/// what such a row asserts, so the age is driven rather than waited out.
fn age_every_launch(engine: &std::sync::Arc<engine::InMemoryEngine>, group: &str, by: Duration) {
    let state = autoscaling::state::service_state(&**engine)
        .expect("the Auto Scaling store is mounted on this engine");
    let mut store = state.lock();
    let stored = store
        .groups
        .get_mut(group)
        .unwrap_or_else(|| panic!("the group {group:?} must be stored"));
    for instance in &mut stored.instances {
        instance.launched_at -= by;
    }
}

/// WHICH call changed the capacity the hook then arrives behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CapacityAskedBy {
    /// `CreateAutoScalingGroup` carrying `DesiredCapacity`, which launches as it creates.
    TheCreate,
    /// `SetDesiredCapacity` after a group created empty.
    SetDesiredCapacity,
    /// `UpdateAutoScalingGroup` carrying `DesiredCapacity`, after a group created empty.
    UpdateTheGroup,
}

/// One row of rule 1: how the capacity was asked for and how many instances it placed.
struct CatchRow {
    case: &'static str,
    asked_by: CapacityAskedBy,
    instances: i32,
}

/// RULE 1: a launching hook stored by the call that follows a capacity change holds every
/// instance that change launched.
///
/// The rows differ along what the rule generalises over: WHICH call asked for the capacity and
/// HOW MANY instances it placed. No row touches the clock: the hold has to be reachable at the
/// pace a client actually runs, which is what the hook arriving while the launch is still in
/// flight means.
#[tokio::test]
async fn a_hook_stored_by_the_next_call_holds_the_launch_it_follows() {
    let rows: &[CatchRow] = &[
        CatchRow {
            case: "one instance, the create asked for the capacity",
            asked_by: CapacityAskedBy::TheCreate,
            instances: 1,
        },
        CatchRow {
            case: "two instances, the create asked for the capacity",
            asked_by: CapacityAskedBy::TheCreate,
            instances: 2,
        },
        CatchRow {
            case: "three instances, the create asked for the capacity",
            asked_by: CapacityAskedBy::TheCreate,
            instances: 3,
        },
        CatchRow {
            case: "two instances, SetDesiredCapacity asked for the capacity",
            asked_by: CapacityAskedBy::SetDesiredCapacity,
            instances: 2,
        },
        CatchRow {
            case: "one instance, UpdateAutoScalingGroup asked for the capacity",
            asked_by: CapacityAskedBy::UpdateTheGroup,
            instances: 1,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let (router, engine, subnet) = fixture().await;
        let group = format!("asg-next-call-{index}");
        let hook = "hold";
        let case = row.case;
        match row.asked_by {
            CapacityAskedBy::TheCreate => {
                create_group(&router, case, &group, &subnet, row.instances, &[]).await;
            }
            CapacityAskedBy::SetDesiredCapacity => {
                create_group(&router, case, &group, &subnet, 0, &[]).await;
                set_capacity(&router, case, &group, row.instances).await;
            }
            CapacityAskedBy::UpdateTheGroup => {
                create_group(&router, case, &group, &subnet, 0, &[]).await;
                update_capacity(&router, case, &group, row.instances).await;
            }
        }
        put_launching_hook(&router, case, &group, hook, CONTINUE, SHORTEST_HEARTBEAT).await;

        let wanted = usize::try_from(row.instances).expect("a small positive count");
        let held = poll_states(&router, case, &group, PENDING_WAIT, wanted).await;
        assert_eq!(
            held.len(),
            wanted,
            "case {case:?}: every instance the change launched must be held, got {held:?}"
        );
        // One hold per instance, each under the group's own hook and its own token of the
        // modelled length: the token is the only thing a client can complete the action with.
        let actions = held_actions(&engine, &group);
        assert_eq!(
            actions.len(),
            wanted,
            "case {case:?}: expected one held action per instance, got {actions:?}"
        );
        let mut tokens: Vec<String> = Vec::new();
        for (held_id, hook_name, token) in &actions {
            assert!(
                held.contains(held_id),
                "case {case:?}: the action {token:?} must be held against an instance the group \
                 reports, got {held_id:?} for {held:?}"
            );
            assert_eq!(
                hook_name, hook,
                "case {case:?}: the hold must be taken by the hook just stored, got {actions:?}"
            );
            assert_eq!(
                token.chars().count(),
                TOKEN_LENGTH,
                "case {case:?}: a minted token is {TOKEN_LENGTH} characters, got {token:?}"
            );
            tokens.push(token.clone());
        }
        tokens.sort_unstable();
        let minted = tokens.len();
        tokens.dedup();
        assert_eq!(
            tokens.len(),
            minted,
            "case {case:?}: every hold must carry its own token, got {actions:?}"
        );
    }
}

/// WHAT settled the launches of a group before its hook was stored, which is what makes them
/// launches the group has already admitted to service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettledBy {
    /// Nothing: the hook is the very next call, so the launches are still in flight.
    Nothing,
    /// One `DescribeAutoScalingGroups`, the read a client polls the group with.
    TheGroupRead,
    /// One `DescribeAutoScalingInstances`, the account-wide read of the same members.
    TheInstanceRead,
    /// A client that waited until the group REPORTED every member in service, which is the
    /// order this issue's clients work in: scale out, wait for the capacity, then store the
    /// hook for the group's next scale-out.
    AWaitForService,
}

/// One row of rule 2: what settled the launches, and how much older than now the launch is
/// made before the hook arrives.
struct WindowRow {
    case: &'static str,
    settled_by: SettledBy,
    /// How much older than NOW the launch is made before the hook is stored.
    launched: Duration,
    /// Whether the hook is still in front of those launches.
    holds: bool,
}

/// RULE 2: a launching hook is in front of the launches of its group that have not COMPLETED,
/// and of no others — a member the group has already admitted to service is never taken back
/// out of service by a hook stored afterwards.
///
/// The rows differ along what the rule generalises over: WHAT settled the launches before the
/// hook arrived (nothing, either of the two reads that report those members, and a client that
/// waited for the capacity it asked for) and how OLD the launch is by then, which decides
/// nothing by itself. The age is driven by moving the launch into the past rather than by
/// waiting for time to pass.
#[tokio::test]
async fn a_hook_is_in_front_of_the_launches_still_being_provisioned() {
    let rows: &[WindowRow] = &[
        WindowRow {
            case: "the launch the call before it made",
            settled_by: SettledBy::Nothing,
            launched: Duration::ZERO,
            holds: true,
        },
        WindowRow {
            case: "a launch nothing has read, made an hour ago",
            settled_by: SettledBy::Nothing,
            launched: Duration::from_secs(3600),
            holds: true,
        },
        WindowRow {
            case: "the launches a client has read off the group",
            settled_by: SettledBy::TheGroupRead,
            launched: Duration::ZERO,
            holds: false,
        },
        WindowRow {
            case: "the launches a client has read off the account's instances",
            settled_by: SettledBy::TheInstanceRead,
            launched: Duration::ZERO,
            holds: false,
        },
        WindowRow {
            case: "a client that waited for the capacity before storing the hook",
            settled_by: SettledBy::AWaitForService,
            launched: Duration::ZERO,
            holds: false,
        },
        WindowRow {
            case: "members that have been serving for an hour",
            settled_by: SettledBy::AWaitForService,
            launched: Duration::from_secs(3600),
            holds: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let (router, engine, subnet) = fixture().await;
        let group = format!("asg-window-{index}");
        let hook = "hold";
        let case = row.case;
        create_group(&router, case, &group, &subnet, 2, &[]).await;
        // The launch, made as old as this row is about.
        if row.launched > Duration::ZERO {
            age_every_launch(&engine, &group, row.launched);
        }
        match row.settled_by {
            SettledBy::Nothing => {}
            SettledBy::TheGroupRead => {
                reported_states(&router, case, &group).await;
            }
            SettledBy::TheInstanceRead => {
                let (status, body) =
                    query(&router, "DescribeAutoScalingInstances", &[]).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: the account's instances must be readable, got {status} with \
                     {body:?}"
                );
            }
            SettledBy::AWaitForService => {
                let serving = poll_states(&router, case, &group, IN_SERVICE, 2).await;
                assert_eq!(
                    serving.len(),
                    2,
                    "case {case:?}: the capacity the create asked for must come into service, got \
                     {serving:?}"
                );
            }
        }
        put_launching_hook(&router, case, &group, hook, CONTINUE, SHORTEST_HEARTBEAT).await;

        if row.holds {
            let held = poll_states(&router, case, &group, PENDING_WAIT, 2).await;
            assert_eq!(
                held.len(),
                2,
                "case {case:?}: a hook stored while the launch is in flight holds it, got \
                 {held:?}"
            );
        } else {
            // Nothing held, and nothing moved: the members the group had brought into service
            // are still in service, and no action exists for a callback to address.
            let states = reported_states(&router, case, &group).await;
            assert_eq!(
                states,
                vec![IN_SERVICE.to_string(), IN_SERVICE.to_string()],
                "case {case:?}: a hook stored once the launches are in service leaves the \
                 group's members serving, got {states:?}"
            );
            let actions = held_actions(&engine, &group);
            assert!(
                actions.is_empty(),
                "case {case:?}: a hook stored once the launches are in service holds no action, \
                 got {actions:?}"
            );
        }
    }
}

/// How the heartbeat addresses the action it extends: either half of the address the model
/// publishes ("Specify either the token or the instance ID",
/// `smithy_query(query="operation",operation="RecordLifecycleActionHeartbeat")`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AddressedBy {
    /// `LifecycleActionToken`, the action's own minted token.
    Token,
    /// `InstanceId`, the instance the action is holding.
    Instance,
}

/// One row of rules 3 and 4: the window the hook states, what it defaults to when nobody calls
/// back, and how the heartbeat addresses the action it extends.
struct HeartbeatRow {
    case: &'static str,
    heartbeat_timeout: i32,
    default_result: &'static str,
    addressed_by: AddressedBy,
}

/// RULES 3 and 4: a heartbeat restarts the hold's window, so the instance it names is still
/// `Pending:Wait` past the ORIGINAL deadline, while the sibling nobody heartbeated resolves at
/// that deadline to the hook's own `DefaultResult`; a `CONTINUE` callback then admits the
/// heartbeated instance.
///
/// The rows differ along what the rules generalise over: the `HeartbeatTimeout` the hook states
/// (both published bounds of the range and a value inside it), the `DefaultResult` the hold
/// resolves to when the window runs out (`ABANDON`, which gives the instance back, and
/// `CONTINUE`, which brings it into service), and which half of the published address the
/// heartbeat names the action by.
#[tokio::test]
async fn a_heartbeat_restarts_the_window_the_hook_states() {
    let rows: &[HeartbeatRow] = &[
        HeartbeatRow {
            case: "the shortest heartbeat the range publishes, abandoned by default",
            heartbeat_timeout: SHORTEST_HEARTBEAT,
            default_result: ABANDON,
            addressed_by: AddressedBy::Instance,
        },
        HeartbeatRow {
            case: "a window inside the range, abandoned by default, addressed by its token",
            heartbeat_timeout: 300,
            default_result: ABANDON,
            addressed_by: AddressedBy::Token,
        },
        HeartbeatRow {
            case: "the longest heartbeat the range publishes, continued by default",
            heartbeat_timeout: LONGEST_HEARTBEAT,
            default_result: CONTINUE,
            addressed_by: AddressedBy::Instance,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let (router, engine, subnet) = fixture().await;
        let group = format!("asg-heartbeat-{index}");
        let hook = "hold";
        let case = row.case;
        // Two instances launched by the create, and the hook stored by the very next call: one
        // of them is heartbeated and the other is the control the deadline resolves.
        create_group(&router, case, &group, &subnet, 2, &[]).await;
        put_launching_hook(
            &router,
            case,
            &group,
            hook,
            row.default_result,
            row.heartbeat_timeout,
        )
        .await;
        let held = poll_states(&router, case, &group, PENDING_WAIT, 2).await;
        let heartbeated = held
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: two held instances must be reported"));
        let control = held
            .get(1)
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: two held instances must be reported"));
        let token = held_actions(&engine, &group)
            .into_iter()
            .find(|(instance_id, _, _)| *instance_id == heartbeated)
            .map(|(_, _, token)| token)
            .unwrap_or_else(|| panic!("case {case:?}: the hold must carry a token"));

        // Drive the clock to five seconds before the window the hook stated runs out: both
        // holds are standing on the same original deadline, with room for a loaded host to
        // take its time over the calls below.
        let window = Duration::from_secs(u64::try_from(row.heartbeat_timeout).expect("a window"));
        age_every_hold(&engine, &group, window - MARGIN);

        let address: (&str, &str) = match row.addressed_by {
            AddressedBy::Token => ("LifecycleActionToken", token.as_str()),
            AddressedBy::Instance => ("InstanceId", heartbeated.as_str()),
        };
        let (status, body) = query(
            &router,
            "RecordLifecycleActionHeartbeat",
            &[
                ("AutoScalingGroupName", group.as_str()),
                ("LifecycleHookName", hook),
                address,
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the heartbeat must be accepted, got {status} with {body:?}"
        );
        // The heartbeat bought another whole window and released nothing: the instance it named
        // is standing on a later deadline than the control, which is still on the original one.
        let deadlines = hold_deadlines(&engine, &group);
        let extended = deadlines
            .get(&heartbeated)
            .copied()
            .unwrap_or_else(|| panic!("case {case:?}: the heartbeated hold must still be held"));
        let original = deadlines
            .get(&control)
            .copied()
            .unwrap_or_else(|| panic!("case {case:?}: the control hold must still be held"));
        assert!(
            extended > original,
            "case {case:?}: the heartbeat must restart the window, so {heartbeated} stands on a \
             later deadline than the control {control}, got {extended:?} against {original:?}"
        );
        let waiting = state_of(&router, case, &group, &heartbeated).await;
        assert_eq!(
            waiting.as_deref(),
            Some(PENDING_WAIT),
            "case {case:?}: a heartbeat keeps {heartbeated} waiting, got {waiting:?}"
        );

        // Now past the original deadline: the control's window has run out and the heartbeated
        // instance's — restarted by the heartbeat — has not.
        age_every_hold(&engine, &group, MARGIN * 2);
        if row.default_result == ABANDON {
            // An abandoned launch never came into service: the instance is given back and the
            // group no longer holds it.
            poll_until_state_of(&router, case, &group, &control, None).await;
        } else {
            // A continued one carries on into service.
            poll_until_state_of(&router, case, &group, &control, Some(IN_SERVICE)).await;
        }
        let past_the_deadline = state_of(&router, case, &group, &heartbeated).await;
        assert_eq!(
            past_the_deadline.as_deref(),
            Some(PENDING_WAIT),
            "case {case:?}: the heartbeated instance {heartbeated} must still be waiting past the \
             original deadline, got {past_the_deadline:?}"
        );

        // RULE 4: the callback admits THAT instance, under the id it was held by.
        complete(
            &router,
            case,
            &group,
            hook,
            &[
                ("InstanceId", heartbeated.as_str()),
                ("LifecycleActionResult", CONTINUE),
            ],
        )
        .await;
        poll_until_state_of(&router, case, &group, &heartbeated, Some(IN_SERVICE)).await;
    }
}
