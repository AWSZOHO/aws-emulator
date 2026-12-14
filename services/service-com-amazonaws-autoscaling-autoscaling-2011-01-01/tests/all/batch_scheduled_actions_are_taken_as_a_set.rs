// SPDX-License-Identifier: CC0-1.0

//! What ONE `BatchPutScheduledUpdateGroupAction` call is taken against, over the awsQuery wire.
//!
//! The RULE under test: **a call that states several scheduled actions states them as a SET —
//! every entry is taken against the actions the group held when the call arrived AND against
//! the other entries of the same call, never against another entry's write.** The instant an
//! action starts at is unique within its group, so two entries naming two DIFFERENT actions and
//! competing for one instant are both reported under their own `ScheduledActionName` — with the
//! wire code this service answers a defect of what a request carries under and the fixed
//! per-entry sentence for the conflict — and neither of them is written, whichever order the
//! call states them in. An entry whose own definition the call could not store at all leaves no
//! action behind, so it stakes no instant for the entries beside it.
//!
//! The upsert is untouched by this: "Creates or updates one or more scheduled scaling actions
//! for an Auto Scaling group"
//! (`smithy_query(query="operation",operation="BatchPutScheduledUpdateGroupAction")`), so an
//! entry naming an action the group already holds UPDATES it when nothing else of the call
//! competes with it — and when something does, the group keeps the sizes it already had.
//!
//! The table spans what the rule generalises over: which member states the instant each entry
//! competes for (`StartTime`, or the `Recurrence` an occurrence is resolved from), where in the
//! call the competing entries are stated, whether the held name or only new names take part, how
//! many entries compete, and whether a competing entry could be stored at all. Every expected
//! sentence is written out here rather than taken from the crate, and every assertion names its
//! case and the value actually reported.

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    borrowed, list_members, new_engine, p, query, router_with, tag_value, xml_unescape,
};

/// The launch source every group in this suite is created from — a launch TEMPLATE, because no
/// account can create a launch configuration.
const LAUNCH_SOURCE: (&str, &str) = ("LaunchTemplate.LaunchTemplateName", "lt-1");

/// Where every group here places the instances it would launch.
const ZONE: (&str, &str) = ("AvailabilityZones.member.1", "us-west-2a");

/// Three instants far enough ahead that no case depends on when an action would run.
const FIRST_INSTANT: &str = "2031-01-01T00:00:00Z";
const SECOND_INSTANT: &str = "2031-02-01T00:00:00Z";
const THIRD_INSTANT: &str = "2031-03-01T00:00:00Z";

/// A crontab expression with ONE occurrence a year: two actions stating it resolve to the same
/// instant, so it is how a row states the instant without naming it.
const YEARLY: &str = "0 0 1 1 *";

/// The wire error code a per-entry report carries for a defect of what the request carries.
const VALIDATION_ERROR: &str = "ValidationError";

/// The WHOLE sentence one entry is reported with when another action of the group — held or
/// stated beside it — already takes the instant it asked for. Fixed text.
const START_TIME_TAKEN_MESSAGE: &str =
    "A future action already exists with the same scheduled start time";

/// The WHOLE sentence an entry stating none of the three sizes is reported with: the rule as the
/// member's own documentation states it.
const SIZE_REQUIRED_MESSAGE: &str =
    "You must specify at least one of the following properties: MaxSize, MinSize, or \
     DesiredCapacity";

/// The members one entry or one single put states beyond the two names.
type Members = Vec<(&'static str, &'static str)>;

/// One row of this suite.
struct Case {
    /// What the row is about.
    case: &'static str,
    /// The actions the group already holds when the call arrives, each written by its own
    /// `PutScheduledUpdateGroupAction`.
    held: Vec<(&'static str, Members)>,
    /// The entries the ONE call states, in the order it states them.
    stated: Vec<(&'static str, Members)>,
    /// What the call must report as failed, in the order it reports it: each entry's own name,
    /// the wire error code and the whole sentence.
    failed: Vec<(&'static str, &'static str, &'static str)>,
    /// The actions the group must hold afterwards, each with the `MaxSize` it must report — the
    /// EXACT set, so a name this does not list must not exist.
    holds: Vec<(&'static str, &'static str)>,
}

/// A router carrying Amazon EC2 Auto Scaling on one engine, with the group `name` created on it
/// and nothing to launch.
async fn given_group(name: &str) -> MultiServiceRouter {
    let router = router_with(new_engine());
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
    router
}

/// Write one scheduled action through the single put, which must be served.
async fn put_served(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    action: &str,
    members: &Members,
) {
    let mut params = vec![
        p("AutoScalingGroupName", group),
        p("ScheduledActionName", action),
    ];
    for (member, value) in members {
        params.push(p(member, *value));
    }
    let (status, body) = query(router, "PutScheduledUpdateGroupAction", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the put of {action:?} must be served, got {status} with {body:?}"
    );
}

/// Post one `BatchPutScheduledUpdateGroupAction` stating `stated`, and answer its status, the
/// entries it reported as failed in the order it reported them, and its body.
async fn batch_put(
    router: &MultiServiceRouter,
    group: &str,
    stated: &[(&'static str, Members)],
) -> (u16, Vec<(String, String, String)>, String) {
    let mut params = vec![p("AutoScalingGroupName", group)];
    for (index, (action, members)) in stated.iter().enumerate() {
        let prefix = format!("ScheduledUpdateGroupActions.member.{}", index + 1);
        params.push(p(&format!("{prefix}.ScheduledActionName"), *action));
        for (member, value) in members {
            params.push(p(&format!("{prefix}.{member}"), *value));
        }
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

/// Every action the group holds, as its own `<member>` block, in the order the read reports
/// them.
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

/// RULE: one call's entries are taken against the group as the call found it and against each
/// other, so entries competing for one start instant are all reported and none of them is
/// written — while an entry nothing competes with is still an upsert.
#[tokio::test]
async fn one_call_takes_its_entries_against_the_group_and_against_each_other() {
    let rows: Vec<Case> = vec![
        Case {
            case: "the held name restated beside a new name asking for the same instant",
            held: vec![("held", vec![("StartTime", FIRST_INSTANT), ("MaxSize", "2")])],
            stated: vec![
                ("held", vec![("StartTime", FIRST_INSTANT), ("MaxSize", "9")]),
                ("new", vec![("StartTime", FIRST_INSTANT), ("MaxSize", "3")]),
            ],
            failed: vec![
                ("held", VALIDATION_ERROR, START_TIME_TAKEN_MESSAGE),
                ("new", VALIDATION_ERROR, START_TIME_TAKEN_MESSAGE),
            ],
            holds: vec![("held", "2")],
        },
        Case {
            case: "the same two entries with the new name stated FIRST",
            held: vec![("held", vec![("StartTime", FIRST_INSTANT), ("MaxSize", "2")])],
            stated: vec![
                ("new", vec![("StartTime", FIRST_INSTANT), ("MaxSize", "3")]),
                ("held", vec![("StartTime", FIRST_INSTANT), ("MaxSize", "9")]),
            ],
            failed: vec![
                ("new", VALIDATION_ERROR, START_TIME_TAKEN_MESSAGE),
                ("held", VALIDATION_ERROR, START_TIME_TAKEN_MESSAGE),
            ],
            holds: vec![("held", "2")],
        },
        Case {
            case: "both entries timed by the recurrence the held action already runs on",
            held: vec![(
                "held",
                vec![("Recurrence", YEARLY), ("MinSize", "0"), ("MaxSize", "2")],
            )],
            stated: vec![
                (
                    "held",
                    vec![("Recurrence", YEARLY), ("MinSize", "0"), ("MaxSize", "9")],
                ),
                (
                    "new",
                    vec![("Recurrence", YEARLY), ("MinSize", "0"), ("MaxSize", "3")],
                ),
            ],
            failed: vec![
                ("held", VALIDATION_ERROR, START_TIME_TAKEN_MESSAGE),
                ("new", VALIDATION_ERROR, START_TIME_TAKEN_MESSAGE),
            ],
            holds: vec![("held", "2")],
        },
        Case {
            case: "two new names competing for one instant, beside an entry at a free one",
            held: vec![("held", vec![("StartTime", FIRST_INSTANT), ("MaxSize", "2")])],
            stated: vec![
                (
                    "first",
                    vec![("StartTime", SECOND_INSTANT), ("MaxSize", "4")],
                ),
                (
                    "second",
                    vec![("StartTime", SECOND_INSTANT), ("MaxSize", "5")],
                ),
                ("free", vec![("StartTime", THIRD_INSTANT), ("MaxSize", "6")]),
            ],
            failed: vec![
                ("first", VALIDATION_ERROR, START_TIME_TAKEN_MESSAGE),
                ("second", VALIDATION_ERROR, START_TIME_TAKEN_MESSAGE),
            ],
            holds: vec![("free", "6"), ("held", "2")],
        },
        Case {
            case: "an entry the call could not store at all stakes no instant for the entry \
                   beside it",
            held: vec![],
            stated: vec![
                ("good", vec![("StartTime", FIRST_INSTANT), ("MaxSize", "3")]),
                ("no-size", vec![("StartTime", FIRST_INSTANT)]),
            ],
            failed: vec![("no-size", VALIDATION_ERROR, SIZE_REQUIRED_MESSAGE)],
            holds: vec![("good", "3")],
        },
        Case {
            case: "the held name updated at its own instant, nothing of the call competing",
            held: vec![("held", vec![("StartTime", FIRST_INSTANT), ("MaxSize", "2")])],
            stated: vec![
                ("held", vec![("StartTime", FIRST_INSTANT), ("MaxSize", "7")]),
                ("new", vec![("StartTime", SECOND_INSTANT), ("MaxSize", "3")]),
            ],
            failed: vec![],
            holds: vec![("held", "7"), ("new", "3")],
        },
        Case {
            case: "a call of brand-new names at instants of their own, on a group holding none",
            held: vec![],
            stated: vec![
                ("new-1", vec![("StartTime", FIRST_INSTANT), ("MaxSize", "3")]),
                (
                    "new-2",
                    vec![
                        ("StartTime", SECOND_INSTANT),
                        ("MinSize", "1"),
                        ("MaxSize", "4"),
                    ],
                ),
            ],
            failed: vec![],
            holds: vec![("new-1", "3"), ("new-2", "4")],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        // One group per row, so what the read reports afterwards is this row's own doing.
        let group = format!("batch-as-a-set-{index}");
        let router = given_group(&group).await;
        for (action, members) in &row.held {
            put_served(&router, row.case, &group, action, members).await;
        }

        let (status, failed, body) = batch_put(&router, &group, &row.stated).await;
        assert_eq!(
            status, 200,
            "case {:?}: the call must be served, got {status} with {body}",
            row.case
        );
        let expected: Vec<(String, String, String)> = row
            .failed
            .iter()
            .map(|(action, code, message)| {
                (
                    (*action).to_string(),
                    (*code).to_string(),
                    (*message).to_string(),
                )
            })
            .collect();
        assert_eq!(
            failed, expected,
            "case {:?}: expected one entry per action the call could not store, each under its \
             own name, got {failed:?} in {body}",
            row.case
        );

        // What the group holds afterwards: a reported entry was written for none of the names
        // it reported, and every name beside them carries what its entry stated.
        let actions = held_actions(&router, row.case, &group).await;
        let names: Vec<String> = actions
            .iter()
            .map(|action| tag_value(action, "ScheduledActionName"))
            .collect();
        let mut expected_names: Vec<String> = row
            .holds
            .iter()
            .map(|(action, _)| (*action).to_string())
            .collect();
        expected_names.sort();
        assert_eq!(
            names, expected_names,
            "case {:?}: expected the group to hold {expected_names:?}, got {names:?}",
            row.case
        );
        for (action, max_size) in &row.holds {
            let held = actions
                .iter()
                .find(|block| tag_value(block, "ScheduledActionName") == *action)
                .unwrap_or_else(|| {
                    panic!("case {:?}: the read reports no action {action:?}", row.case)
                });
            let reported = tag_value(held, "MaxSize");
            assert_eq!(
                reported, *max_size,
                "case {:?}: expected {action:?} to report MaxSize {max_size:?}, got \
                 {reported:?} in {held}",
                row.case
            );
        }
    }
}
