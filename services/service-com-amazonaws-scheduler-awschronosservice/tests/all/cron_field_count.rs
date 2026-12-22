// SPDX-License-Identifier: CC0-1.0

//! How many fields a `cron(...)` `ScheduleExpression` may state, on BOTH operations
//! that write a schedule, driven over the real `restJson1` front door.
//!
//! RULE: a `cron(...)` body states the five fields `minutes hours day-of-month month
//! day-of-week` and MAY state a sixth, `year` — "a `cron` expression consists of six
//! fields separated by white spaces: `(minutes hours day_of_month month day_of_week
//! year)`" (`smithy_query(query="doc", shape="CreateScheduleInput",
//! member="ScheduleExpression")`), the last of which is optional and stands at every
//! year when a body leaves it out. A body stating FIVE fields and its six-field twin
//! are therefore both schedules: each is accepted, stored verbatim (a five-field body
//! is not rewritten into its six-field reading) and names the same instants. Only a
//! field count OUTSIDE five-or-six states no schedule, and is refused 400
//! `ValidationException` with the malformed-expression sentence `Invalid Schedule
//! Expression <expression>.`
//!
//! The rows are a TABLE over the field COUNT — every count from none up to two past
//! the sixth field, with the bodies at the published bounds written in several forms
//! — rather than one recorded expression; the day fields are left in a legal
//! arrangement throughout, so a row's answer is about its count alone.

use service_com_amazonaws_scheduler_awschronosservice::state::Occurrences;
use smithy_server_runtime::MultiServiceRouter;
use std::time::{Duration, SystemTime};

use crate::wire_harness::{call, error_code, error_message, scheduler_router};

/// The target every row shares: this suite is about the schedule's expression, and
/// this router mounts no IAM for a role to be resolved against.
fn target() -> serde_json::Value {
    serde_json::json!({
        "Arn": "arn:aws:sqs:eu-west-2:000000000000:q",
        "RoleArn": "arn:aws:iam::000000000000:role/r"
    })
}

/// The expression a seeded schedule carries, which a refused update must leave on it.
const SEEDED_EXPRESSION: &str = "rate(5 minutes)";

/// A write body stating `expression`.
fn body(expression: &str) -> serde_json::Value {
    serde_json::json!({
        "ScheduleExpression": expression,
        "FlexibleTimeWindow": { "Mode": "OFF" },
        "Target": target()
    })
}

/// One row: how many fields the body states, the body itself, and whether the count
/// is one the format documents.
struct Row {
    case: &'static str,
    expression: &'static str,
    fields: usize,
    accepted: bool,
}

/// Every count from none to two past the last documented field, with the two counts
/// the format admits written in several forms each — the shared grammar's values, a
/// named weekday, every-value wildcards and the service's own `L` dialect — so the
/// accepted counts are not pinned on one spelling.
const ROWS: &[Row] = &[
    Row {
        case: "no fields at all",
        expression: "cron()",
        fields: 0,
        accepted: false,
    },
    Row {
        case: "minutes only",
        expression: "cron(0)",
        fields: 1,
        accepted: false,
    },
    Row {
        case: "minutes and hours",
        expression: "cron(0 12)",
        fields: 2,
        accepted: false,
    },
    Row {
        case: "up to the day of the month",
        expression: "cron(0 12 1)",
        fields: 3,
        accepted: false,
    },
    // One field short of the fewest the format admits: the day-of-week is missing.
    Row {
        case: "one field short of the first documented count",
        expression: "cron(0 12 1 *)",
        fields: 4,
        accepted: false,
    },
    // The fewest fields the format admits: the five that come before the year.
    Row {
        case: "five fields, a day of the month",
        expression: "cron(0 12 1 * ?)",
        fields: 5,
        accepted: true,
    },
    Row {
        case: "five fields, a day of the year",
        expression: "cron(42 2 17 12 ?)",
        fields: 5,
        accepted: true,
    },
    Row {
        case: "five fields, a named weekday",
        expression: "cron(15 9 ? * MON)",
        fields: 5,
        accepted: true,
    },
    Row {
        case: "five fields, one weekday of one month",
        expression: "cron(30 14 ? 6 FRI)",
        fields: 5,
        accepted: true,
    },
    Row {
        case: "five fields, every value",
        expression: "cron(* * * * ?)",
        fields: 5,
        accepted: true,
    },
    Row {
        case: "five fields in the service's own dialect",
        expression: "cron(0 12 L * ?)",
        fields: 5,
        accepted: true,
    },
    // The most fields the format admits: the five above plus the year.
    Row {
        case: "six fields, every year",
        expression: "cron(0 12 1 * ? *)",
        fields: 6,
        accepted: true,
    },
    Row {
        case: "six fields, one year",
        expression: "cron(42 2 17 12 ? 2030)",
        fields: 6,
        accepted: true,
    },
    Row {
        case: "six fields, a range of years",
        expression: "cron(15 9 ? * MON 2030-2099)",
        fields: 6,
        accepted: true,
    },
    // One field past the last the format documents, which is a field it does not have.
    Row {
        case: "one field past the last documented count",
        expression: "cron(42 2 17 12 ? 2030 *)",
        fields: 7,
        accepted: false,
    },
    Row {
        case: "seven fields, a seconds field prepended",
        expression: "cron(0 0 12 1 * ? *)",
        fields: 7,
        accepted: false,
    },
    Row {
        case: "two fields past the last documented count",
        expression: "cron(0 12 1 * ? * * *)",
        fields: 8,
        accepted: false,
    },
];

/// The message a refused row is answered with.
fn malformed(expression: &str) -> String {
    format!("Invalid Schedule Expression {expression}.")
}

/// Create the schedule the rows' updates are applied to, and answer its name.
async fn seeded(router: &MultiServiceRouter, name: &str) -> String {
    let (status, answer) = call(
        router,
        "POST",
        &format!("/schedules/{name}"),
        Some(body(SEEDED_EXPRESSION)),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateSchedule {name} must succeed, got {status} {answer}"
    );
    name.to_string()
}

/// Every row's body states the number of fields the row claims, so a row cannot
/// silently test a count other than the one it stands for.
#[test]
fn every_row_states_the_field_count_it_claims() {
    for row in ROWS {
        let body = row
            .expression
            .strip_prefix("cron(")
            .and_then(|rest| rest.strip_suffix(')'))
            .unwrap_or_else(|| panic!("case {:?}: the row states a cron body", row.case));
        let counted = body.split_whitespace().count();
        assert_eq!(
            counted, row.fields,
            "case {:?}: expected {} fields, the body states {counted}",
            row.case, row.fields
        );
    }
}

#[tokio::test]
async fn only_a_cron_body_of_five_or_six_fields_states_a_schedule() {
    let router = scheduler_router();
    let held = seeded(&router, "held.schedule").await;

    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("created-{index}");
        let (status, answer) = call(
            &router,
            "POST",
            &format!("/schedules/{name}"),
            Some(body(row.expression)),
        )
        .await;
        let (read_status, read) = call(&router, "GET", &format!("/schedules/{name}"), None).await;
        if row.accepted {
            assert_eq!(
                status, 200,
                "case {:?}: CreateSchedule must accept a body of {} fields, got {status} {answer}",
                row.case, row.fields
            );
            assert_eq!(
                read_status, 200,
                "case {:?}: the schedule must be persisted, got {read_status} {read}",
                row.case
            );
            // Stored VERBATIM: the year a five-field body leaves out is filled in
            // only where the instants are read, never in what the service reports.
            assert_eq!(
                read.get("ScheduleExpression")
                    .and_then(serde_json::Value::as_str),
                Some(row.expression),
                "case {:?}: the expression must round-trip unchanged, got {read}",
                row.case
            );
        } else {
            let expected = malformed(row.expression);
            assert_eq!(
                (status, error_code(&answer).as_str()),
                (400, "ValidationException"),
                "case {:?}: CreateSchedule must refuse a body of {} fields 400 \
                 ValidationException, got {status} {answer}",
                row.case,
                row.fields
            );
            assert_eq!(
                error_message(&answer),
                expected,
                "case {:?}: expected the message {expected:?}, got {:?}",
                row.case,
                error_message(&answer)
            );
            assert_eq!(
                (read_status, error_code(&read).as_str()),
                (404, "ResourceNotFoundException"),
                "case {:?}: a refused create persists nothing, got {read_status} {read}",
                row.case
            );
            assert_eq!(
                error_message(&read),
                format!("Schedule {name} does not exist."),
                "case {:?}: expected the missing-schedule sentence, got {:?}",
                row.case,
                error_message(&read)
            );
        }

        // The same rule on the other write path, against a schedule that exists.
        let (status, answer) = call(
            &router,
            "PUT",
            &format!("/schedules/{held}"),
            Some(body(row.expression)),
        )
        .await;
        let (_, held_read) = call(&router, "GET", &format!("/schedules/{held}"), None).await;
        let stored = held_read
            .get("ScheduleExpression")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        if row.accepted {
            assert_eq!(
                status, 200,
                "case {:?}: UpdateSchedule must accept a body of {} fields, got {status} {answer}",
                row.case, row.fields
            );
            assert_eq!(
                stored, row.expression,
                "case {:?}: an accepted update must be applied, got {held_read}",
                row.case
            );
            // Put the held schedule back as the next row expects to find it.
            let (status, answer) = call(
                &router,
                "PUT",
                &format!("/schedules/{held}"),
                Some(body(SEEDED_EXPRESSION)),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?}: restoring the held schedule, got {status} {answer}",
                row.case
            );
        } else {
            let expected = malformed(row.expression);
            assert_eq!(
                (status, error_code(&answer).as_str()),
                (400, "ValidationException"),
                "case {:?}: UpdateSchedule must refuse a body of {} fields 400 \
                 ValidationException, got {status} {answer}",
                row.case,
                row.fields
            );
            assert_eq!(
                error_message(&answer),
                expected,
                "case {:?}: expected the message {expected:?} from the update too, got {:?}",
                row.case,
                error_message(&answer)
            );
            assert_eq!(
                stored, SEEDED_EXPRESSION,
                "case {:?}: a refused update changes nothing, got {held_read}",
                row.case
            );
        }
    }
}

/// A five-field body and its six-field twin — the same five fields with the year
/// standing at every year — name the SAME instants, so a schedule built on the
/// shorter form invokes its target at the occurrences the longer form does.
///
/// The pairs differ along which day field states the day, along named and numeric
/// values and along the wildcards, and each pair is walked over several successive
/// occurrences rather than one.
#[tokio::test]
async fn a_five_field_body_names_the_instants_its_six_field_twin_does() {
    // (case, the five-field body, its six-field twin)
    let pairs: [(&str, &str, &str); 5] = [
        ("every minute", "cron(* * * * ?)", "cron(* * * * ? *)"),
        (
            "one day of the month",
            "cron(0 12 1 * ?)",
            "cron(0 12 1 * ? *)",
        ),
        (
            "one day of one month",
            "cron(42 2 17 12 ?)",
            "cron(42 2 17 12 ? *)",
        ),
        (
            "a named weekday",
            "cron(15 9 ? * MON)",
            "cron(15 9 ? * MON *)",
        ),
        (
            "one weekday of one month",
            "cron(30 14 ? 6 FRI)",
            "cron(30 14 ? 6 FRI *)",
        ),
    ];
    // 2030-01-01T00:00:00Z, the reading the walks below start from.
    let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_893_456_000);

    for (case, five, six) in pairs {
        let shorter = Occurrences::parse(five, None)
            .unwrap_or_else(|| panic!("case {case:?}: {five} names occurrences"));
        let longer = Occurrences::parse(six, None)
            .unwrap_or_else(|| panic!("case {case:?}: {six} names occurrences"));
        let mut from = start;
        for step in 0..3 {
            let next = shorter.next_after(from);
            let twin = longer.next_after(from);
            assert_eq!(
                next, twin,
                "case {case:?}: occurrence {step} of {five} must be the one {six} names, got \
                 {next:?} against {twin:?}"
            );
            from = next.unwrap_or_else(|| {
                panic!("case {case:?}: {five} names occurrence {step} after the start")
            });
        }
    }
}
