// SPDX-License-Identifier: CC0-1.0

//! `ScheduledAction$NextInvocations` over the awsQuery wire: the member is
//! COMPUTED from the action's `Schedule` expression every time an action is
//! reported, by the create, by the modify and by the read alike.
//!
//! The rule under test, which each row below is one member of the class of: the
//! times a scheduled-action response reports are EVERY instant its `Schedule`
//! expression resolves to that is still ahead of the call and that the action's
//! own active window admits — "before this time, the scheduled action does not
//! trigger" (`StartTime`) and "after this time, the scheduled action does not
//! trigger" (`EndTime`), so a window of N days of a daily recurrence reports
//! that day's instant N times over, and a window that has closed reports none.
//! A window that never closes has no last invocation, so the list the service
//! answers with is bounded ([`RECURRING_TIMES`]).
//!
//! `State` is the one rule that does NOT narrow them: it says whether an
//! invocation that falls due is acted on at all. That second question is the one
//! a read narrowed by a time interval selects an account's actions by — "only
//! active scheduled actions that have invocations after this time are retrieved"
//! — so the last table here drives both: which actions such a read lists, and
//! what each of them reports when it is read by name.

use crate::cluster_lifecycle::{all_text, Answer, Emulator};

/// A role a scheduled action assumes. An IAM role is a resource of another
/// service, which this one does not resolve, so the value is only carried.
const SCHEDULER_ROLE: &str = "arn:aws:iam::123456789012:role/RedshiftScheduler";

/// The cluster the actions below would pause. It is never created: the
/// operation a scheduled action triggers resolves its own cluster when the
/// schedule fires, so a registration needs no cluster to exist.
const TARGET_CLUSTER: &str = "invocation-cluster";

/// How many upcoming times one response carries for a RECURRING schedule whose
/// window never closes, and so has no last invocation: the count the recorded
/// scheduled-action responses report for such a cron expression.
///
/// Written out here rather than read from the service's own constant on
/// purpose: a row asserting the implementation's own value would pass through a
/// silent change of it.
const RECURRING_TIMES: usize = 5;

/// What a row expects of the reported list.
#[derive(Debug, Clone, Copy)]
enum Expected {
    /// The exact instants the expression resolves to, in order, spelled as the
    /// wire writes a timestamp.
    Exact(&'static [&'static str]),
    /// A recurring expression: [`RECURRING_TIMES`] instants, each `step_secs`
    /// after the one before it, all of them ahead of the call.
    Recurring { step_secs: i64 },
}

/// The `NextInvocations` entries of one answer. The list's elements travel as
/// `ScheduledActionTime`, which is the list member's own element name.
fn reported_times(answer: &Answer) -> Vec<String> {
    all_text(&answer.body, "ScheduledActionTime")
}

/// One reported instant as seconds since the epoch.
fn epoch_secs(case: &str, value: &str) -> i64 {
    ::chrono::DateTime::parse_from_rfc3339(value)
        .unwrap_or_else(|error| {
            panic!("case {case}: expected an RFC 3339 instant, got {value:?} ({error})")
        })
        .timestamp()
}

/// Assert that `times` is what `expected` states, where `not_before` is the
/// clock reading taken just before the call that reported them.
fn assert_times(case: &str, step: &str, times: &[String], expected: Expected, not_before: i64) {
    match expected {
        Expected::Exact(instants) => {
            let actual: Vec<&str> = times.iter().map(String::as_str).collect();
            assert_eq!(
                actual.as_slice(),
                instants,
                "case {case} {step}: expected the instants {instants:?}, got {actual:?}"
            );
        }
        Expected::Recurring { step_secs } => {
            assert_eq!(
                times.len(),
                RECURRING_TIMES,
                "case {case} {step}: expected {RECURRING_TIMES} upcoming invocations, got \
                 {times:?}"
            );
            let seconds: Vec<i64> = times
                .iter()
                .map(|instant| epoch_secs(case, instant))
                .collect();
            for (index, at) in seconds.iter().enumerate() {
                assert!(
                    *at > not_before,
                    "case {case} {step}: expected invocation {index} to lie ahead of the call at \
                     {not_before}, got {at}"
                );
            }
            for pair in seconds.windows(2) {
                assert_eq!(
                    pair[1] - pair[0],
                    step_secs,
                    "case {case} {step}: expected consecutive invocations {step_secs}s apart, got \
                     {}s between {} and {}",
                    pair[1] - pair[0],
                    pair[0],
                    pair[1]
                );
            }
        }
    }
}

/// One row of the create table: the case name, the schedule the action runs on,
/// the other members the create carries, and the list the rule expects.
type ScheduleCase = (
    &'static str,
    &'static str,
    Vec<(&'static str, &'static str)>,
    Expected,
);

#[tokio::test]
async fn a_scheduled_action_reports_the_times_its_schedule_resolves_to() {
    let emulator = Emulator::new();

    // The rows differ along what the rule generalises over: the expression type
    // the schedule is written in, how often a recurring one fires, whether its
    // instants are still ahead at all, and what the action says about
    // triggering — its state and the window it is active in.
    let rows: Vec<ScheduleCase> = vec![
        (
            "a weekly recurring schedule",
            // The cron expression the member's own doc writes as its example.
            "cron(0 10 ? * MON *)",
            vec![],
            Expected::Recurring {
                step_secs: 7 * 24 * 60 * 60,
            },
        ),
        (
            "a daily recurring schedule",
            "cron(30 2 * * ? *)",
            vec![],
            Expected::Recurring {
                step_secs: 24 * 60 * 60,
            },
        ),
        (
            // The shortest separation the member documents: "schedule
            // invocations must be separated by at least one hour".
            "an hourly recurring schedule",
            "cron(0 * * * ? *)",
            vec![],
            Expected::Recurring { step_secs: 60 * 60 },
        ),
        (
            // A recurring expression CAN run out: the year field bounds it, so
            // the list is computed rather than always filled.
            "a recurring schedule whose year has passed",
            "cron(0 10 ? * MON 2020)",
            vec![],
            Expected::Exact(&[]),
        ),
        (
            "a one-time schedule still ahead",
            "at(2099-07-04T12:30:00)",
            vec![],
            Expected::Exact(&["2099-07-04T12:30:00Z"]),
        ),
        (
            // The one-time expression the member's own doc writes as its
            // example, whose instant is long past. The member is the times the
            // action WILL run, so a lapsed instant drops out of it — the same
            // way the lapsed occurrences of a recurring expression do.
            "a one-time schedule whose instant has passed",
            "at(2016-03-04T17:27:00)",
            vec![],
            Expected::Exact(&[]),
        ),
        (
            // "If false, the scheduled action does not trigger" — which is not
            // a statement about which instants the schedule names.
            "a disabled recurring action",
            "cron(0 10 ? * MON *)",
            vec![("Enable", "false")],
            Expected::Recurring {
                step_secs: 7 * 24 * 60 * 60,
            },
        ),
        (
            // "After this time, the scheduled action does not trigger": an
            // action whose window has closed will not run again at all.
            "a recurring action whose active window has closed",
            "cron(0 10 ? * MON *)",
            vec![
                ("StartTime", "2020-01-01T00:00:00Z"),
                ("EndTime", "2020-02-01T00:00:00Z"),
            ],
            Expected::Exact(&[]),
        ),
        (
            // "Before this time, the scheduled action does not trigger": a
            // window that has not opened yet moves the first invocation to the
            // first firing inside it rather than reporting one before it.
            "a daily recurrence over a window of three days",
            "cron(15 3 * * ? *)",
            vec![
                ("StartTime", "2099-01-01T00:00:00Z"),
                ("EndTime", "2099-01-04T00:00:00Z"),
            ],
            // One entry per firing the window holds — the instant of the day
            // the expression names, on each day of the window — and none for
            // the firing that falls after it (2099-01-04T03:15:00Z).
            Expected::Exact(&[
                "2099-01-01T03:15:00Z",
                "2099-01-02T03:15:00Z",
                "2099-01-03T03:15:00Z",
            ]),
        ),
        (
            // A window far wider than the service's bound on the list: the
            // firings inside it are reported up to that bound.
            "an hourly recurrence over a window of a month",
            "cron(0 * * * ? *)",
            vec![
                ("StartTime", "2099-01-01T00:00:00Z"),
                ("EndTime", "2099-02-01T00:00:00Z"),
            ],
            Expected::Exact(&[
                "2099-01-01T01:00:00Z",
                "2099-01-01T02:00:00Z",
                "2099-01-01T03:00:00Z",
                "2099-01-01T04:00:00Z",
                "2099-01-01T05:00:00Z",
            ]),
        ),
        (
            "a one-time action whose window has not opened yet",
            "at(2099-07-04T12:30:00)",
            vec![("StartTime", "2098-01-01T00:00:00Z")],
            Expected::Exact(&["2099-07-04T12:30:00Z"]),
        ),
        (
            // And one whose instant falls outside the window it is bounded by
            // will not run at it.
            "a one-time action whose window closes before its instant",
            "at(2099-07-04T12:30:00)",
            vec![("EndTime", "2099-07-01T00:00:00Z")],
            Expected::Exact(&[]),
        ),
    ];

    for (index, (case, schedule, extra, expected)) in rows.into_iter().enumerate() {
        let name = format!("invocations-action-{index}");
        let mut params: Vec<(&str, &str)> = vec![
            ("ScheduledActionName", name.as_str()),
            ("Schedule", schedule),
            ("IamRole", SCHEDULER_ROLE),
            (
                "TargetAction.PauseCluster.ClusterIdentifier",
                TARGET_CLUSTER,
            ),
        ];
        params.extend(extra);

        let before = ::chrono::Utc::now().timestamp();
        let created = emulator.call("CreateScheduledAction", &params).await;
        assert_eq!(
            created.status, 200,
            "case {case}: expected the create to answer 200, got {} with body {}",
            created.status, created.body
        );
        assert_times(
            case,
            "on the create",
            &reported_times(&created),
            expected,
            before,
        );

        // ROUND TRIP: a read recomputes the same list from the stored schedule,
        // so the create and the read cannot report a different action.
        let read = emulator
            .call(
                "DescribeScheduledActions",
                &[("ScheduledActionName", name.as_str())],
            )
            .await;
        assert_eq!(
            read.status, 200,
            "case {case}: expected the read to answer 200, got {} with body {}",
            read.status, read.body
        );
        assert_times(case, "on the read", &reported_times(&read), expected, before);
    }
}

/// One row of the modify table: the case name, the members the modify carries,
/// and the list the rule expects of the action afterwards.
type ModifyCase = (&'static str, Vec<(&'static str, &'static str)>, Expected);

#[tokio::test]
async fn a_modify_reports_the_times_the_action_s_new_schedule_resolves_to() {
    let emulator = Emulator::new();
    let name = "rescheduled-action";

    let created = emulator
        .call(
            "CreateScheduledAction",
            &[
                ("ScheduledActionName", name),
                ("Schedule", "cron(0 10 ? * MON *)"),
                ("IamRole", SCHEDULER_ROLE),
                (
                    "TargetAction.PauseCluster.ClusterIdentifier",
                    TARGET_CLUSTER,
                ),
            ],
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case seed the action: expected 200, got {} with body {}",
        created.status, created.body
    );

    // Each row re-schedules the SAME action, so what it reports is the schedule
    // the action now carries rather than the one its create stored. The last
    // row names no schedule at all.
    let rows: Vec<ModifyCase> = vec![
        (
            "re-scheduled to a one-time instant still ahead",
            vec![("Schedule", "at(2099-07-04T12:30:00)")],
            Expected::Exact(&["2099-07-04T12:30:00Z"]),
        ),
        (
            "re-scheduled to a one-time instant that has passed",
            vec![("Schedule", "at(2016-03-04T17:27:00)")],
            Expected::Exact(&[]),
        ),
        (
            "re-scheduled to an hourly recurrence",
            vec![("Schedule", "cron(0 * * * ? *)")],
            Expected::Recurring { step_secs: 60 * 60 },
        ),
        (
            // The schedule the row before it set survives, and the times it
            // states are reported for a disabled action too.
            "disabled without naming a schedule",
            vec![("Enable", "false")],
            Expected::Recurring { step_secs: 60 * 60 },
        ),
    ];

    for (case, members, expected) in rows {
        let mut params: Vec<(&str, &str)> = vec![("ScheduledActionName", name)];
        params.extend(members);

        let before = ::chrono::Utc::now().timestamp();
        let modified = emulator.call("ModifyScheduledAction", &params).await;
        assert_eq!(
            modified.status, 200,
            "case {case}: expected the modify to answer 200, got {} with body {}",
            modified.status, modified.body
        );
        assert_times(
            case,
            "on the modify",
            &reported_times(&modified),
            expected,
            before,
        );

        let read = emulator
            .call("DescribeScheduledActions", &[("ScheduledActionName", name)])
            .await;
        assert_eq!(
            read.status, 200,
            "case {case}: expected the read to answer 200, got {} with body {}",
            read.status, read.body
        );
        assert_times(case, "on the read", &reported_times(&read), expected, before);
    }
}

/// One row of the narrowed-read table: the case name, the time members the read
/// carries, and the actions it must report, in order.
type NarrowedReadCase = (
    &'static str,
    Vec<(&'static str, &'static str)>,
    Vec<&'static str>,
);

#[tokio::test]
async fn a_read_narrowed_by_a_time_interval_selects_the_actions_that_would_trigger_in_it() {
    let emulator = Emulator::new();

    // Four actions on the SAME weekly schedule, differing only in what they say
    // about triggering: "only active scheduled actions that have invocations
    // after this time are retrieved" is about the invocations an action would
    // trigger at, so its state and its window decide whether a narrowed read
    // lists it — while each action still REPORTS the times its own window
    // leaves.
    let seeds: Vec<(&str, Vec<(&str, &str)>)> = vec![
        ("window-active", vec![]),
        ("window-disabled", vec![("Enable", "false")]),
        (
            "window-closed",
            vec![
                ("StartTime", "2020-01-01T00:00:00Z"),
                ("EndTime", "2020-02-01T00:00:00Z"),
            ],
        ),
        (
            "window-opens-in-2099",
            vec![("StartTime", "2099-06-01T00:00:00Z")],
        ),
    ];

    for (seed, extra) in &seeds {
        let mut params: Vec<(&str, &str)> = vec![
            ("ScheduledActionName", seed),
            ("Schedule", "cron(0 10 ? * MON *)"),
            ("IamRole", SCHEDULER_ROLE),
            (
                "TargetAction.PauseCluster.ClusterIdentifier",
                TARGET_CLUSTER,
            ),
        ];
        params.extend(extra.iter().copied());
        let created = emulator.call("CreateScheduledAction", &params).await;
        assert_eq!(
            created.status, 200,
            "case seed {seed}: expected 200, got {} with body {}",
            created.status, created.body
        );
    }

    let rows: Vec<NarrowedReadCase> = vec![
        (
            "no interval at all lists every action, in creation order",
            vec![],
            vec![
                "window-active",
                "window-disabled",
                "window-closed",
                "window-opens-in-2099",
            ],
        ),
        (
            // Whatever still triggers at all triggers after 2020.
            "from an instant every triggering schedule has invocations after",
            vec![("StartTime", "2020-01-01T00:00:00Z")],
            vec!["window-active", "window-opens-in-2099"],
        ),
        (
            "up to an instant before the 2099 window opens",
            vec![("EndTime", "2099-01-01T00:00:00Z")],
            vec!["window-active"],
        ),
        (
            "both bounds together",
            vec![
                ("StartTime", "2020-01-01T00:00:00Z"),
                ("EndTime", "2099-01-01T00:00:00Z"),
            ],
            vec!["window-active"],
        ),
    ];

    for (case, params, expected) in rows {
        let read = emulator.call("DescribeScheduledActions", &params).await;
        assert_eq!(
            read.status, 200,
            "case {case}: expected 200, got {} with body {}",
            read.status, read.body
        );
        let reported = all_text(&read.body, "ScheduledActionName");
        assert_eq!(
            reported,
            expected
                .iter()
                .map(|name| (*name).to_string())
                .collect::<Vec<String>>(),
            "case {case}: expected {expected:?}, got {reported:?} with body {}",
            read.body
        );
    }

    // An action a narrowed read does not list still reports the times its
    // schedule states INSIDE its own window when it is read by name: the
    // narrowing selects actions, it does not change what one reports — and an
    // action whose window has closed will not run again, so it reports none.
    let reported: Vec<(&str, Expected)> = vec![
        (
            "window-disabled",
            Expected::Recurring {
                step_secs: 7 * 24 * 60 * 60,
            },
        ),
        ("window-closed", Expected::Exact(&[])),
        (
            "window-opens-in-2099",
            Expected::Recurring {
                step_secs: 7 * 24 * 60 * 60,
            },
        ),
    ];
    for (seed, expected) in reported {
        let before = ::chrono::Utc::now().timestamp();
        let read = emulator
            .call("DescribeScheduledActions", &[("ScheduledActionName", seed)])
            .await;
        assert_eq!(
            read.status, 200,
            "case {seed} read by name: expected 200, got {} with body {}",
            read.status, read.body
        );
        assert_times(
            seed,
            "read by name",
            &reported_times(&read),
            expected,
            before,
        );
    }
}
