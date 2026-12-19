// SPDX-License-Identifier: CC0-1.0

//! A rate card pairs each platform with ITS usage-operation code and ITS price.
//!
//! `DescribeSavingsPlanRates` answers with the service's catalog rows for the
//! plan, and a client prices an hour of usage by joining its bill's line item to
//! one of those rows by `(usageType, operation, properties)` or by page
//! position. Two rules make that join land on the right money, and both are
//! asserted here against data this suite carries ITSELF rather than against the
//! crate's own catalog constants, so a card that paired a platform with another
//! platform's operation code or another platform's price would fail them:
//!
//! * every row's `operation` is the usage-operation code AWS PUBLISHES for the
//!   platform that row's `productDescription` names — the EC2 User Guide's
//!   platform-details-to-usage-operation table ([`PUBLISHED_PLATFORMS`]), one
//!   row per usage type the card prices and no platform or code outside it;
//! * a platform's rate carries that platform's OWN licence: a platform whose
//!   hour includes no AWS-supplied licence prices exactly as unlicensed
//!   Linux/UNIX does, and a licence prices above the licence it supersedes
//!   ([`PRICE_ORDER`]), so no row can be quoted at a platform's price that is
//!   not the platform the row names.
//!
//! Everything goes through the same `MultiServiceRouter` the emulator boots,
//! reusing the harness in [`crate::savings_plans_lifecycle`]. The sibling suite
//! [`crate::stored_rate_catalog`] pins that the rows and their ORDER are the
//! stored catalog's; this one pins what each row must hold to be a price at all.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use service_com_amazonaws_savingsplans_awssavingsplan::state;

use crate::savings_plans_lifecycle::{text, Emulator, ONE_YEAR, THREE_YEARS};

/// The operation under test.
const OPERATION: &str = "DescribeSavingsPlanRates";

/// The largest page the search admits (`MaxResults` tops out at 1000).
const LARGEST_PAGE: i64 = 1000;

/// AWS's published platform details and the usage operation each one is billed
/// under, as `(productDescription, operation)`.
///
/// Source: the Amazon EC2 User Guide's "Platform details and usage operation"
/// table (the same table AWS Billing's usage-operation values come from), which
/// is what fixes the pairing: `RunInstances` is unlicensed Linux/UNIX,
/// `RunInstances:0010` is Red Hat Enterprise Linux, `RunInstances:0102` is
/// Windows with SQL Server Enterprise, and so on. Written out here rather than
/// read from [`state::EC2_PLATFORMS`] on purpose: a test that takes the pairing
/// from the catalog it is checking would pass on any pairing at all.
const PUBLISHED_PLATFORMS: [(&str, &str); 19] = [
    ("Linux/UNIX", "RunInstances"),
    ("Linux with SQL Server Enterprise", "RunInstances:0100"),
    ("Linux with SQL Server Standard", "RunInstances:0004"),
    ("Linux with SQL Server Web", "RunInstances:0200"),
    ("Red Hat BYOL Linux", "RunInstances:00g0"),
    ("Red Hat Enterprise Linux", "RunInstances:0010"),
    ("Red Hat Enterprise Linux with HA", "RunInstances:1010"),
    (
        "Red Hat Enterprise Linux with HA and SQL Server Enterprise",
        "RunInstances:1110",
    ),
    (
        "Red Hat Enterprise Linux with HA and SQL Server Standard",
        "RunInstances:1014",
    ),
    (
        "Red Hat Enterprise Linux with SQL Server Enterprise",
        "RunInstances:0110",
    ),
    (
        "Red Hat Enterprise Linux with SQL Server Standard",
        "RunInstances:0014",
    ),
    (
        "Red Hat Enterprise Linux with SQL Server Web",
        "RunInstances:0210",
    ),
    ("SUSE Linux", "RunInstances:000g"),
    ("Ubuntu Pro", "RunInstances:0g00"),
    ("Windows", "RunInstances:0002"),
    ("Windows BYOL", "RunInstances:0800"),
    ("Windows with SQL Server Enterprise", "RunInstances:0102"),
    ("Windows with SQL Server Standard", "RunInstances:0006"),
    ("Windows with SQL Server Web", "RunInstances:0202"),
];

/// The platforms whose instance-hour includes NO licence AWS charges for: plain
/// Linux/UNIX, and the two bring-your-own-licence platforms, whose licence the
/// customer owns ("BYOL" in the published table above). Each must be quoted at
/// the same price as unlicensed Linux/UNIX for the same usage.
const UNLICENSED_PLATFORMS: [&str; 3] = ["Linux/UNIX", "Red Hat BYOL Linux", "Windows BYOL"];

/// Chains of platforms whose prices must strictly increase, each step one
/// licence AWS charges more for than the step before it.
///
/// Grounded in the published licence pricing rather than in this crate: an AWS
/// supplied operating-system licence costs more than none; a SQL Server licence
/// rises with its edition (Web, then Standard, then Enterprise — the order of
/// the editions' own per-vCPU prices); the Red Hat high-availability add-on
/// costs more than Red Hat Enterprise Linux alone; and a Windows hour carries
/// its Windows licence on top of the database licence a Linux hour of the same
/// edition carries.
const PRICE_ORDER: [&[&str]; 7] = [
    &[
        "Linux/UNIX",
        "Linux with SQL Server Web",
        "Linux with SQL Server Standard",
        "Linux with SQL Server Enterprise",
    ],
    &[
        "Linux/UNIX",
        "Windows",
        "Windows with SQL Server Web",
        "Windows with SQL Server Standard",
        "Windows with SQL Server Enterprise",
    ],
    &[
        "Linux/UNIX",
        "Red Hat Enterprise Linux",
        "Red Hat Enterprise Linux with SQL Server Web",
        "Red Hat Enterprise Linux with SQL Server Standard",
        "Red Hat Enterprise Linux with SQL Server Enterprise",
    ],
    &[
        "Red Hat Enterprise Linux",
        "Red Hat Enterprise Linux with HA",
        "Red Hat Enterprise Linux with HA and SQL Server Standard",
        "Red Hat Enterprise Linux with HA and SQL Server Enterprise",
    ],
    &["Linux/UNIX", "SUSE Linux"],
    &["Linux/UNIX", "Ubuntu Pro"],
    &[
        "Linux with SQL Server Standard",
        "Windows with SQL Server Standard",
    ],
];

/// The dimensions a rate is priced along, as `name -> value`.
fn dimensions(rate: &Value) -> BTreeMap<String, String> {
    rate.get("properties")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .map(|property| (text(property, "name"), text(property, "value")))
                .collect()
        })
        .unwrap_or_default()
}

/// The platform a rate prices (`productDescription`), or `""` when the rate is
/// not dimensioned by one.
fn platform(rate: &Value) -> String {
    dimensions(rate)
        .get(state::RATE_PROPERTY_PRODUCT_DESCRIPTION)
        .cloned()
        .unwrap_or_default()
}

/// A rate as a whole number of [`state::AMOUNT_SCALE`] units, so the assertions
/// compare prices rather than spellings.
fn rate_units(case: &str, rate: &Value) -> i128 {
    let rendered = text(rate, "rate");
    state::parse_amount_at_wire_scale(&rendered)
        .unwrap_or_else(|| panic!("case {case:?}: a rate must be a decimal amount, got {rendered:?}"))
}

/// Every row of a plan's card a request admits, walked through the search's own
/// cursor.
async fn card(emulator: &Emulator, case: &str, request: &Value) -> Vec<Value> {
    let mut rows: Vec<Value> = Vec::new();
    let mut next: Option<String> = None;
    loop {
        let mut page = request.clone();
        page["maxResults"] = json!(LARGEST_PAGE);
        if let Some(token) = &next {
            page["nextToken"] = json!(token);
        }
        let answer = emulator.call(OPERATION, page.clone()).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200 for {page}, got {} {:?}",
            answer.status, answer.body
        );
        rows.extend(answer.list("searchResults").iter().cloned());
        assert!(
            rows.len() <= 10_000,
            "case {case:?}: a walk must terminate, got {} rows",
            rows.len()
        );
        next = answer.cursor();
        if next.is_none() {
            return rows;
        }
    }
}

/// Buy one Compute commitment of this payment option and term: it covers EC2
/// usage in every region, so one plan prices every row under test.
async fn buy(emulator: &Emulator, payment_option: &str, duration: i64) -> String {
    let offering = emulator.offering("Compute", payment_option, duration).await;
    emulator
        .purchase(json!({
            "savingsPlanOfferingId": text(&offering, "offeringId"),
            "commitment": "0.5",
        }))
        .await
}

/// The card for one instance type in one region, as `platform -> rows`.
async fn by_platform(
    emulator: &Emulator,
    case: &str,
    savings_plan_id: &str,
    region: &str,
    instance_type: &str,
) -> BTreeMap<String, Vec<Value>> {
    let rows = card(
        emulator,
        case,
        &json!({
            "savingsPlanId": savings_plan_id,
            "filters": [
                { "name": "region", "values": [region] },
                { "name": "instanceType", "values": [instance_type] },
            ],
        }),
    )
    .await;
    let mut grouped: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for row in rows {
        grouped.entry(platform(&row)).or_default().push(row);
    }
    grouped
}

/// The cases both rules are asserted over: commitments of different term and
/// payment option (so the discount, and therefore every rate, differs between
/// them) reading different instance types in different regions — including
/// instance families, sizes and regions no recorded card of this suite's
/// writing names.
const CASES: [(&str, &str, i64, &str, &str); 3] = [
    (
        "a one-year All Upfront commitment reading m5.large in us-east-1",
        state::PAYMENT_ALL_UPFRONT,
        ONE_YEAR,
        "us-east-1",
        "m5.large",
    ),
    (
        "a three-year No Upfront commitment reading r6i.2xlarge in eu-west-3",
        state::PAYMENT_NO_UPFRONT,
        THREE_YEARS,
        "eu-west-3",
        "r6i.2xlarge",
    ),
    (
        "a one-year Partial Upfront commitment reading i4i.xlarge in ap-south-1",
        state::PAYMENT_PARTIAL_UPFRONT,
        ONE_YEAR,
        "ap-south-1",
        "i4i.xlarge",
    ),
];

/// Every row of a card pairs the platform it names with the usage-operation code
/// AWS publishes for that platform, and the card prices exactly the published
/// platforms — one row per usage type each.
#[tokio::test]
async fn every_row_pairs_its_platform_with_its_published_usage_operation_code() {
    let emulator = Emulator::new();

    for (case, payment_option, duration, region, instance_type) in CASES {
        let savings_plan_id = buy(&emulator, payment_option, duration).await;
        let grouped = by_platform(&emulator, case, &savings_plan_id, region, instance_type).await;

        assert_eq!(
            grouped.keys().cloned().collect::<BTreeSet<String>>(),
            PUBLISHED_PLATFORMS
                .iter()
                .map(|(description, _)| (*description).to_string())
                .collect::<BTreeSet<String>>(),
            "case {case:?}: the card must price exactly the published platforms, got {:?}",
            grouped.keys().collect::<Vec<&String>>()
        );

        for (description, operation) in PUBLISHED_PLATFORMS {
            let row_case = format!("{case} / {description}");
            let rows = grouped
                .get(description)
                .unwrap_or_else(|| panic!("case {row_case:?}: the card prices this platform"));
            // One row per usage type the card bills this instance type's hours
            // under, and every one of them billed under the published code.
            assert_eq!(
                rows.len(),
                state::EC2_USAGE_TYPES.len(),
                "case {row_case:?}: expected one row per usage type, got {} rows",
                rows.len()
            );
            let usage_types: BTreeSet<String> =
                rows.iter().map(|row| text(row, "usageType")).collect();
            assert_eq!(
                usage_types.len(),
                rows.len(),
                "case {row_case:?}: each usage type is priced once, got {usage_types:?}"
            );
            for row in rows {
                assert_eq!(
                    text(row, "operation"),
                    operation,
                    "case {row_case:?}: AWS bills this platform under {operation:?}, got {:?} on \
                     usage type {:?}",
                    text(row, "operation"),
                    text(row, "usageType")
                );
                assert!(
                    text(row, "usageType").ends_with(&format!(":{instance_type}")),
                    "case {row_case:?}: a row prices the instance type asked for, got {:?}",
                    text(row, "usageType")
                );
            }
        }
    }
}

/// A platform's rate is the price of THAT platform's hour: a platform whose hour
/// includes no AWS licence is quoted at the unlicensed Linux/UNIX price, and
/// each licence prices above the one it supersedes.
#[tokio::test]
async fn a_platforms_rate_carries_that_platforms_own_licence() {
    let emulator = Emulator::new();

    for (case, payment_option, duration, region, instance_type) in CASES {
        let savings_plan_id = buy(&emulator, payment_option, duration).await;
        let grouped = by_platform(&emulator, case, &savings_plan_id, region, instance_type).await;

        // One price per platform: the usage types of one capacity price that
        // capacity alike, so a platform's rate is a single figure to compare.
        let mut price: BTreeMap<&str, i128> = BTreeMap::new();
        for (description, _) in PUBLISHED_PLATFORMS {
            let row_case = format!("{case} / {description}");
            let rows = grouped
                .get(description)
                .unwrap_or_else(|| panic!("case {row_case:?}: the card prices this platform"));
            let quoted: BTreeSet<i128> = rows
                .iter()
                .map(|row| rate_units(&row_case, row))
                .collect();
            assert_eq!(
                quoted.len(),
                1,
                "case {row_case:?}: the usage types of one capacity price it alike, got {quoted:?}"
            );
            price.insert(
                description,
                quoted.into_iter().next().unwrap_or_default(),
            );
        }

        let unlicensed = price
            .get("Linux/UNIX")
            .copied()
            .unwrap_or_else(|| panic!("case {case:?}: the card prices unlicensed Linux/UNIX"));
        assert!(
            unlicensed > 0,
            "case {case:?}: a discounted price is still a price, got {unlicensed} units"
        );
        for description in UNLICENSED_PLATFORMS {
            let quoted = price.get(description).copied().unwrap_or_default();
            assert_eq!(
                quoted, unlicensed,
                "case {case:?}: {description:?} carries no AWS licence, so it must price as \
                 unlicensed Linux/UNIX ({unlicensed} units), got {quoted} units"
            );
        }

        for chain in PRICE_ORDER {
            for pair in chain.windows(2) {
                let (cheaper, dearer) = (pair[0], pair[1]);
                let cheaper_units = price.get(cheaper).copied().unwrap_or_default();
                let dearer_units = price.get(dearer).copied().unwrap_or_default();
                assert!(
                    dearer_units > cheaper_units,
                    "case {case:?}: {dearer:?} carries a licence {cheaper:?} does not, so it must \
                     price above it ({cheaper_units} units), got {dearer_units} units"
                );
            }
        }
    }
}
