// SPDX-License-Identifier: CC0-1.0

//! `MeterUsage`'s TWO duplicate-validation regimes, and the `ClientToken` that selects
//! between them.
//!
//! The model states both and says which applies when. Reporting without a token is
//! validated by the instant reported — "The Timestamp request parameter is rounded down
//! to the hour and used to enforce this once-per-hour rule for idempotency". Reporting
//! WITH one is validated by that token alone — "The Timestamp request parameter is not
//! rounded down to the hour and is not used for duplicate validation. Requests with
//! duplicate Timestamps are aggregated as long as the ClientToken is unique."
//!
//! So the rule driven here is: a request carrying a `ClientToken` the ledger has not seen
//! meters usage of its own, however much the hour it reports already holds, while a
//! request carrying none still gets one report per (dimension, hour). The rows differ
//! along what that generalises over — how many reports share the hour, whether they
//! repeat each other's quantity or instant, which member spells the quantity, and whether
//! they carry allocations — rather than along the shape of any one recorded request.
//!
//! And a token the ledger HAS seen is compared against the request it stands for in that
//! request's normalized form — "For requests that are identical after the Timestamp is
//! rounded down, the API is idempotent and returns the metering record ID" — so the last
//! table here drives where in the hour an instant falls, which hour it falls in, the wire
//! order of a set-valued member, and which member spells a quantity.

use serde_json::{json, Value};

use service_com_amazonaws_marketplacemetering_awsmpmeteringservice::state::USAGE_BUCKET_SECS;

use super::*;

/// One report of a row: how far into the shared hour its `Timestamp` falls, the quantity
/// fragment that spells its quantity, and the allocations it splits that quantity into.
struct Report {
    /// Seconds into the hour the report's `Timestamp` names.
    at: i64,
    /// The quantity members, as [`meter_usage_request`] merges them.
    quantity: Value,
    /// `UsageAllocations`, for a report that splits its quantity.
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

/// One row: the dimension every report of the row meters, and the reports it sends into
/// one hour, in order.
struct Row {
    case: &'static str,
    dimension: &'static str,
    reports: Vec<Report>,
}

/// The reports-in-one-hour table. Every row sends more than one report into a SINGLE
/// hour, each under a `ClientToken` of its own, and differs from the others along what
/// the token regime generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a second report of the hour, with another quantity",
            dimension: DIMENSIONS[0],
            reports: vec![Report::whole(120, 10), Report::whole(1_800, 4)],
        },
        Row {
            case: "a second report repeating the first report's instant and quantity",
            dimension: DIMENSIONS[1],
            reports: vec![Report::whole(900, 7), Report::whole(900, 7)],
        },
        Row {
            case: "three reports spread across the hour",
            dimension: DIMENSIONS[2],
            // The last second of the hour is still in it: the bucket is [start, start+3600).
            reports: vec![
                Report::whole(0, 1),
                Report::whole(1_805, 2),
                Report::whole(3_599, 3),
            ],
        },
        Row {
            case: "the same quantity respelled in the decimal member at the same instant",
            dimension: DIMENSIONS[0],
            reports: vec![
                Report::whole(600, 5),
                Report {
                    at: 600,
                    quantity: json!({"UsageQuantityAsDecimal": "5.000"}),
                    allocations: None,
                },
            ],
        },
        Row {
            case: "reports that split their quantity into allocations",
            dimension: DIMENSIONS[1],
            reports: vec![
                Report {
                    at: 60,
                    quantity: json!({"UsageQuantity": 6}),
                    allocations: Some(json!([
                        {"AllocatedUsageQuantity": 2, "Tags": [{"Key": "team", "Value": "blue"}]},
                        {"AllocatedUsageQuantity": 4, "Tags": [{"Key": "team", "Value": "green"}]},
                    ])),
                },
                Report {
                    at: 180,
                    quantity: json!({"UsageQuantity": 6}),
                    allocations: Some(json!([
                        {"AllocatedUsageQuantity": 6, "Tags": [{"Key": "team", "Value": "blue"}]},
                    ])),
                },
            ],
        },
        Row {
            case: "reports of no usage at all",
            dimension: DIMENSIONS[2],
            // `UsageQuantity` is `range 0..2147483647`, so zero is a quantity like any other.
            reports: vec![Report::whole(10, 0), Report::whole(20, 0)],
        },
    ]
}

/// The start of the hour before the current one: every instant in it is in the past and
/// no more than two hours old, which `MeterUsage`'s six-hour backdating window admits
/// whatever second of whatever hour the suite runs in.
fn shared_hour_start() -> i64 {
    let now = now_secs();
    now - now.rem_euclid(USAGE_BUCKET_SECS) - USAGE_BUCKET_SECS
}

/// A fresh idempotency token — what the model requires of a caller reporting several
/// times in one hour, and what it notes the latest SDKs and CLI insert by themselves.
fn fresh_token(index: usize) -> String {
    format!("3f9ab1c4-0000-4000-8000-{index:012}")
}

/// The `MeterUsage` request one report sends, under its own `ClientToken`.
fn request_for(row: &Row, report: &Report, hour_start: i64, index: usize) -> Value {
    let mut body = meter_usage_request(row.dimension, hour_start + report.at, &report.quantity);
    body["ClientToken"] = json!(fresh_token(index));
    if let Some(allocations) = &report.allocations {
        body["UsageAllocations"] = allocations.clone();
    }
    body
}

/// A `ClientToken` the ledger has not seen meters usage of its own: every report of the
/// hour is stored under its own `MeteringRecordId`, none is refused as a duplicate, and
/// none collapses into an earlier record.
#[tokio::test]
async fn a_unique_client_token_meters_usage_the_reported_hour_already_holds() {
    for row in rows() {
        // A store of its own per row, so the hour is free when the row begins and the
        // ledger holds exactly what the row reported.
        let (router, engine) = seeded();
        let hour_start = shared_hour_start();
        let mut ids: Vec<String> = Vec::new();

        for (index, report) in row.reports.iter().enumerate() {
            let case = format!("{} (report {})", row.case, index + 1);
            let request = request_for(&row, report, hour_start, index);
            let answer = ok_call(&router, "MeterUsage", &request).await;
            let id = metering_record_id(&case, &answer);
            assert!(
                !ids.contains(&id),
                "case {case:?}: a report under a fresh ClientToken takes a record of its own, \
                 but it replayed {id} out of {ids:?}"
            );
            ids.push(id);
            assert_eq!(
                ledger_len(&engine),
                index + 1,
                "case {case:?}: every report so far is in the ledger, got {} record(s)",
                ledger_len(&engine)
            );
        }

        // What the ledger holds is what the row reported: one record per report, each with
        // the id the response named, the instant and quantity it carried — and all of them
        // in ONE hour, which is what makes the row about the regime at all.
        let state = engine.state::<MeteringState>();
        let state = state.lock();
        for (index, report) in row.reports.iter().enumerate() {
            let case = format!("{} (report {})", row.case, index + 1);
            let stored = &state.metering_records[index];
            assert_eq!(
                (
                    stored.metering_record_id.as_str(),
                    stored.dimension.as_str(),
                    stored.quantity,
                    stored.timestamp_secs,
                ),
                (
                    ids[index].as_str(),
                    row.dimension,
                    fragment_quantity(&report.quantity),
                    hour_start + report.at,
                ),
                "case {case:?}: the stored record must be the usage this report named, got \
                 {stored:?}"
            );
            assert_eq!(
                stored.timestamp_secs.div_euclid(USAGE_BUCKET_SECS),
                hour_start.div_euclid(USAGE_BUCKET_SECS),
                "case {case:?}: every report of the row falls in one hour, got {}",
                stored.timestamp_secs
            );
        }
    }
}

/// The other regime is untouched: a report carrying NO `ClientToken` is still validated
/// by the hour it reports, whichever regime wrote the record already there.
#[tokio::test]
async fn a_report_carrying_no_client_token_is_still_one_per_hour() {
    // The rows differ along what the token-less report says about the metered hour.
    let rows: &[(&str, i64, Option<&str>)] = &[
        (
            "the quantity the hour was metered with",
            9,
            None,
        ),
        (
            "another quantity for the metered hour",
            4,
            Some("DuplicateRequestException"),
        ),
    ];

    for (case, quantity, refusal) in rows {
        let (router, engine) = seeded();
        let hour_start = shared_hour_start();

        // The hour is metered first by a report that DOES carry a token.
        let mut metered = meter_usage_request(DIMENSIONS[0], hour_start + 30, &json!({"UsageQuantity": 9}));
        metered["ClientToken"] = json!(fresh_token(0));
        let first = ok_call(&router, "MeterUsage", &metered).await;
        let stored_id = metering_record_id(case, &first);

        let token_less =
            meter_usage_request(DIMENSIONS[0], hour_start + 2_400, &json!({"UsageQuantity": quantity}));
        match refusal {
            Some(code) => {
                expect_error(&router, case, "MeterUsage", &token_less, 400, code).await;
            }
            None => {
                let replay = ok_call(&router, "MeterUsage", &token_less).await;
                assert_eq!(
                    metering_record_id(case, &replay),
                    stored_id,
                    "case {case:?}: a token-less report of a metered hour replays its record, \
                     got {replay}"
                );
            }
        }
        assert_eq!(
            ledger_len(&engine),
            1,
            "case {case:?}: a token-less report meters nothing further in a metered hour, got {} \
             record(s)",
            ledger_len(&engine)
        );
    }
}

/// One row of the retry-identity table: the report a `ClientToken` is first seen on, and
/// the retry it is presented with.
struct RetryRow {
    case: &'static str,
    dimension: &'static str,
    /// The members the first report carries beside the product, dimension and instant.
    first: Value,
    /// Seconds into [`shared_hour_start`] the first report's `Timestamp` names.
    at: i64,
    /// The members the retry spells differently, merged over the first report. A member
    /// the patch names `null` is one the retry leaves out.
    patch: Value,
    /// Whether the retry is still a DIFFERENT report once the request is normalized — the
    /// instant taken as its hour, the quantity by value, the allocations as a set.
    conflicts: bool,
}

/// The retry-identity table. Every row reports once under a token of its own and then
/// retries under the same token, differing from the others along what the normalization
/// generalises over: where in the hour the instant falls (including both ends of the
/// bucket and one second past each), which hour it falls in, the wire order of the
/// allocation list and of the tags inside one allocation, which buckets the quantity is
/// split into, and which member spells a quantity.
fn retry_rows(hour_start: i64) -> Vec<RetryRow> {
    // Two allocations, named by their tags, splitting a quantity of 4.
    let split = json!([
        {"AllocatedUsageQuantity": 1, "Tags": [{"Key": "team", "Value": "blue"}]},
        {"AllocatedUsageQuantity": 3, "Tags": [{"Key": "team", "Value": "red"}]},
    ]);
    vec![
        RetryRow {
            case: "the instant re-stamped later in the hour it reported",
            dimension: DIMENSIONS[0],
            first: json!({"UsageQuantity": 10}),
            at: 120,
            patch: json!({"Timestamp": hour_start + 3_000}),
            conflicts: false,
        },
        RetryRow {
            case: "the instant re-stamped at the first second of that hour",
            dimension: DIMENSIONS[1],
            first: json!({"UsageQuantity": 7}),
            at: 1_500,
            patch: json!({"Timestamp": hour_start}),
            conflicts: false,
        },
        RetryRow {
            case: "the instant re-stamped at the last second of that hour",
            dimension: DIMENSIONS[2],
            first: json!({"UsageQuantity": 7}),
            at: 1_500,
            // The bucket is [start, start + 3600), so its last second is still in it.
            patch: json!({"Timestamp": hour_start + USAGE_BUCKET_SECS - 1}),
            conflicts: false,
        },
        RetryRow {
            case: "the instant one second before that hour",
            dimension: DIMENSIONS[0],
            first: json!({"UsageQuantity": 2}),
            at: 0,
            patch: json!({"Timestamp": hour_start - 1}),
            conflicts: true,
        },
        RetryRow {
            case: "the instant one second past that hour",
            dimension: DIMENSIONS[1],
            first: json!({"UsageQuantity": 2}),
            at: USAGE_BUCKET_SECS - 1,
            patch: json!({"Timestamp": hour_start + USAGE_BUCKET_SECS}),
            conflicts: true,
        },
        RetryRow {
            case: "the same second of a whole hour earlier",
            dimension: DIMENSIONS[2],
            first: json!({"UsageQuantity": 5}),
            at: 600,
            patch: json!({"Timestamp": hour_start - USAGE_BUCKET_SECS + 600}),
            conflicts: true,
        },
        RetryRow {
            case: "the same allocation buckets listed in reverse order",
            dimension: DIMENSIONS[0],
            first: json!({"UsageQuantity": 4, "UsageAllocations": split}),
            at: 240,
            patch: json!({"UsageAllocations": [
                {"AllocatedUsageQuantity": 3, "Tags": [{"Key": "team", "Value": "red"}]},
                {"AllocatedUsageQuantity": 1, "Tags": [{"Key": "team", "Value": "blue"}]},
            ]}),
            conflicts: false,
        },
        RetryRow {
            case: "the same three allocation buckets rotated",
            dimension: DIMENSIONS[1],
            first: json!({"UsageQuantity": 6, "UsageAllocations": [
                {"AllocatedUsageQuantity": 1, "Tags": [{"Key": "team", "Value": "blue"}]},
                {"AllocatedUsageQuantity": 2, "Tags": [{"Key": "team", "Value": "red"}]},
                {"AllocatedUsageQuantity": 3},
            ]}),
            at: 300,
            patch: json!({"UsageAllocations": [
                {"AllocatedUsageQuantity": 3},
                {"AllocatedUsageQuantity": 1, "Tags": [{"Key": "team", "Value": "blue"}]},
                {"AllocatedUsageQuantity": 2, "Tags": [{"Key": "team", "Value": "red"}]},
            ]}),
            conflicts: false,
        },
        RetryRow {
            case: "the tags of one allocation listed in another order",
            dimension: DIMENSIONS[2],
            first: json!({"UsageQuantity": 4, "UsageAllocations": [
                {"AllocatedUsageQuantity": 4, "Tags": [
                    {"Key": "team", "Value": "blue"},
                    {"Key": "env", "Value": "prod"},
                ]},
            ]}),
            at: 360,
            patch: json!({"UsageAllocations": [
                {"AllocatedUsageQuantity": 4, "Tags": [
                    {"Key": "env", "Value": "prod"},
                    {"Key": "team", "Value": "blue"},
                ]},
            ]}),
            conflicts: false,
        },
        RetryRow {
            case: "the same buckets holding each other's share",
            dimension: DIMENSIONS[0],
            first: json!({"UsageQuantity": 4, "UsageAllocations": split}),
            at: 420,
            patch: json!({"UsageAllocations": [
                {"AllocatedUsageQuantity": 3, "Tags": [{"Key": "team", "Value": "blue"}]},
                {"AllocatedUsageQuantity": 1, "Tags": [{"Key": "team", "Value": "red"}]},
            ]}),
            conflicts: true,
        },
        RetryRow {
            case: "the same quantity split into other buckets",
            dimension: DIMENSIONS[1],
            first: json!({"UsageQuantity": 4, "UsageAllocations": split}),
            at: 480,
            patch: json!({"UsageAllocations": [
                {"AllocatedUsageQuantity": 4, "Tags": [{"Key": "team", "Value": "blue"}]},
            ]}),
            conflicts: true,
        },
        RetryRow {
            case: "another quantity for the same hour",
            dimension: DIMENSIONS[2],
            first: json!({"UsageQuantity": 4}),
            at: 540,
            patch: json!({"UsageQuantity": 5}),
            conflicts: true,
        },
        RetryRow {
            case: "the quantity and its shares respelled in the decimal member",
            dimension: DIMENSIONS[0],
            first: json!({"UsageQuantity": 4, "UsageAllocations": split}),
            at: 600,
            patch: json!({
                "UsageQuantity": null,
                "UsageQuantityAsDecimal": "4.000",
                "UsageAllocations": [
                    {"AllocatedUsageQuantityAsDecimal": "1.0", "Tags": [{"Key": "team", "Value": "blue"}]},
                    {"AllocatedUsageQuantityAsDecimal": "3.00", "Tags": [{"Key": "team", "Value": "red"}]},
                ],
            }),
            conflicts: false,
        },
    ]
}

/// The retry a row sends: the first report with the row's members spelled differently.
/// A member the patch names `null` is one the retry leaves OUT, so a row can move a
/// quantity from one member of its pair to the other.
fn retried(first: &Value, patch: &Value) -> Value {
    let mut retry = first.clone();
    let members = retry.as_object_mut().expect("a request is a JSON object");
    for (member, value) in patch.as_object().expect("a patch is a JSON object") {
        if value.is_null() {
            members.remove(member);
        } else {
            members.insert(member.clone(), value.clone());
        }
    }
    retry
}

/// What a `ClientToken` stands for is the request in its NORMALIZED form: the instant it
/// reported taken as the hour it falls in — "For requests that are identical after the
/// Timestamp is rounded down, the API is idempotent and returns the metering record ID" —
/// the quantity by value, and the allocations as the set of tagged buckets they split it
/// into. A retry that is the same report after that normalization replays the stored
/// `MeteringRecordId`; only one that still differs is the 409
/// `IdempotencyConflictException`. Either way the retry writes nothing.
#[tokio::test]
async fn a_reused_client_token_is_compared_against_the_normalized_request() {
    let hour_start = shared_hour_start();

    for (index, row) in retry_rows(hour_start).iter().enumerate() {
        // A store of its own per row, so the row's own report is all the ledger holds.
        let (router, engine) = seeded();
        let case = row.case;

        let mut first = meter_usage_request(row.dimension, hour_start + row.at, &row.first);
        if let Some(allocations) = row.first.get("UsageAllocations") {
            first["UsageAllocations"] = allocations.clone();
        }
        first["ClientToken"] = json!(fresh_token(index));
        let stored = ok_call(&router, "MeterUsage", &first).await;
        let stored_id = metering_record_id(case, &stored);

        let retry = retried(&first, &row.patch);
        if row.conflicts {
            expect_error(
                &router,
                case,
                "MeterUsage",
                &retry,
                409,
                "IdempotencyConflictException",
            )
            .await;
        } else {
            let replay = ok_call(&router, "MeterUsage", &retry).await;
            assert_eq!(
                metering_record_id(case, &replay),
                stored_id,
                "case {case:?}: a retry identical after the Timestamp is rounded down replays \
                 {stored_id}, got {replay}"
            );
        }

        // Neither answer metered anything further, and the record the ledger holds is the
        // one the FIRST report stored — a replay reports it rather than re-metering it.
        assert_eq!(
            ledger_len(&engine),
            1,
            "case {case:?}: the retry must store no further record, got {} record(s)",
            ledger_len(&engine)
        );
        let state = engine.state::<MeteringState>();
        let state = state.lock();
        let only = &state.metering_records[0];
        assert_eq!(
            (only.metering_record_id.as_str(), only.timestamp_secs),
            (stored_id.as_str(), hour_start + row.at),
            "case {case:?}: the ledger still holds the first report's record, got {only:?}"
        );
    }
}

/// And a token is still a token: reusing one is judged against the usage it stands for,
/// not against the hour — a retry that reports other usage conflicts (HTTP 409) even
/// where the hour has room for the report, and a retry reporting the same usage replays
/// its record, the re-stamped instant of a client that retries with a fresh `now`
/// included.
#[tokio::test]
async fn a_reused_client_token_is_judged_against_the_usage_it_stands_for() {
    let (router, engine) = seeded();
    let hour_start = shared_hour_start();

    let request = {
        let mut body =
            meter_usage_request(DIMENSIONS[0], hour_start + 45, &json!({"UsageQuantity": 3}));
        body["ClientToken"] = json!(fresh_token(0));
        body
    };
    let first = ok_call(&router, "MeterUsage", &request).await;
    let stored_id = metering_record_id("the first report", &first);

    // The rows differ along what the retry changes about the usage reported.
    let rows: &[(&str, &str, Value)] = &[
        ("nothing changed", "replays", json!({})),
        (
            "another quantity in the same hour",
            "conflicts",
            json!({"UsageQuantity": 8}),
        ),
        (
            // Identical after the Timestamp is rounded down, so the same report.
            "another instant in the same hour",
            "replays",
            json!({"Timestamp": hour_start + 2_000}),
        ),
        (
            "an instant in another hour",
            "conflicts",
            json!({"Timestamp": hour_start + 45 - USAGE_BUCKET_SECS}),
        ),
    ];

    for (case, expectation, patch) in rows {
        let mut retry = request.clone();
        for (member, value) in patch.as_object().expect("a patch is a JSON object") {
            retry[member] = value.clone();
        }
        if *expectation == "conflicts" {
            expect_error(
                &router,
                case,
                "MeterUsage",
                &retry,
                409,
                "IdempotencyConflictException",
            )
            .await;
        } else {
            let replay = ok_call(&router, "MeterUsage", &retry).await;
            assert_eq!(
                metering_record_id(case, &replay),
                stored_id,
                "case {case:?}: a token seen before replays its stored record, got {replay}"
            );
        }
        assert_eq!(
            ledger_len(&engine),
            1,
            "case {case:?}: a reused token stores no further record, got {} record(s)",
            ledger_len(&engine)
        );
    }
}
