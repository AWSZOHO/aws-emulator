// SPDX-License-Identifier: CC0-1.0

//! An occurrence stated at a local time the schedule's own ZONE SKIPS, driven over the real
//! `restJson1` front door on both operations that write a schedule.
//!
//! RULE: a `ScheduleExpression` names LOCAL times — "the timezone in which the scheduling
//! expression is evaluated" (`CreateSchedule$ScheduleExpressionTimezone`) — and a zone that
//! observes daylight-saving time skips one local hour a year: its clocks jump over it, so a
//! local time inside that hour names no instant there at all. A schedule whose every
//! occurrence inside its window names such a time would invoke its target never, so the write
//! is refused 400 `ValidationException` naming the expression, the window as the service
//! echoes it and the zone, and nothing is stored (an update leaves the stored schedule as it
//! was).
//!
//! The rows span the class rather than the one recorded pair: they differ along the ZONE
//! (three continents, so a northern-hemisphere March transition, a southern-hemisphere
//! October one, and a zone whose clocks jump at a different local hour), along which local
//! time the expression names (the skipped one, the next existing hour that day, the same
//! local time a day later), and along the zone the SAME expression is read in (the zone that
//! skips it, UTC, and no zone at all — the two that have every local time). Each row's own
//! data is proved against the zone rather than asserted: the suite checks with the IANA
//! database that the local time it calls skipped is skipped, and that the control is not.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire_harness::{account_id, call, error_code, error_message, scheduler_router};

/// The queue every schedule below targets, and the role it is invoked with. Both are only
/// SHAPED like resources: this router mounts neither SQS nor IAM, and what is under test is
/// the expression.
fn queue() -> String {
    format!("arn:aws:sqs:eu-west-2:{}:nightly", account_id())
}

fn role() -> String {
    format!("arn:aws:iam::{}:role/scheduled", account_id())
}

/// The year every transition below falls in, and a clock instant well before all of them,
/// which every write below states as its `StartDate` so the window opens before the
/// occurrence under test.
const TRANSITION_YEAR: u32 = 2027;
const WINDOW_OPENS: &str = "2027-01-02T07:30:00";

/// `StartDate` as the service echoes it in the refusal: UTC, to the minute.
const WINDOW_OPENS_ECHOED: &str = "2027-01-02T07:30";

/// One UTC instant as the epoch seconds a `timestamp` member carries on this protocol.
fn epoch_seconds(text: &str) -> f64 {
    let naive = chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S")
        .unwrap_or_else(|error| panic!("the suite's own instant {text:?} reads: {error}"));
    naive.and_utc().timestamp() as f64
}

/// One spring-forward transition of one zone.
struct Transition {
    case: &'static str,
    zone: &'static str,
    /// The local date its clocks jump on: month and day.
    date: (u32, u32),
    /// The local hour inside the hour it skips, and the minute every row names.
    skipped_hour: u32,
    minute: u32,
    /// The hour that day the zone DOES have, reached by the same minute an hour later.
    existing_hour: u32,
}

/// Transitions on three continents: the rule is every zone's, not one zone's.
const TRANSITIONS: &[Transition] = &[
    Transition {
        case: "a zone whose clocks jump 02:00 -> 03:00 in March",
        zone: "America/Los_Angeles",
        date: (3, 14),
        skipped_hour: 2,
        minute: 30,
        existing_hour: 3,
    },
    Transition {
        case: "a zone whose clocks jump 01:00 -> 02:00 in March",
        zone: "Europe/London",
        date: (3, 28),
        skipped_hour: 1,
        minute: 30,
        existing_hour: 2,
    },
    Transition {
        case: "a zone whose clocks jump 02:00 -> 03:00 in October",
        zone: "Australia/Sydney",
        date: (10, 3),
        skipped_hour: 2,
        minute: 30,
        existing_hour: 3,
    },
];

/// A `cron(...)` expression naming one local time of [`TRANSITION_YEAR`].
fn cron(minute: u32, hour: u32, day: u32, month: u32) -> String {
    format!("cron({minute} {hour} {day} {month} ? {TRANSITION_YEAR})")
}

/// Whether `zone` HAS the local time the fields name, read off the IANA database rather than
/// asserted by this suite.
fn zone_has_the_local_time(zone: &str, minute: u32, hour: u32, day: u32, month: u32) -> bool {
    let zone: chrono_tz::Tz = zone
        .parse()
        .unwrap_or_else(|_| panic!("the suite's own zone {zone:?} must be an IANA zone"));
    let naive = chrono::NaiveDate::from_ymd_opt(
        i32::try_from(TRANSITION_YEAR).unwrap_or_default(),
        month,
        day,
    )
    .and_then(|date| date.and_hms_opt(hour, minute, 0))
    .unwrap_or_else(|| panic!("the suite's own local time {year}-{month}-{day} {hour}:{minute} must be a date", year = TRANSITION_YEAR));
    chrono::TimeZone::from_local_datetime(&zone, &naive)
        .earliest()
        .is_some()
}

/// The sentence a write naming an occurrence its zone skips is refused with.
///
/// Spelled here rather than read from the implementation ON PURPOSE: a suite that took the
/// wording from what serves it would still pass if that wording moved.
fn expected_refusal(expression: &str, timezone: &str) -> String {
    format!(
        "The schedule expressions {expression}, with StartDate {WINDOW_OPENS_ECHOED} and EndDate \
         null, is invalid because the scheduled invocation does not exist in the '{timezone}' \
         time zone due to daylight-savings time."
    )
}

/// A write body stating `expression`, read in `timezone`, over a window opening at
/// [`WINDOW_OPENS`] and closing at nothing.
fn write_body(expression: &str, timezone: Option<&str>) -> Value {
    let mut body = json!({
        "ScheduleExpression": expression,
        "StartDate": epoch_seconds(WINDOW_OPENS),
        "FlexibleTimeWindow": { "Mode": "OFF" },
        // DISABLED: what is under test is what the write ACCEPTS, and nothing here watches
        // for an occurrence.
        "State": "DISABLED",
        "Target": { "Arn": queue(), "RoleArn": role() }
    });
    if let Some(timezone) = timezone {
        body["ScheduleExpressionTimezone"] = json!(timezone);
    }
    body
}

/// `POST /schedules/{name}`.
async fn create(router: &MultiServiceRouter, name: &str, body: Value) -> (u16, Value) {
    call(router, "POST", &format!("/schedules/{name}"), Some(body)).await
}

/// `PUT /schedules/{name}`.
async fn update(router: &MultiServiceRouter, name: &str, body: Value) -> (u16, Value) {
    call(router, "PUT", &format!("/schedules/{name}"), Some(body)).await
}

/// `GET /schedules/{name}`.
async fn read(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    call(router, "GET", &format!("/schedules/{name}"), None).await
}

/// One row of the table: the case, the expression, the zone it is read in, and the refusal the
/// rule says it earns.
struct Row {
    case: String,
    expression: String,
    timezone: Option<String>,
    refusal: Option<String>,
}

/// Every row, built from the transitions above: for each zone, the skipped local time (refused
/// there, accepted in a zone that has it), the next existing hour, and the same local time a
/// day later.
fn rows() -> Vec<Row> {
    let mut rows = Vec::new();
    for transition in TRANSITIONS {
        let (month, day) = transition.date;
        let (minute, hour) = (transition.minute, transition.skipped_hour);
        // The row's own data, proved against the zone: the local time it calls skipped is one
        // the zone does not have, and the control an hour later is one it does.
        assert!(
            !zone_has_the_local_time(transition.zone, minute, hour, day, month),
            "case {:?}: the suite's own local time must be one {} skips",
            transition.case,
            transition.zone
        );
        assert!(
            zone_has_the_local_time(transition.zone, minute, transition.existing_hour, day, month),
            "case {:?}: the suite's own control hour must be one {} has",
            transition.case,
            transition.zone
        );

        let skipped = cron(minute, hour, day, month);
        rows.push(Row {
            case: format!("{}: the skipped local time", transition.case),
            expression: skipped.clone(),
            timezone: Some(transition.zone.to_string()),
            refusal: Some(expected_refusal(&skipped, transition.zone)),
        });
        rows.push(Row {
            case: format!("{}: the same local time in UTC", transition.case),
            expression: skipped.clone(),
            timezone: Some("UTC".to_string()),
            refusal: None,
        });
        rows.push(Row {
            case: format!("{}: the same local time in no zone at all", transition.case),
            expression: skipped,
            timezone: None,
            refusal: None,
        });
        rows.push(Row {
            case: format!("{}: the next hour the zone has", transition.case),
            expression: cron(minute, transition.existing_hour, day, month),
            timezone: Some(transition.zone.to_string()),
            refusal: None,
        });
        rows.push(Row {
            case: format!("{}: the same local time a day later", transition.case),
            expression: cron(minute, hour, day + 1, month),
            timezone: Some(transition.zone.to_string()),
            refusal: None,
        });
    }
    rows
}

/// A refusal: the status, the code and the whole sentence.
fn assert_refusal(case: &str, operation: &str, status: u16, answer: &Value, expected: &str) {
    let message = error_message(answer);
    assert_eq!(
        (status, error_code(answer).as_str(), message.as_str()),
        (400, "ValidationException", expected),
        "case {case:?}: expected {operation} refused with {expected:?}, got {status} {answer}"
    );
}

/// Every row, through `CreateSchedule`: an expression naming only a local time its zone skips
/// is refused and stores nothing; the same expression wherever that local time exists is
/// stored and reads back carrying exactly the expression and zone it stated.
#[tokio::test]
async fn an_occurrence_in_a_skipped_local_hour_is_refused_on_create() {
    let router = scheduler_router();

    for (index, row) in rows().iter().enumerate() {
        let case = row.case.as_str();
        let name = format!("created-{index}");
        let (status, answer) = create(
            &router,
            &name,
            write_body(&row.expression, row.timezone.as_deref()),
        )
        .await;
        let (read_status, stored) = read(&router, &name).await;

        match row.refusal.as_deref() {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the local time exists, so the write must be accepted, got \
                     {status} {answer}"
                );
                assert_eq!(
                    (
                        read_status,
                        stored["ScheduleExpression"].as_str(),
                        stored["ScheduleExpressionTimezone"].as_str()
                    ),
                    (
                        200,
                        Some(row.expression.as_str()),
                        Some(row.timezone.as_deref().unwrap_or("UTC"))
                    ),
                    "case {case:?}: expected the schedule read back as written, got \
                     {read_status} {stored}"
                );
            }
            Some(expected) => {
                assert_refusal(case, "CreateSchedule", status, &answer, expected);
                assert_eq!(
                    (read_status, error_code(&stored).as_str()),
                    (404, "ResourceNotFoundException"),
                    "case {case:?}: a refused create must store nothing, got {read_status} \
                     {stored}"
                );
            }
        }
    }
}

/// Every row, through `UpdateSchedule`: an update cannot move a stored schedule onto an
/// expression a create would have refused, and the refused update leaves the stored expression
/// and zone exactly as they were.
#[tokio::test]
async fn an_occurrence_in_a_skipped_local_hour_is_refused_on_update() {
    let router = scheduler_router();
    let seeded_expression = "rate(1 day)";

    for (index, row) in rows().iter().enumerate() {
        let case = row.case.as_str();
        let name = format!("updated-{index}");
        let (status, answer) = create(&router, &name, write_body(seeded_expression, None)).await;
        assert_eq!(
            status, 200,
            "setup for case {case:?}: the seeded create must succeed, got {status} {answer}"
        );

        let (status, answer) = update(
            &router,
            &name,
            write_body(&row.expression, row.timezone.as_deref()),
        )
        .await;
        let (read_status, stored) = read(&router, &name).await;
        assert_eq!(
            read_status, 200,
            "case {case:?}: the seeded schedule must still be readable, got {read_status} \
             {stored}"
        );

        match row.refusal.as_deref() {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the local time exists, so the update must be applied, got \
                     {status} {answer}"
                );
                assert_eq!(
                    stored["ScheduleExpression"].as_str(),
                    Some(row.expression.as_str()),
                    "case {case:?}: expected the applied expression read back, got {stored}"
                );
            }
            Some(expected) => {
                assert_refusal(case, "UpdateSchedule", status, &answer, expected);
                assert_eq!(
                    stored["ScheduleExpression"].as_str(),
                    Some(seeded_expression),
                    "case {case:?}: a refused update must leave the stored expression alone, got \
                     {stored}"
                );
            }
        }
    }
}

/// The window is what the occurrences are judged inside: the same expression and zone is
/// refused while the window holds the occurrence, and left to the never-fires rule once the
/// window closes before it — and the sentence states the window the service holds.
#[tokio::test]
async fn the_window_the_occurrence_is_judged_inside_is_the_one_the_sentence_states() {
    let router = scheduler_router();
    let transition = &TRANSITIONS[0];
    let (month, day) = transition.date;
    let expression = cron(transition.minute, transition.skipped_hour, day, month);

    // The window the rows above state: open at its far end, so it holds the occurrence.
    let (status, answer) = create(
        &router,
        "open-window",
        write_body(&expression, Some(transition.zone)),
    )
    .await;
    assert_refusal(
        "a window open at its far end",
        "CreateSchedule",
        status,
        &answer,
        &expected_refusal(&expression, transition.zone),
    );

    // The same write with an EndDate, which the sentence echoes in place of the absent one.
    let mut bounded = write_body(&expression, Some(transition.zone));
    bounded["EndDate"] = json!(epoch_seconds("2027-12-31T00:00:00"));
    let (status, answer) = create(&router, "bounded-window", bounded).await;
    let expected = format!(
        "The schedule expressions {expression}, with StartDate {WINDOW_OPENS_ECHOED} and EndDate \
         2027-12-31T00:00, is invalid because the scheduled invocation does not exist in the \
         '{}' time zone due to daylight-savings time.",
        transition.zone
    );
    assert_refusal(
        "a window closing after the occurrence",
        "CreateSchedule",
        status,
        &answer,
        &expected,
    );

    // A window that closes BEFORE the occurrence holds none of them, so nothing about a
    // skipped local time is stated: whether such a window is refused at all is the
    // never-fires rule's question, and it is never answered in this sentence.
    let mut closed_early = write_body(&expression, Some(transition.zone));
    closed_early["EndDate"] = json!(epoch_seconds("2027-02-01T00:00:00"));
    let (status, answer) = create(&router, "closed-early", closed_early).await;
    let message = error_message(&answer);
    assert!(
        !message.contains("daylight-savings time"),
        "case {:?}: expected nothing stated about a skipped local time, got {status} {message:?}",
        "a window closing before the occurrence"
    );
}
