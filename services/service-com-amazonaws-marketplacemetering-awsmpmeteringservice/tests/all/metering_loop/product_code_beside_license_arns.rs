// SPDX-License-Identifier: CC0-1.0

//! What a `BatchMeterUsage` request that names a `ProductCode` BESIDE the licenses its
//! records carry is answered.
//!
//! `BatchMeterUsageRequest$ProductCode` states the outcome of sending both identifiers, and
//! it is not a refusal: "Sending metering records with both `ProductCode` and `LicenseArn`
//! for the same customer within the same hour will result in duplicate billing. If you are
//! migrating from product-based metering to license-based metering, stop sending
//! `ProductCode` before you start sending `LicenseArn`." Only a PROCESSED record can be
//! billed, let alone billed twice.
//!
//! So the rule driven here is that each identifier identifies what the model says it
//! identifies, whichever other member the request also carries: the request-level code names
//! the published product the batch meters against, and a record's `LicenseArn` names the
//! agreement that record's usage is billed under. A batch naming both is metered, each record
//! under the agreement it named — and since the agreement is part of the ledger's
//! de-duplication key, the same usage reported once under an agreement and once under the
//! product alone is two records, which is the duplicate billing the member warns about.
//!
//! Each identifier keeps its own documented refusal, and neither answers for the other:
//! `InvalidProductCodeException` is "the product code passed does not match the product code
//! used for publishing the product" (the parent suite's table), and
//! `InvalidLicenseException` is "Ensure the LicenseArn is valid, matches the customer, and
//! usage is within the license activation period" — which, for a batch whose own member
//! already named the product, includes a license granting a DIFFERENT product.
//!
//! The tables below differ along what the rule generalises over: which product the request
//! names, how many agreements one buyer reports under, whether a record names an agreement
//! at all, the form the record names its buyer in, the quantity member, the dimension, and —
//! for the refusals — the way the named license fails to be an agreement of that product.

use serde_json::{json, Value};

use super::*;

/// One served batch: the product the request names, the records it carries, the `Status`
/// each record must be answered with in input order, and the `(product code, agreement)`
/// pair of every record the ledger must hold afterwards.
struct MigrationRow {
    case: &'static str,
    product_code: &'static str,
    records: Vec<Value>,
    statuses: Vec<&'static str>,
    ledger: Vec<(&'static str, Option<&'static str>)>,
}

/// A record that names NO agreement: the usage is metered against the request's own
/// `ProductCode`, as a legacy integration reports it. The parent suite's own reading of a
/// record's buyer, so both tables name a buyer the one way.
fn product_named_record(customer: &str, timestamp: i64) -> Value {
    record_naming(timestamp, None, Some(customer), DIMENSIONS[0])
}

/// The batches a migrating seller sends, and what each must be answered.
fn migration_rows(now: i64) -> Vec<MigrationRow> {
    vec![
        MigrationRow {
            case: "one record under an agreement of the very product the request named",
            product_code: PRODUCT,
            records: vec![licensed_record(
                LICENSE_BY_ACCOUNT,
                CUSTOMER_BY_ACCOUNT,
                now - 3600,
            )],
            statuses: vec!["Success"],
            ledger: vec![(PRODUCT, Some(LICENSE_BY_ACCOUNT))],
        },
        MigrationRow {
            case: "two agreements of one buyer, same dimension and hour",
            product_code: PRODUCT,
            records: vec![
                licensed_record(LICENSE_BY_ACCOUNT, CUSTOMER_BY_ACCOUNT, now - 3600),
                licensed_record(SECOND_LICENSE_BY_ACCOUNT, CUSTOMER_BY_ACCOUNT, now - 3600),
            ],
            statuses: vec!["Success", "Success"],
            ledger: vec![
                (PRODUCT, Some(LICENSE_BY_ACCOUNT)),
                (PRODUCT, Some(SECOND_LICENSE_BY_ACCOUNT)),
            ],
        },
        MigrationRow {
            // The documented outcome of the migration itself: one usage reported under the
            // agreement and under the product alone is billed twice.
            case: "the same usage under an agreement and under the product alone",
            product_code: PRODUCT,
            records: vec![
                licensed_record(LICENSE_BY_ACCOUNT, CUSTOMER_BY_ACCOUNT, now - 3600),
                product_named_record(CUSTOMER_BY_ACCOUNT, now - 3600),
            ],
            statuses: vec!["Success", "Success"],
            ledger: vec![(PRODUCT, Some(LICENSE_BY_ACCOUNT)), (PRODUCT, None)],
        },
        MigrationRow {
            case: "an agreement naming its buyer by the legacy identifier, a decimal quantity",
            product_code: PRODUCT,
            records: vec![json!({
                "Timestamp": now - 23 * 3600,
                "CustomerIdentifier": CUSTOMER_BY_IDENTIFIER,
                "Dimension": "Bandwidth",
                "QuantityAsDecimal": "2.5",
                "LicenseArn": LICENSE_BY_IDENTIFIER,
            })],
            statuses: vec!["Success"],
            ledger: vec![(PRODUCT, Some(LICENSE_BY_IDENTIFIER))],
        },
        MigrationRow {
            // Entitlement still comes from what identified the usage: the agreement entitles
            // its buyer, while the record naming none is judged by the seller's list, which
            // for this product names nobody.
            case: "a product whose seller entitled nobody, reported under the buyer's agreement",
            product_code: UNSUBSCRIBED_PRODUCT,
            records: vec![
                licensed_record(
                    LICENSE_FOR_UNSUBSCRIBED_PRODUCT,
                    CUSTOMER_BY_ACCOUNT,
                    now - 120,
                ),
                product_named_record(CUSTOMER_BY_ACCOUNT, now - 120),
            ],
            statuses: vec!["Success", "CustomerNotSubscribed"],
            ledger: vec![(
                UNSUBSCRIBED_PRODUCT,
                Some(LICENSE_FOR_UNSUBSCRIBED_PRODUCT),
            )],
        },
    ]
}

/// A batch naming a `ProductCode` beside the licenses its records carry is METERED: every
/// record is written against the product the request named, under the agreement that record
/// named, and a retry of the same batch replays the stored ids rather than writing again.
#[tokio::test]
async fn a_product_code_beside_license_arns_meters_every_record() {
    let now = now_secs();
    for row in migration_rows(now) {
        let case = row.case;
        // A store of its own per row, so the ledger a row asserts holds only its records.
        let (router, engine) = seeded();
        let request = json!({"ProductCode": row.product_code, "UsageRecords": row.records});

        let answered = ok_call(&router, "BatchMeterUsage", &request).await;
        let results = answered["Results"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a Results list, got {answered}"));
        assert_eq!(
            results.len(),
            row.statuses.len(),
            "case {case:?}: expected {} results, got {answered}",
            row.statuses.len()
        );
        let mut honored_ids: Vec<String> = Vec::new();
        for (index, expected_status) in row.statuses.iter().enumerate() {
            let result = &results[index];
            assert_eq!(
                result.get("Status").and_then(Value::as_str),
                Some(*expected_status),
                "case {case:?}: record {index} expected {expected_status}, got {result}"
            );
            if *expected_status == "Success" {
                honored_ids.push(metering_record_id_of(case, result));
            }
        }
        let distinct: BTreeSet<&String> = honored_ids.iter().collect();
        assert_eq!(
            distinct.len(),
            honored_ids.len(),
            "case {case:?}: each metered record takes an id of its own, got {honored_ids:?}"
        );

        let stored: Vec<(String, Option<String>)> = {
            let state = engine.state::<MeteringState>();
            let state = state.lock();
            state
                .metering_records
                .iter()
                .map(|record| (record.product_code.clone(), record.license_arn.clone()))
                .collect()
        };
        let expected: Vec<(String, Option<String>)> = row
            .ledger
            .iter()
            .map(|(product_code, license_arn)| {
                (
                    (*product_code).to_string(),
                    license_arn.map(ToString::to_string),
                )
            })
            .collect();
        assert_eq!(
            stored, expected,
            "case {case:?}: expected the ledger to hold {expected:?}, got {stored:?}"
        );

        // "Identical requests are idempotent": the same batch replays the stored ids and
        // writes nothing more, agreement by agreement.
        let retried = ok_call(&router, "BatchMeterUsage", &request).await;
        for (index, expected_status) in row.statuses.iter().enumerate() {
            assert_eq!(
                retried["Results"][index].get("Status").and_then(Value::as_str),
                Some(*expected_status),
                "case {case:?}: a retry answers record {index} the same, got {retried}"
            );
        }
        let replayed: Vec<String> = row
            .statuses
            .iter()
            .enumerate()
            .filter(|(_, status)| **status == "Success")
            .map(|(index, _)| metering_record_id_of(case, &retried["Results"][index]))
            .collect();
        assert_eq!(
            replayed, honored_ids,
            "case {case:?}: a retry replays the stored MeteringRecordIds {honored_ids:?}, got \
             {replayed:?}"
        );
        let after_retry = engine
            .state::<MeteringState>()
            .lock()
            .metering_records
            .len();
        assert_eq!(
            after_retry,
            expected.len(),
            "case {case:?}: a retry stores no second record, got {after_retry} records"
        );
    }
}

/// A `LicenseArn` a batch carries beside its own `ProductCode` is still judged as a license:
/// it must be a valid, active agreement OF THAT PRODUCT for the buyer the record names, and
/// anything else is `InvalidLicenseException` — never a refusal of the code, which names a
/// published product.
#[tokio::test]
async fn a_license_that_is_no_agreement_of_the_named_product_is_refused_as_a_license() {
    let now = now_secs();
    // Recorded behavior: the whole message, with no variable part.
    let expected = "Provide valid, active LicenseArns for a single product and retry.";

    // The rows differ along the way the named license fails to be an agreement of the
    // product the request named, and along which product that is.
    let rows: &[(&str, Value)] = &[
        (
            "an ARN this store holds no license for",
            json!({"ProductCode": PRODUCT, "UsageRecords": [
                licensed_record(UNKNOWN_LICENSE, CUSTOMER_BY_ACCOUNT, now - 3600),
            ]}),
        ),
        (
            "an agreement granted to another buyer",
            json!({"ProductCode": PRODUCT, "UsageRecords": [
                licensed_record(LICENSE_OF_ANOTHER_BUYER, CUSTOMER_BY_ACCOUNT, now - 3600),
            ]}),
        ),
        (
            "an agreement whose activation period has ended",
            json!({"ProductCode": PRODUCT, "UsageRecords": [
                licensed_record(EXPIRED_LICENSE, CUSTOMER_BY_ACCOUNT, now - 3600),
            ]}),
        ),
        (
            "an agreement whose activation period has not begun",
            json!({"ProductCode": PRODUCT, "UsageRecords": [
                licensed_record(NOT_YET_ACTIVE_LICENSE, CUSTOMER_BY_ACCOUNT, now - 3600),
            ]}),
        ),
        (
            "an agreement granting another published product than the code named",
            json!({"ProductCode": PRODUCT, "UsageRecords": [
                licensed_record(LICENSE_FOR_UNSUBSCRIBED_PRODUCT, CUSTOMER_BY_ACCOUNT, now - 3600),
            ]}),
        ),
        (
            "the named product reported under an agreement for the other one",
            json!({"ProductCode": UNSUBSCRIBED_PRODUCT, "UsageRecords": [
                licensed_record(LICENSE_BY_ACCOUNT, CUSTOMER_BY_ACCOUNT, now - 3600),
            ]}),
        ),
        (
            "one unresolvable agreement beside a record that names none",
            json!({"ProductCode": PRODUCT, "UsageRecords": [
                product_named_record(CUSTOMER_BY_ACCOUNT, now - 3600),
                licensed_record(UNKNOWN_LICENSE, CUSTOMER_BY_ACCOUNT, now - 3600),
            ]}),
        ),
    ];

    for (case, body) in rows {
        let (router, engine) = seeded();
        let (status, answered) = call(&router, "BatchMeterUsage", body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "InvalidLicenseException",
            "case {case:?}: expected InvalidLicenseException, got {}",
            error_code(&answered)
        );
        assert_eq!(
            error_message(&answered),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&answered)
        );
        let stored = engine
            .state::<MeteringState>()
            .lock()
            .metering_records
            .len();
        assert_eq!(
            stored, 0,
            "case {case:?}: a refused batch meters nothing, got {stored} records"
        );
    }
}
