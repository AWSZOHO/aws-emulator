// SPDX-License-Identifier: CC0-1.0

//! What makes one `BatchMeterUsage` record a repeat of another: the TIME it reports.
//!
//! `UsageRecord` is "a quantity of usage for a given product, customer, dimension and
//! time", and the status this operation answers a repeat with is defined by that same
//! time — `UsageRecordResult$Status`: "DuplicateRecord- Indicates that the UsageRecord
//! was invalid and not honored. A previously metered UsageRecord had the same customer,
//! dimension, and time, but a different quantity." So the rule driven here is: two
//! records for one buyer and dimension are the same record only when they report the same
//! INSTANT — a second record at any other instant is usage of its own and is metered,
//! which is what "usage records should be submitted in quick succession following a
//! recorded event" asks of this operation.
//!
//! `MeterUsage`'s "The Timestamp request parameter is rounded down to the hour" is that
//! operation's own rule and is driven by the sibling suite; nothing rounds a record of
//! this one, so the rows below differ along where inside ONE hour each of the two
//! instants falls (the same second, a second apart, half an hour apart, the two ends of
//! the hour, the second record backdated) and, for the instants that repeat, along the
//! quantity the repeat reports.

use serde_json::{json, Value};

use service_com_amazonaws_marketplacemetering_awsmpmeteringservice::state::USAGE_BUCKET_SECS;

use super::*;

/// One row: where in the shared hour each of the two records falls, the quantity the second
/// reports, and what it must be answered.
///
/// What it must be answered is the parent suite's own vocabulary for a second call against a
/// metered key ([`SecondCall`], reached through `use super::*`), so the two de-duplication tables
/// cannot drift on what the three outcomes are.
struct TimeRow {
    case: &'static str,
    /// Seconds into [`shared_hour_start`] the FIRST record's `Timestamp` names.
    first_at: i64,
    /// The same for the second record; negative names an instant before that hour.
    second_at: i64,
    second_quantity: i32,
    expected: SecondCall,
}

/// The start of the hour before the current one: every instant in it is in the past and
/// no more than two hours old, which this operation's 24-hour backdating window admits
/// whatever second of whatever hour the suite runs in.
fn shared_hour_start() -> i64 {
    let now = now_secs();
    now - now.rem_euclid(USAGE_BUCKET_SECS) - USAGE_BUCKET_SECS
}

/// One `BatchMeterUsage` request reporting one record for one buyer, named by its account
/// id, against the seeded product.
fn request_at(timestamp: i64, quantity: i32) -> Value {
    let mut record = record_naming(timestamp, None, Some(CUSTOMER_BY_ACCOUNT), DIMENSIONS[0]);
    record["Quantity"] = json!(quantity);
    json!({"ProductCode": PRODUCT, "UsageRecords": [record]})
}

/// The rows differ along what the rule generalises over: the distance between the two
/// reported instants (zero, one second, half an hour, a whole hour band), their order in
/// time, where in the hour each falls, and whether the repeat reports the quantity the
/// stored record was metered with.
fn time_rows() -> Vec<TimeRow> {
    vec![
        TimeRow {
            case: "the same instant, another quantity",
            first_at: 600,
            second_at: 600,
            second_quantity: 9,
            expected: SecondCall::IsADuplicateRecord,
        },
        TimeRow {
            case: "the same instant, the quantity it was metered with",
            first_at: 600,
            second_at: 600,
            second_quantity: 5,
            expected: SecondCall::ReplaysTheStoredRecord,
        },
        TimeRow {
            case: "one second later in the same hour, another quantity",
            first_at: 600,
            second_at: 601,
            second_quantity: 9,
            expected: SecondCall::IsMeteredOnItsOwn,
        },
        TimeRow {
            case: "one second later in the same hour, the same quantity",
            first_at: 600,
            second_at: 601,
            second_quantity: 5,
            expected: SecondCall::IsMeteredOnItsOwn,
        },
        TimeRow {
            case: "half an hour later in the same hour, another quantity",
            first_at: 5,
            second_at: 1_805,
            second_quantity: 9,
            expected: SecondCall::IsMeteredOnItsOwn,
        },
        TimeRow {
            case: "the first and the last second of one hour",
            first_at: 0,
            // The hour is [start, start + USAGE_BUCKET_SECS), so its last second is in it.
            second_at: USAGE_BUCKET_SECS - 1,
            second_quantity: 5,
            expected: SecondCall::IsMeteredOnItsOwn,
        },
        TimeRow {
            case: "one second EARLIER in the same hour, another quantity",
            first_at: 600,
            second_at: 599,
            second_quantity: 9,
            expected: SecondCall::IsMeteredOnItsOwn,
        },
        TimeRow {
            case: "an instant in the hour before, another quantity",
            first_at: 600,
            second_at: -60,
            second_quantity: 9,
            expected: SecondCall::IsMeteredOnItsOwn,
        },
    ]
}

/// The quantity the first record of every row reports.
const METERED_QUANTITY: i32 = 5;

/// A record is a repeat of a previously metered one only when it reports the SAME instant:
/// at that instant the same quantity replays the stored `MeteringRecordId` and another
/// quantity is `DuplicateRecord`, while a record at ANY other instant — a second later, or
/// half an hour, inside one hour or not — is metered on its own and lands in the ledger
/// with the usage it reported.
#[tokio::test]
async fn batch_meter_usage_de_duplicates_records_on_the_instant_they_report() {
    for row in time_rows() {
        let case = row.case;
        // A store of its own per row, so each row's two records are the only usage in the
        // ledger and nothing has metered their instants when the row begins.
        let (router, engine) = seeded();
        let hour_start = shared_hour_start();
        let first_secs = hour_start + row.first_at;
        let second_secs = hour_start + row.second_at;

        let first = ok_call(
            &router,
            "BatchMeterUsage",
            &request_at(first_secs, METERED_QUANTITY),
        )
        .await;
        let first_result = &first["Results"][0];
        assert_eq!(
            first_result.get("Status").and_then(Value::as_str),
            Some("Success"),
            "case {case:?}: the first record must be honored, got {first}"
        );
        let first_id = metering_record_id_of(case, first_result);

        let second = ok_call(
            &router,
            "BatchMeterUsage",
            &request_at(second_secs, row.second_quantity),
        )
        .await;
        let second_result = &second["Results"][0];
        let answered = second_result.get("Status").and_then(Value::as_str);

        match row.expected {
            SecondCall::ReplaysTheStoredRecord => {
                assert_eq!(
                    answered,
                    Some("Success"),
                    "case {case:?}: a record repeating a metered instant with the same quantity \
                     is honored, got {second}"
                );
                assert_eq!(
                    metering_record_id_of(case, second_result),
                    first_id,
                    "case {case:?}: the repeat replays the stored MeteringRecordId {first_id}, \
                     got {second}"
                );
            }
            SecondCall::IsADuplicateRecord => {
                assert_eq!(
                    answered,
                    Some("DuplicateRecord"),
                    "case {case:?}: a previously metered record with the same customer, \
                     dimension and time but another quantity is DuplicateRecord, got {second}"
                );
                assert!(
                    second_result.get("MeteringRecordId").is_none(),
                    "case {case:?}: an unhonored record reports no MeteringRecordId, got \
                     {second_result}"
                );
            }
            SecondCall::IsMeteredOnItsOwn => {
                assert_eq!(
                    answered,
                    Some("Success"),
                    "case {case:?}: a record reporting an instant the ledger holds no usage for \
                     is honored, got {second}"
                );
                assert_ne!(
                    metering_record_id_of(case, second_result),
                    first_id,
                    "case {case:?}: a record of its own takes a fresh MeteringRecordId, got \
                     {second}"
                );
            }
        }

        // What the ledger holds is what the API reported: the second record's usage is
        // stored at the instant and quantity it named wherever it was metered on its own,
        // and the metered instant keeps its own quantity wherever it was not.
        let expected_ledger: Vec<(i64, Quantity)> = match row.expected {
            SecondCall::IsMeteredOnItsOwn => vec![
                (first_secs, Quantity::from_whole(METERED_QUANTITY)),
                (second_secs, Quantity::from_whole(row.second_quantity)),
            ],
            _ => vec![(first_secs, Quantity::from_whole(METERED_QUANTITY))],
        };
        let state = engine.state::<MeteringState>();
        let state = state.lock();
        let stored: Vec<(i64, Quantity)> = state
            .metering_records
            .iter()
            .map(|record| (record.timestamp_secs, record.quantity))
            .collect();
        assert_eq!(
            stored, expected_ledger,
            "case {case:?}: expected the ledger to hold {expected_ledger:?}, got {stored:?}"
        );
    }
}

/// One batch is judged record by record on the same rule: records spread across one hour
/// are each metered, and a record repeating an instant the batch itself just metered with
/// another quantity is the one `DuplicateRecord` among them.
#[tokio::test]
async fn one_batch_meters_every_instant_it_reports_once() {
    let (router, engine) = seeded();
    let hour_start = shared_hour_start();

    // Four instants spread over one hour, each with a quantity of its own, and a fifth
    // record repeating the second instant with another quantity.
    let spread: &[(i64, i32)] = &[
        (0, 1),
        (30, 2),
        (1_800, 3),
        (USAGE_BUCKET_SECS - 1, 4),
    ];
    let mut records: Vec<Value> = spread
        .iter()
        .map(|(at, quantity)| {
            let mut record = record_naming(
                hour_start + at,
                None,
                Some(CUSTOMER_BY_ACCOUNT),
                DIMENSIONS[0],
            );
            record["Quantity"] = json!(quantity);
            record
        })
        .collect();
    let mut repeat = record_naming(
        hour_start + 30,
        None,
        Some(CUSTOMER_BY_ACCOUNT),
        DIMENSIONS[0],
    );
    repeat["Quantity"] = json!(9);
    records.push(repeat);

    let answer = ok_call(
        &router,
        "BatchMeterUsage",
        &json!({"ProductCode": PRODUCT, "UsageRecords": records}),
    )
    .await;
    let results = answer["Results"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a Results list, got {answer}"));
    assert_eq!(
        results.len(),
        spread.len() + 1,
        "one result per submitted record, got {answer}"
    );

    let mut ids: Vec<String> = Vec::new();
    for (index, (at, _)) in spread.iter().enumerate() {
        let case = format!("the record at second {at} of the hour");
        let result = &results[index];
        assert_eq!(
            result.get("Status").and_then(Value::as_str),
            Some("Success"),
            "case {case:?}: an instant of its own is metered, got {result}"
        );
        let id = metering_record_id_of(&case, result);
        assert!(
            !ids.contains(&id),
            "case {case:?}: every metered instant takes an id of its own, but it replayed {id} \
             out of {ids:?}"
        );
        ids.push(id);
    }
    let repeated = &results[spread.len()];
    assert_eq!(
        repeated.get("Status").and_then(Value::as_str),
        Some("DuplicateRecord"),
        "case the record repeating second 30 with another quantity: got {repeated}"
    );

    let expected_ledger: Vec<(i64, Quantity)> = spread
        .iter()
        .map(|(at, quantity)| (hour_start + at, Quantity::from_whole(*quantity)))
        .collect();
    let state = engine.state::<MeteringState>();
    let state = state.lock();
    let stored: Vec<(i64, Quantity)> = state
        .metering_records
        .iter()
        .map(|record| (record.timestamp_secs, record.quantity))
        .collect();
    assert_eq!(
        stored, expected_ledger,
        "expected the ledger to hold {expected_ledger:?}, got {stored:?}"
    );
}
