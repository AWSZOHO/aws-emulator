// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the VALUE half of a clause about a collection of STRUCTURES on this
//! API.
//!
//! RULE: a constraint clause of this API quotes the value the request carried at the member
//! it names, and for a member whose shape is a COLLECTION that value is the collection
//! itself — whatever its elements are. A collection of structures is quoted element for
//! element, each element printed the way this API prints a modelled structure: the shape's
//! name over every member the shape declares, in declaration order, a member the request left
//! unset as `null`, and a date-valued member as the printed date. What is never quoted is the
//! cardinality the validating walk in front of the handler counted (`<n> items`), which no
//! caller sent.
//!
//! The one bound a collection of structures carries on this surface is
//! `AutoTuneOptionsInput$MaintenanceSchedules`, `@length(min: 0, max: 100)` over
//! `AutoTuneMaintenanceSchedule` (`smithy_query(query="shape",
//! shape="AutoTuneOptionsInput,AutoTuneMaintenanceScheduleList,AutoTuneMaintenanceSchedule,Duration")`),
//! so the rows vary what the rule generalises over at that member: the count above the bound,
//! which of an element's three members the request sets, and the values they carry.
//!
//! The control is the other half of the rule: a collection the bound ADMITS is carried past
//! the boundary, stored whole, and read back through the config; and the refused create
//! leaves no domain behind.

use serde_json::{json, Value};

use crate::harness::{call_in, router, Answer};

/// The Region every call is signed for.
const REGION: &str = "us-east-1";

/// `POST /2015-01-01/es/domain`.
const CREATE: &str = "/2015-01-01/es/domain";

/// The largest `MaintenanceSchedules` list the model admits, from the `@length` maximum its
/// member declares.
const ADMITTED: usize = 100;

/// One maintenance window: the instant the request sends `StartAt` as (this surface is
/// restJson1 and the model marks `StartAt` with no `@timestampFormat`, so an instant travels
/// as epoch seconds) and the date a clause prints that instant as.
struct Window {
    at: i64,
    printed: &'static str,
}

/// The instants the rows below build their schedules from, each with the date a clause prints
/// it as: midnight on 2026-12-10 (a Thursday), an hour past midnight the day after, and
/// half past two the day after that.
const WINDOWS: [Window; 3] = [
    Window {
        at: 1_796_860_800,
        printed: "Thu Dec 10 00:00:00 UTC 2026",
    },
    Window {
        at: 1_796_950_800,
        printed: "Fri Dec 11 01:00:00 UTC 2026",
    },
    Window {
        at: 1_797_042_600,
        printed: "Sat Dec 12 02:30:00 UTC 2026",
    },
];

/// A cron expression one row gives every schedule, so the rows differ in whether the
/// element's third member is set.
const EVERY_MONDAY: &str = "cron(0 0 ? * 1 *)";

/// One maintenance schedule as the request carries it: the instant, the hours the window
/// lasts, and the recurrence it was given, if any.
fn submitted_schedule(window: &Window, hours: i64, cron: Option<&str>) -> Value {
    match cron {
        Some(cron) => json!({
            "StartAt": window.at,
            "Duration": {"Value": hours, "Unit": "HOURS"},
            "CronExpressionForRecurrence": cron,
        }),
        None => json!({
            "StartAt": window.at,
            "Duration": {"Value": hours, "Unit": "HOURS"},
        }),
    }
}

/// The same schedule as a clause quotes it back.
fn quoted_schedule(window: &Window, hours: i64, cron: Option<&str>) -> String {
    let printed = window.printed;
    let recurrence = cron.unwrap_or("null");
    format!(
        "AutoTuneMaintenanceSchedule(startAt={printed}, duration=Duration(value={hours}, \
         unit=HOURS), cronExpressionForRecurrence={recurrence})"
    )
}

/// A schedule carrying its instant and nothing else, and the same schedule as a clause quotes
/// it: the row that varies which members an element sets.
fn submitted_bare_schedule(window: &Window) -> Value {
    json!({"StartAt": window.at})
}

/// The bare schedule as a clause quotes it back: the two members it left unset are `null`.
fn quoted_bare_schedule(window: &Window) -> String {
    let printed = window.printed;
    format!(
        "AutoTuneMaintenanceSchedule(startAt={printed}, duration=null, \
         cronExpressionForRecurrence=null)"
    )
}

/// One row: the schedules a create carries and how a clause quotes them.
struct Row {
    case: &'static str,
    submitted: Vec<Value>,
    quoted: Vec<String>,
}

/// `count` schedules built by `build` from the instants of [`WINDOWS`], cycling through them.
fn windows<T>(count: usize, build: impl Fn(&Window, usize) -> T) -> Vec<T> {
    (0..count)
        .map(|index| build(&WINDOWS[index % WINDOWS.len()], index))
        .collect()
}

/// The rows: every one carries more schedules than the bound admits, and they differ in how
/// many, in which of an element's members are set, and in the values those members carry.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one window past the bound, each lasting an hour with no recurrence",
            submitted: windows(ADMITTED + 1, |window, _| {
                submitted_schedule(window, 1, None)
            }),
            quoted: windows(ADMITTED + 1, |window, _| quoted_schedule(window, 1, None)),
        },
        Row {
            case: "three windows past the bound, each lasting a different number of hours",
            submitted: windows(ADMITTED + 3, |window, index| {
                submitted_schedule(window, (index % 24 + 1) as i64, None)
            }),
            quoted: windows(ADMITTED + 3, |window, index| {
                quoted_schedule(window, (index % 24 + 1) as i64, None)
            }),
        },
        Row {
            case: "one window past the bound, every one carrying a cron recurrence",
            submitted: windows(ADMITTED + 1, |window, _| {
                submitted_schedule(window, 24, Some(EVERY_MONDAY))
            }),
            quoted: windows(ADMITTED + 1, |window, _| {
                quoted_schedule(window, 24, Some(EVERY_MONDAY))
            }),
        },
        Row {
            case: "one window past the bound, every third one carrying its instant alone",
            submitted: windows(ADMITTED + 1, |window, index| {
                if index % 3 == 0 {
                    submitted_bare_schedule(window)
                } else {
                    submitted_schedule(window, 2, None)
                }
            }),
            quoted: windows(ADMITTED + 1, |window, index| {
                if index % 3 == 0 {
                    quoted_bare_schedule(window)
                } else {
                    quoted_schedule(window, 2, None)
                }
            }),
        },
    ]
}

/// The create a row submits: the smallest domain the bound is reached through, with the
/// schedules under test.
fn create_body(name: &str, schedules: &[Value]) -> Value {
    json!({
        "DomainName": name,
        "ElasticsearchVersion": "7.10",
        "ElasticsearchClusterConfig": {"InstanceType": "t3.small.elasticsearch", "InstanceCount": 1},
        "EBSOptions": {"EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 20},
        "AutoTuneOptions": {"DesiredState": "DISABLED", "MaintenanceSchedules": schedules},
    })
}

/// One create, through a router of its own.
async fn create(body: &Value) -> Answer {
    let router = router();
    call_in(&router, REGION, "POST", CREATE, Some(body)).await
}

/// RULE: the clause refusing a `MaintenanceSchedules` list longer than the bound quotes the
/// list the request carried, element for element, in the printed structure form.
#[tokio::test]
async fn a_collection_of_structures_is_quoted_element_for_element() {
    for Row {
        case,
        submitted,
        quoted,
    } in rows()
    {
        let answer = create(&create_body("autotune-probe", &submitted)).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400, got {} {}",
            answer.status, answer.body
        );
        assert!(
            answer.error_type.contains("ValidationException"),
            "case {case:?}: expected ValidationException, got {:?} / {}",
            answer.error_type,
            answer.body
        );
        let expected = format!(
            "1 validation error detected: Value '[{}]' at 'autoTuneOptions.maintenanceSchedules' \
             failed to satisfy constraint: Member must have length less than or equal to \
             {ADMITTED}",
            quoted.join(", ")
        );
        let message = answer.text(case, "/message");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// RULE, the other half: a collection the bound ADMITS is carried past the boundary and
/// stored whole, so the refusal is a precedence and not a replacement — and the create it
/// refused leaves no domain behind.
#[tokio::test]
async fn the_bound_admits_a_full_collection_and_the_refusal_stores_nothing() {
    let router = router();
    let submitted: Vec<Value> = windows(ADMITTED, |window, index| {
        submitted_schedule(window, (index % 24 + 1) as i64, None)
    });

    let refused = call_in(
        &router,
        REGION,
        "POST",
        CREATE,
        Some(&create_body(
            "autotune-refused",
            &windows(ADMITTED + 1, |window, _| {
                submitted_schedule(window, 1, None)
            }),
        )),
    )
    .await;
    assert_eq!(
        refused.status, 400,
        "the over-long create is refused, got {} {}",
        refused.status, refused.body
    );
    let absent = call_in(
        &router,
        REGION,
        "GET",
        "/2015-01-01/es/domain/autotune-refused",
        None,
    )
    .await;
    assert_eq!(
        absent.status, 404,
        "a refused create stores no domain, got {} {}",
        absent.status, absent.body
    );
    assert_eq!(
        absent.text("the refused domain", "/message"),
        "Domain not found: autotune-refused",
        "a refused create stores no domain, got {}",
        absent.body
    );

    let created = call_in(
        &router,
        REGION,
        "POST",
        CREATE,
        Some(&create_body("autotune-admitted", &submitted)),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "a collection the bound admits is served, got {} {}",
        created.status, created.body
    );

    let config = call_in(
        &router,
        REGION,
        "GET",
        "/2015-01-01/es/domain/autotune-admitted/config",
        None,
    )
    .await;
    let stored = config
        .at(
            "the stored schedules",
            "/DomainConfig/AutoTuneOptions/Options/MaintenanceSchedules",
        )
        .as_array()
        .unwrap_or_else(|| panic!("the stored schedules are a list, got {}", config.body))
        .clone();
    assert_eq!(
        stored.len(),
        ADMITTED,
        "every admitted window is stored, got {} of them",
        stored.len()
    );
    for (index, (held, sent)) in stored.iter().zip(submitted.iter()).enumerate() {
        assert_eq!(
            held.pointer("/StartAt").and_then(Value::as_f64),
            sent.pointer("/StartAt").and_then(Value::as_i64).map(|at| at as f64),
            "window {index}: the stored instant is the one created with, got {held}"
        );
        assert_eq!(
            held.pointer("/Duration"),
            sent.pointer("/Duration"),
            "window {index}: the stored duration is the one created with, got {held}"
        );
    }
}

/// RULE: a domain created with a full `MaintenanceSchedules` list settles like any other —
/// the clock alone carries it out of `Processing`, and a caller polling for that sees it.
/// Created under the name a refused create has already used, which is the order a client
/// retrying a trimmed list calls these in.
#[tokio::test]
async fn a_domain_created_with_a_full_collection_settles() {
    let router = router();
    let refused = call_in(
        &router,
        REGION,
        "POST",
        CREATE,
        Some(&create_body(
            "autotune-settling",
            &windows(ADMITTED + 1, |window, _| {
                submitted_schedule(window, 1, None)
            }),
        )),
    )
    .await;
    assert_eq!(
        refused.status, 400,
        "the over-long create is refused, got {} {}",
        refused.status, refused.body
    );
    let submitted: Vec<Value> = windows(ADMITTED, |window, _| submitted_schedule(window, 1, None));
    let created = call_in(
        &router,
        REGION,
        "POST",
        CREATE,
        Some(&create_body("autotune-settling", &submitted)),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the create is served, got {} {}",
        created.status, created.body
    );
    assert_eq!(
        created.at("the create", "/DomainStatus/Processing"),
        &json!(true),
        "a freshly created domain is still Processing, got {}",
        created.body
    );

    // Wait for the CONDITION, looking again until the clock has made the transition due.
    let mut polls = 0;
    let settled = loop {
        let read = call_in(
            &router,
            REGION,
            "GET",
            "/2015-01-01/es/domain/autotune-settling",
            None,
        )
        .await;
        if read.at("the poll", "/DomainStatus/Processing") == &json!(false) {
            break read;
        }
        polls += 1;
        assert!(
            polls < 600,
            "the domain has not settled after {polls} polls, last answer {}",
            read.body
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    };
    assert_eq!(
        settled.at("the settled domain", "/DomainStatus/DomainProcessingStatus"),
        &json!("Active"),
        "a settled domain is Active, got {}",
        settled.body
    );
}
