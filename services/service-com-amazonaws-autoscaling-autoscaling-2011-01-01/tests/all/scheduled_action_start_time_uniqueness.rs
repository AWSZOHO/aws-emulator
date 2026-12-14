// SPDX-License-Identifier: CC0-1.0

//! The instant a scheduled scaling action starts at is unique within its Auto Scaling group,
//! over the awsQuery wire.
//!
//! The RULE under test: **no two scheduled actions of ONE Auto Scaling group may be scheduled
//! to start at the same instant** — so a write that would leave a SECOND action starting at an
//! instant another action of that group already starts at is refused, and nothing is stored:
//!
//! * `PutScheduledUpdateGroupAction` answers the conflict as its own modelled
//!   `AlreadyExistsFault` — HTTP 400, `Type` `Sender`, wire code `AlreadyExists`
//!   (`smithy_query(query="shape",shape="AlreadyExistsFault")`: `awsQueryError` code
//!   `AlreadyExists`, `httpError` 400) — carrying the one fixed sentence for it;
//! * `BatchPutScheduledUpdateGroupAction` reports it for the ENTRY that could not be stored,
//!   under that entry's own `ScheduledActionName` and the code this service answers a defect
//!   of what a request carries under, and still stores the entries beside it — and because one
//!   call states its actions as a SET, two of its entries competing for one instant are BOTH
//!   reported, whichever order the call states them in.
//!
//! The instant compared is the one the action is STORED with, which is the instant the request
//! states or, for a purely recurring action, the next occurrence of its recurrence
//! (`PutScheduledUpdateGroupActionType$StartTime`, `$Recurrence`) — and an action's own
//! instant is no conflict with itself, because a put naming a held action updates it.
//!
//! The tables span what the rule generalises over: which member states the instant (`StartTime`
//! and the legacy `Time`, "this property is no longer used",
//! `PutScheduledUpdateGroupActionType$Time`), whether a sub-second fraction is written after it
//! (dropped on write, so it names the same second), whether a recurrence is stated beside it,
//! which of the group's sizes the action sets, which operation writes it, and which group holds
//! the instant. Every expected sentence is written out here rather than taken from the crate,
//! and every assertion names its case and the value actually reported.

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    borrowed, list_members, new_engine, p, query, router_with, tag_value, xml_unescape,
};

/// The launch source every group in this suite is created from — a launch TEMPLATE, because no
/// account can create a launch configuration.
const LAUNCH_SOURCE: (&str, &str) = ("LaunchTemplate.LaunchTemplateName", "lt-1");

/// Where every group here places the instances it would launch.
const ZONE: (&str, &str) = ("AvailabilityZones.member.1", "us-west-2a");

/// The name of the action that holds the instant every conflicting write here asks for.
const HOLDER: &str = "holder";

/// The instant that action is scheduled at: far enough ahead that no case depends on when it
/// would run.
const HELD_START_TIME: &str = "2031-06-01T00:00:00Z";

/// The wire error code a single put answers the conflict with: the `awsQueryError` code of the
/// `AlreadyExistsFault` both writers of a scheduled action model.
const ALREADY_EXISTS: &str = "AlreadyExists";

/// The error `Type` such a refusal carries: the fault is the caller's.
const SENDER: &str = "Sender";

/// The wire error code a per-entry report carries for the same conflict: the code this service
/// answers a defect of what a request carries under.
const VALIDATION_ERROR: &str = "ValidationError";

/// The WHOLE sentence a single put is refused with: entirely fixed text, with neither the
/// instant nor the action holding it in it.
const START_TIME_TAKEN_MESSAGE: &str =
    "Scheduled action with this scheduled start time already exists";

/// The WHOLE sentence one ENTRY of a batch is reported with for the same conflict: the entry is
/// told a future action of the group already holds the instant. Fixed text.
const BATCH_START_TIME_TAKEN_MESSAGE: &str =
    "A future action already exists with the same scheduled start time";

/// A router carrying Amazon EC2 Auto Scaling on one engine, with the groups `names` created on
/// it and nothing to launch.
async fn given_groups(names: &[&str]) -> MultiServiceRouter {
    let router = router_with(new_engine());
    for name in names {
        let (status, body) = query(
            &router,
            "CreateAutoScalingGroup",
            &[
                ("AutoScalingGroupName", name),
                LAUNCH_SOURCE,
                ("MinSize", "0"),
                ("MaxSize", "3"),
                ("DesiredCapacity", "0"),
                ZONE,
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "creating {name:?} must succeed, got {status} with {body:?}"
        );
    }
    router
}

/// Post one `PutScheduledUpdateGroupAction` stating `definition` beyond the two names, and
/// answer its status, error `Type`, wire error code and whole message.
async fn put_action(
    router: &MultiServiceRouter,
    group: &str,
    action: &str,
    definition: &[(String, String)],
) -> (u16, String, String, String) {
    let mut params = vec![
        p("AutoScalingGroupName", group),
        p("ScheduledActionName", action),
    ];
    params.extend(definition.iter().cloned());
    let (status, body) = query(router, "PutScheduledUpdateGroupAction", &borrowed(&params)).await;
    (
        status,
        tag_value(&body, "Type"),
        tag_value(&body, "Code"),
        xml_unescape(&tag_value(&body, "Message")),
    )
}

/// Post one `PutScheduledUpdateGroupAction` that must be served.
async fn put_served(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    action: &str,
    definition: &[(String, String)],
) {
    let (status, kind, code, message) = put_action(router, group, action, definition).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the put of {action:?} must be served, got {status} with {kind:?} \
         {code:?} {message:?}"
    );
}

/// Post one `BatchPutScheduledUpdateGroupAction` stating `actions` — each a name and the
/// instant it starts at, beside one size — and answer its status and the entries it reported as
/// failed, in the order it reported them.
async fn batch_put(
    router: &MultiServiceRouter,
    group: &str,
    actions: &[(&str, &str)],
) -> (u16, Vec<(String, String, String)>, String) {
    let mut params = vec![p("AutoScalingGroupName", group)];
    for (index, (action, starts_at)) in actions.iter().enumerate() {
        let prefix = format!("ScheduledUpdateGroupActions.member.{}", index + 1);
        params.push(p(&format!("{prefix}.ScheduledActionName"), *action));
        params.push(p(&format!("{prefix}.StartTime"), *starts_at));
        params.push(p(&format!("{prefix}.MinSize"), "1"));
    }
    let (status, body) = query(
        router,
        "BatchPutScheduledUpdateGroupAction",
        &borrowed(&params),
    )
    .await;
    let failed = list_members(&body, "FailedScheduledUpdateGroupActions")
        .into_iter()
        .map(|entry| {
            (
                tag_value(entry, "ScheduledActionName"),
                tag_value(entry, "ErrorCode"),
                xml_unescape(&tag_value(entry, "ErrorMessage")),
            )
        })
        .collect();
    (status, failed, body)
}

/// The names of the actions the group holds, in the order the read reports them.
async fn held_names(router: &MultiServiceRouter, case: &str, group: &str) -> Vec<String> {
    held_actions(router, case, group)
        .await
        .iter()
        .map(|action| tag_value(action, "ScheduledActionName"))
        .collect()
}

/// Every action the group holds, as its own `<member>` block.
async fn held_actions(router: &MultiServiceRouter, case: &str, group: &str) -> Vec<String> {
    let (status, body) = query(
        router,
        "DescribeScheduledActions",
        &[("AutoScalingGroupName", group), ("MaxRecords", "100")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the read must succeed, got {status} with {body:?}"
    );
    list_members(&body, "ScheduledUpdateGroupActions")
        .into_iter()
        .map(::std::string::ToString::to_string)
        .collect()
}

/// The instant the action named `action` reports it next runs at.
async fn reported_start_time(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    action: &str,
) -> String {
    let actions = held_actions(router, case, group).await;
    let held = actions
        .iter()
        .find(|block| tag_value(block, "ScheduledActionName") == action)
        .unwrap_or_else(|| panic!("case {case:?}: the read reports no action {action:?}"));
    tag_value(held, "StartTime")
}

/// One write of this suite: the case, and the members it states beyond the two names.
type Row<'a> = (&'a str, Vec<(String, String)>);

/// RULE: a second action of the group cannot take the instant another of its actions starts
/// at, however the request states that instant — and the write stores nothing.
#[tokio::test]
async fn a_second_action_cannot_take_an_instant_the_group_already_schedules() {
    let group = "start-time-taken";
    let other_group = "start-time-taken-other";
    let router = given_groups(&[group, other_group]).await;
    put_served(
        &router,
        "the action that holds the instant",
        group,
        HOLDER,
        &[p("StartTime", HELD_START_TIME), p("DesiredCapacity", "1")],
    )
    .await;

    // Each row states the HELD instant a different way, and sets a different one of the
    // group's three sizes, so what refuses it is the instant and nothing about the sizes.
    let rows: Vec<Row<'_>> = vec![
        (
            "the same instant under StartTime",
            vec![p("StartTime", HELD_START_TIME), p("MinSize", "1")],
        ),
        (
            "the same instant under the legacy Time member",
            vec![p("Time", HELD_START_TIME), p("MaxSize", "2")],
        ),
        (
            "the same instant carrying a sub-second fraction, which is dropped on write",
            vec![
                p("StartTime", "2031-06-01T00:00:00.750Z"),
                p("DesiredCapacity", "1"),
            ],
        ),
        (
            "the same instant beside a recurrence it would recur from",
            vec![
                p("StartTime", HELD_START_TIME),
                p("Recurrence", "0 12 * * *"),
                p("MinSize", "1"),
            ],
        ),
    ];

    for (index, (case, definition)) in rows.iter().enumerate() {
        let action = format!("takes-the-instant-{index}");
        let (status, kind, code, message) =
            put_action(&router, group, &action, definition).await;
        assert_eq!(
            (status, kind.as_str(), code.as_str(), message.as_str()),
            (400, SENDER, ALREADY_EXISTS, START_TIME_TAKEN_MESSAGE),
            "case {case:?}: expected the conflict AWS answers, got {status} {kind:?} {code:?} \
             {message:?}"
        );
    }

    // The CONTROLS, each the same write but for the one thing the rule is about.
    //
    // An instant no action of the group holds is served...
    put_served(
        &router,
        "an instant no action of the group holds",
        group,
        "takes-a-free-instant",
        &[
            p("StartTime", "2031-06-02T00:00:00Z"),
            p("DesiredCapacity", "1"),
        ],
    )
    .await;
    // ...the holder's own instant is no conflict with itself, because a put of a held name
    // updates that action...
    put_served(
        &router,
        "the holder restated at its own instant",
        group,
        HOLDER,
        &[p("StartTime", HELD_START_TIME), p("MinSize", "2")],
    )
    .await;
    // ...and the instant is unique within ONE group, so another group may schedule it too.
    put_served(
        &router,
        "the same instant on another group",
        other_group,
        "same-instant-elsewhere",
        &[p("StartTime", HELD_START_TIME), p("DesiredCapacity", "1")],
    )
    .await;

    // Every refused write stored nothing: the group holds the holder, as the update left it,
    // and the one action that took a free instant.
    let names = held_names(&router, "after every refusal", group).await;
    assert_eq!(
        names,
        vec![HOLDER.to_string(), "takes-a-free-instant".to_string()],
        "expected a refused write to store nothing, got {names:?}"
    );
    let actions = held_actions(&router, "after every refusal", group).await;
    let holder = actions
        .iter()
        .find(|block| tag_value(block, "ScheduledActionName") == HOLDER)
        .expect("the read reports the holder");
    assert_eq!(
        (
            tag_value(holder, "StartTime"),
            tag_value(holder, "MinSize"),
            tag_value(holder, "DesiredCapacity"),
        ),
        (
            HELD_START_TIME.to_string(),
            "2".to_string(),
            String::new(),
        ),
        "expected the holder to carry what its own update stated, got {holder}"
    );
    let elsewhere = held_names(&router, "the other group", other_group).await;
    assert_eq!(
        elsewhere,
        vec!["same-instant-elsewhere".to_string()],
        "expected the other group to hold its own action at that instant, got {elsewhere:?}"
    );
}

/// RULE, continued: the instant compared is the one the action is STORED with, so a purely
/// recurring action holds the occurrence it resolved to and nothing else may take it.
#[tokio::test]
async fn the_instant_a_recurring_action_resolved_to_is_held_too() {
    let group = "recurring-instant-taken";
    let router = given_groups(&[group]).await;
    put_served(
        &router,
        "a purely recurring action",
        group,
        "recurring",
        &[p("Recurrence", "0 12 * * *"), p("MinSize", "1")],
    )
    .await;

    // What the recurring action reports it next runs at is the instant it HOLDS.
    let resolved = reported_start_time(&router, "the recurring action", group, "recurring").await;
    assert!(
        !resolved.is_empty(),
        "expected the recurring action to report the occurrence it resolved to, got nothing"
    );

    let (status, kind, code, message) = put_action(
        &router,
        group,
        "takes-the-occurrence",
        &[p("StartTime", resolved.clone()), p("DesiredCapacity", "1")],
    )
    .await;
    assert_eq!(
        (status, kind.as_str(), code.as_str(), message.as_str()),
        (400, SENDER, ALREADY_EXISTS, START_TIME_TAKEN_MESSAGE),
        "an action timed at the occurrence a recurring action resolved to must be refused, got \
         {status} {kind:?} {code:?} {message:?}"
    );

    // One minute past it is a free instant, so what refused the write above is the instant.
    let minute_after = resolved.replace("12:00:00Z", "12:01:00Z");
    assert_ne!(
        minute_after, resolved,
        "the control must state a different instant from {resolved:?}"
    );
    put_served(
        &router,
        "a minute past that occurrence",
        group,
        "takes-the-minute-after",
        &[p("StartTime", minute_after), p("DesiredCapacity", "1")],
    )
    .await;
    let names = held_names(&router, "after the refusal", group).await;
    assert_eq!(
        names,
        vec![
            "recurring".to_string(),
            "takes-the-minute-after".to_string()
        ],
        "expected only the write that took a free instant to be stored, got {names:?}"
    );
}

/// RULE, continued: a batch reports the conflict for each ENTRY that could not be stored, under
/// that entry's own name, and stores every entry beside it — two entries of one call competing
/// for one instant being reported alike, since neither of them takes an instant the other asks
/// for.
#[tokio::test]
async fn a_batch_entry_whose_instant_is_taken_is_reported_on_its_own() {
    let group = "batch-start-time-taken";
    let router = given_groups(&[group]).await;
    put_served(
        &router,
        "the action that holds the instant",
        group,
        HOLDER,
        &[p("StartTime", HELD_START_TIME), p("DesiredCapacity", "1")],
    )
    .await;

    // One call stating a free instant, the instant the group already schedules, a second free
    // instant, and then the instant its own first entry also asks for.
    let (status, failed, body) = batch_put(
        &router,
        group,
        &[
            ("first-free", "2031-06-03T00:00:00Z"),
            ("takes-the-held-instant", HELD_START_TIME),
            ("second-free", "2031-06-04T00:00:00Z"),
            ("takes-the-first-entrys-instant", "2031-06-03T00:00:00Z"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the call must be served, got {status} with {body}"
    );
    assert_eq!(
        failed,
        vec![
            (
                "first-free".to_string(),
                VALIDATION_ERROR.to_string(),
                BATCH_START_TIME_TAKEN_MESSAGE.to_string(),
            ),
            (
                "takes-the-held-instant".to_string(),
                VALIDATION_ERROR.to_string(),
                BATCH_START_TIME_TAKEN_MESSAGE.to_string(),
            ),
            (
                "takes-the-first-entrys-instant".to_string(),
                VALIDATION_ERROR.to_string(),
                BATCH_START_TIME_TAKEN_MESSAGE.to_string(),
            ),
        ],
        "expected one entry per action the call could not store, each under its own name, got \
         {failed:?} in {body}"
    );

    let names = held_names(&router, "after the batch", group).await;
    assert_eq!(
        names,
        vec![HOLDER.to_string(), "second-free".to_string()],
        "expected only the entry nothing competed with to be stored, got {names:?}"
    );
}
