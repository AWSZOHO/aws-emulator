// SPDX-License-Identifier: CC0-1.0

//! What a `DryRun` report of an ALREADY METERED hour is answered.
//!
//! `DryRun` governs one thing, the write: "Checks whether you have the permissions
//! required for the action, but does not make the request." Every answer a report takes
//! from the ledger as it already stands is a pure READ, so the mode cannot change it —
//! the record was stored before this request arrived, and nothing about it depends on
//! whether this call goes on to write.
//!
//! The rule driven here is therefore the token-less duplicate rule, stated with no
//! dry-run exception: usage may be reported once per (dimension, hour) — "The Timestamp
//! request parameter is rounded down to the hour and used to enforce this once-per-hour
//! rule for idempotency" — so a report of an hour already metered with the SAME quantity
//! replays the id stored for it and one naming a DIFFERENT quantity is the
//! `DuplicateRequestException` ("A metering record has already been emitted ... for the
//! given {usageDimension, timestamp} with a different usageQuantity. Quantities are
//! compared by value"), whether the report runs as a dry run or as the call that writes.
//!
//! The rows differ along what that generalises over — the quantity relation, which member
//! spells the quantity, where in the shared hour each report falls, the dimension, whether
//! the report splits its quantity into allocations — and each is sent in all three modes
//! the member admits (`true`, `false`, absent), which must agree.

use serde_json::{json, Value};

use service_com_amazonaws_marketplacemetering_awsmpmeteringservice::state::USAGE_BUCKET_SECS;

use super::*;

/// The answer the ledger owes a report of an hour it has already metered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    /// The stored `MeteringRecordId` comes back: the hour was metered with this very
    /// quantity.
    Replays,
    /// HTTP 400 `DuplicateRequestException`: the hour holds another quantity, and "You
    /// can't modify values after they're recorded".
    Duplicate,
}

/// One report: how far into the shared hour its `Timestamp` falls, the quantity members
/// that spell its quantity, and the allocations it splits that quantity into.
struct Report {
    at: i64,
    quantity: Value,
    allocations: Option<Value>,
}

impl Report {
    /// A report spelling `quantity` in the whole-number member and splitting nothing.
    fn whole(at: i64, quantity: i64) -> Self {
        Self {
            at,
            quantity: json!({"UsageQuantity": quantity}),
            allocations: None,
        }
    }
}

/// One row: the dimension it meters, the report that meters the hour for real, the report
/// re-sent in every mode afterwards, and the answer the ledger owes that second report.
struct Row {
    case: &'static str,
    dimension: &'static str,
    metered: Report,
    repeat: Report,
    answer: Answer,
}

/// The table. Every row meters one hour once and then re-reports that hour.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "another quantity at the very instant the hour was metered at",
            dimension: DIMENSIONS[0],
            metered: Report::whole(30, 5),
            repeat: Report::whole(30, 9),
            answer: Answer::Duplicate,
        },
        Row {
            case: "another quantity at the last second of the metered hour",
            dimension: DIMENSIONS[1],
            metered: Report::whole(0, 7),
            // The bucket is [start, start + 3600), so its last second is still in it.
            repeat: Report::whole(USAGE_BUCKET_SECS - 1, 1),
            answer: Answer::Duplicate,
        },
        Row {
            case: "another quantity spelled in the decimal member",
            dimension: DIMENSIONS[2],
            metered: Report::whole(120, 4),
            repeat: Report {
                at: 600,
                quantity: json!({"UsageQuantityAsDecimal": "4.500"}),
                allocations: None,
            },
            answer: Answer::Duplicate,
        },
        Row {
            case: "no usage at all, against an hour metered with usage",
            dimension: DIMENSIONS[0],
            metered: Report::whole(60, 3),
            // `UsageQuantity` is `range 0..2147483647`, so zero is a quantity like any
            // other — and a different one.
            repeat: Report::whole(61, 0),
            answer: Answer::Duplicate,
        },
        Row {
            case: "the stored quantity, repeated exactly",
            dimension: DIMENSIONS[0],
            metered: Report::whole(45, 11),
            repeat: Report::whole(45, 11),
            answer: Answer::Replays,
        },
        Row {
            case: "the stored quantity respelled as a decimal at another second of the hour",
            dimension: DIMENSIONS[1],
            metered: Report::whole(10, 17),
            repeat: Report {
                at: 2_000,
                quantity: json!({"UsageQuantityAsDecimal": "17.00"}),
                allocations: None,
            },
            answer: Answer::Replays,
        },
        Row {
            case: "no usage at all, against an hour metered with none",
            dimension: DIMENSIONS[2],
            metered: Report::whole(5, 0),
            repeat: Report::whole(3_000, 0),
            answer: Answer::Replays,
        },
        Row {
            case: "the stored quantity, split into allocations",
            dimension: DIMENSIONS[0],
            metered: Report::whole(90, 6),
            repeat: Report {
                at: 90,
                quantity: json!({"UsageQuantity": 6}),
                allocations: Some(json!([
                    {"AllocatedUsageQuantity": 2, "Tags": [{"Key": "team", "Value": "blue"}]},
                    {"AllocatedUsageQuantity": 4, "Tags": [{"Key": "team", "Value": "green"}]}
                ])),
            },
            answer: Answer::Replays,
        },
    ]
}

/// The start of the hour before the current one: every instant in it is in the past and no
/// more than two hours old, which `MeterUsage`'s six-hour backdating window admits whatever
/// second of whatever hour the suite runs in.
fn metered_hour_start() -> i64 {
    let now = now_secs();
    now - now.rem_euclid(USAGE_BUCKET_SECS) - USAGE_BUCKET_SECS
}

/// The request one report sends, carrying NO `ClientToken` — the regime the once-per-hour
/// rule governs.
fn request_for(dimension: &str, report: &Report, hour_start: i64) -> Value {
    let mut body = meter_usage_request(dimension, hour_start + report.at, &report.quantity);
    if let Some(allocations) = &report.allocations {
        body["UsageAllocations"] = allocations.clone();
    }
    body
}

/// How one mode spells itself on the wire: `DryRun: true`, `DryRun: false`, or the member
/// left out ("Defaults to `false` if not specified").
const MODES: &[(&str, Option<bool>)] = &[
    ("DryRun true", Some(true)),
    ("DryRun false", Some(false)),
    ("DryRun absent", None),
];

/// A report of an already metered hour takes the ledger's answer in EVERY mode: the dry run
/// is refused as a duplicate exactly where the report that writes is, and replays the
/// stored id exactly where that report does.
#[tokio::test]
async fn a_dry_run_of_a_metered_hour_takes_the_answer_the_ledger_already_holds() {
    for row in rows() {
        // A store of its own per row, so the hour is free when the row begins.
        let (router, engine) = seeded();
        let hour_start = metered_hour_start();

        let metered = request_for(row.dimension, &row.metered, hour_start);
        let first = ok_call(&router, "MeterUsage", &metered).await;
        let stored_id = metering_record_id(row.case, &first);
        let ledger = ledger_sizes(&engine);

        for (mode, dry_run) in MODES {
            let case = format!("{} ({mode})", row.case);
            let mut repeat = request_for(row.dimension, &row.repeat, hour_start);
            if let Some(dry_run) = dry_run {
                repeat["DryRun"] = json!(dry_run);
            }

            match row.answer {
                Answer::Duplicate => {
                    let (status, body) = call(&router, "MeterUsage", &repeat).await;
                    assert_eq!(
                        status, 400,
                        "case {case:?}: an hour metered with another quantity is refused \
                         with HTTP 400, got {status}: {body}"
                    );
                    assert!(
                        error_code(&body).contains("DuplicateRequestException"),
                        "case {case:?}: expected DuplicateRequestException, got {}",
                        error_code(&body)
                    );
                    assert!(
                        error_message(&body).contains(row.dimension),
                        "case {case:?}: the refusal names the dimension {:?}, got {:?}",
                        row.dimension,
                        error_message(&body)
                    );
                }
                Answer::Replays => {
                    let replay = ok_call(&router, "MeterUsage", &repeat).await;
                    assert_eq!(
                        metering_record_id(&case, &replay),
                        stored_id,
                        "case {case:?}: the hour's own quantity replays the stored id, \
                         got {replay}"
                    );
                }
            }

            // Neither answer is a write: the refusal stores nothing and the replay reports
            // the record the first call stored.
            let after = ledger_sizes(&engine);
            assert_eq!(
                after, ledger,
                "case {case:?}: the repeat must store nothing, ledger went from \
                 {ledger:?} to {after:?}"
            );
        }
    }
}

/// The OTHER regime is untouched by all this: a report carrying a `ClientToken` the ledger
/// has not seen is validated by that token alone — "The Timestamp request parameter is not
/// rounded down to the hour and is not used for duplicate validation" — so a dry run under
/// a fresh token is the success that wrote nothing however much the hour it reports holds,
/// whether or not it repeats the stored quantity.
#[tokio::test]
async fn a_dry_run_under_a_fresh_client_token_is_not_judged_against_the_hour() {
    // The rows differ along what the dry run says about the metered hour's quantity.
    let rows: &[(&str, i64)] = &[
        ("the quantity the hour was metered with", 5),
        ("another quantity for the metered hour", 9),
        ("no usage at all", 0),
    ];

    for (index, (case, quantity)) in rows.iter().enumerate() {
        let (router, engine) = seeded();
        let hour_start = metered_hour_start();

        let metered = request_for(DIMENSIONS[0], &Report::whole(30, 5), hour_start);
        ok_call(&router, "MeterUsage", &metered).await;
        let ledger = ledger_sizes(&engine);

        let token = format!("7c2be9d1-0000-4000-8000-{index:012}");
        let mut dry = meter_usage_request(
            DIMENSIONS[0],
            hour_start + 1_200,
            &json!({"UsageQuantity": quantity}),
        );
        dry["ClientToken"] = json!(token);
        dry["DryRun"] = json!(true);

        let answer = ok_call(&router, "MeterUsage", &dry).await;
        assert!(
            answer.get("MeteringRecordId").is_none(),
            "case {case:?}: a dry run stores no record, so it names no MeteringRecordId, \
             got {answer}"
        );
        let after = ledger_sizes(&engine);
        assert_eq!(
            after, ledger,
            "case {case:?}: the dry run must write nothing, ledger went from {ledger:?} \
             to {after:?}"
        );
        assert!(
            engine
                .state::<MeteringState>()
                .lock()
                .idempotency
                .get(&token)
                .is_none(),
            "case {case:?}: a dry run must leave its ClientToken unrecorded"
        );
    }
}

/// How much the ledger holds: the records and the de-duplication entries indexing them.
fn ledger_sizes(engine: &engine::InMemoryEngine) -> (usize, usize) {
    let state = engine.state::<MeteringState>();
    let state = state.lock();
    (state.metering_records.len(), state.dedup_index.len())
}
