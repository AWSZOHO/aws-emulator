// SPDX-License-Identifier: CC0-1.0

//! The BOUND a Comprehend Medical quota states, and the sentence published for it, over the
//! wire.
//!
//! THE RULE: `ListAWSDefaultServiceQuotas` publishes one row per `QuotaCode` AWS mints for
//! the requested `ServiceCode`, each carrying the facts published under THAT code —
//! `QuotaName`, `Value`, `Unit`, `Adjustable`, `GlobalQuota` and the sentence under
//! `Description` — and both single reads resolve the same row. Where a service publishes a
//! whole CLASS of quotas under one wording, the sentence of a row of the class is that row's
//! own name read as a statement of the bound the name states: a name that OPENS with its
//! bound — a size plane published as a ceiling (`Maximum …`) or as a floor (`Minimum …`) —
//! states that word once rather than being read as a second maximum in front of it, and
//! closes with one full stop however the name itself closes; a name that states its plane
//! mid-name while the service publishes it AS a sentence is that sentence unchanged; and
//! every other measure is a ceiling.
//!
//! The table below spans the class along what the rule generalises over rather than one
//! recorded row: all of this service's row shapes (a per-call rate, a per-call document
//! size, a batch-job ceiling, a per-FILE ceiling and a batch-job FLOOR), the units `None`,
//! `Kilobytes`, `Gigabytes` and `Bytes`, limits of 1, 5, 10 and 20, rows published both
//! ways round on `Adjustable`, a name published already AS a sentence beside names the
//! sentence restates, an operation named bare beside operations named as `the <Api>
//! operation`, and operations from three different job families. The invariant test then
//! applies the sentence rule to the WHOLE served catalog of the service, so a row added to
//! any of these classes later cannot drift from the wording, and asserts each branch of the
//! rule non-vacuous.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of the
//! `comprehendmedical` service code (what `aws service-quotas
//! list-aws-default-service-quotas --service-code comprehendmedical` reports), the same
//! source `src/state/quota_rows/comprehendmedical.rs` carries — the name, the unit, the
//! limit and the adjustability published under each code alike.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`) is the one
//! `quota_workflow.rs` owns.

use serde_json::{json, Value};

use crate::quota_workflow::{client, default_quotas_by_code, emulator};

/// One published row: the quota as AWS publishes it under its own code, and the sentence
/// the class words it with.
struct Row {
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
    /// The `Unit` the quota is published in: `None` for a rate or a count, a size unit for
    /// a quota that bounds how much input one call or one job may carry.
    unit: &'static str,
    adjustable: bool,
    description: &'static str,
}

/// The rows this suite pins, one per shape this service publishes.
const ROWS: &[Row] = &[
    // The per-call DOCUMENT-SIZE plane of a synchronous operation, a hard limit in
    // Kilobytes. Its name already names its bound, so the sentence states "maximum" once.
    Row {
        quota_code: "L-067D6AC2",
        quota_name: "Maximum document size (UTF-8 characters) for the DetectPHI operation",
        value: 20.0,
        unit: "Kilobytes",
        adjustable: false,
        description: "The maximum document size (UTF-8 characters) for the DetectPHI operation.",
    },
    // The same plane for another synchronous operation, published at a quarter of that
    // limit and under a name that states the operation BARE rather than as `the <Api>
    // operation`: the plane's name and its figure are each the row's own.
    Row {
        quota_code: "L-C66FE385",
        quota_name: "Maximum document size (UTF-8 characters) for InferSNOMEDCT",
        value: 5.0,
        unit: "Kilobytes",
        adjustable: false,
        description: "The maximum document size (UTF-8 characters) for InferSNOMEDCT.",
    },
    // Two rows of the per-call REQUEST-rate plane of the same job family, published at
    // different rates: the operation that describes a job is served at twice the rate of
    // the one that starts it, and the measure is not a bound word, so the sentence states
    // the maximum in front of it.
    Row {
        quota_code: "L-2E4FECDB",
        quota_name: "Transactions per second (TPS) for the DescribeEntitiesDetectionV2Job operation",
        value: 10.0,
        unit: "None",
        adjustable: true,
        description: "The maximum transactions per second (TPS) for the \
                      DescribeEntitiesDetectionV2Job operation.",
    },
    Row {
        quota_code: "L-CA412BC4",
        quota_name: "Transactions per second (TPS) for the StartEntitiesDetectionV2Job operation",
        value: 5.0,
        unit: "None",
        adjustable: true,
        description: "The maximum transactions per second (TPS) for the \
                      StartEntitiesDetectionV2Job operation.",
    },
    // The third operation of that job family, the one that STOPS a job, served at the same
    // rate as the starter and published as adjustable.
    Row {
        quota_code: "L-5C7158CA",
        quota_name: "Transactions per second (TPS) for the StopEntitiesDetectionV2Job operation",
        value: 5.0,
        unit: "None",
        adjustable: true,
        description: "The maximum transactions per second (TPS) for the \
                      StopEntitiesDetectionV2Job operation.",
    },
    // The JOB-WIDE batch ceiling, in Gigabytes, published under a name that OPENS with the
    // bound it states and already closes with a full stop: the sentence reads that name as a
    // statement of its bound and closes with the one stop.
    Row {
        quota_code: "L-FA0DC70B",
        quota_name: "Maximum batch job size (sum total for all the files submitted in a batch \
                     job).",
        value: 1.0,
        unit: "Gigabytes",
        adjustable: false,
        description: "The maximum batch job size (sum total for all the files submitted in a \
                      batch job).",
    },
    // The per-FILE ceiling of one job family, in Kilobytes, under a name the sentence
    // restates.
    Row {
        quota_code: "L-362B6CD2",
        quota_name: "Maximum individual file size for InferSNOMEDCT batch jobs",
        value: 5.0,
        unit: "Kilobytes",
        adjustable: false,
        description: "The maximum individual file size for InferSNOMEDCT batch jobs.",
    },
    // The batch-job plane published as a FLOOR: the smallest input a job's files may carry
    // between them, in Bytes. Read as a maximum it would state the opposite of the quota.
    Row {
        quota_code: "L-E2695FEA",
        quota_name: "Minimum size of batch jobs (all files)",
        value: 1.0,
        unit: "Bytes",
        adjustable: false,
        description: "The minimum size of batch jobs (all files).",
    },
];

/// The service these rows belong to, and the display name every row of it carries.
const SERVICE_CODE: &str = "comprehendmedical";
const SERVICE_NAME: &str = "Amazon Comprehend Medical";

/// The words a published quota name opens with when it already names the bound it states.
const BOUND_NAMING_WORDS: [&str; 2] = ["maximum ", "minimum "];

/// The sentence this service publishes for `quota_name`: the name read as a statement of the
/// bound it states, with the measure's leading word in lower case. A name that OPENS with
/// its bound states that word once and closes with one full stop however the name closes; a
/// name that states its plane mid-name while the service publishes it AS a sentence is that
/// sentence.
fn class_sentence(quota_name: &str) -> String {
    let mut characters = quota_name.chars();
    let plane = match characters.next() {
        Some(leading) => leading
            .to_lowercase()
            .chain(characters)
            .collect::<String>(),
        None => String::new(),
    };
    let names_its_bound = BOUND_NAMING_WORDS
        .iter()
        .any(|word| plane.starts_with(word));
    if !names_its_bound && quota_name.ends_with('.') {
        return quota_name.to_string();
    }
    let stated = if names_its_bound {
        plane
    } else {
        format!("maximum {plane}")
    };
    if stated.ends_with('.') {
        format!("The {stated}")
    } else {
        format!("The {stated}.")
    }
}

/// RULE: every `QuotaCode` this service's catalog publishes answers a row carrying the facts
/// published under that code — through the listing and through both single reads alike.
#[tokio::test]
async fn each_published_code_answers_the_row_published_under_it() {
    let engine = emulator();
    let region = "eu-central-1";
    let caller = client(&engine, region);
    let catalog = default_quotas_by_code(&caller, SERVICE_CODE).await;

    for row in ROWS {
        let case = format!("{SERVICE_CODE}/{}", row.quota_code);
        let listed = catalog.get(row.quota_code).unwrap_or_else(|| {
            panic!(
                "case {case}: the code must be published, got {:?}",
                catalog.keys().collect::<Vec<_>>()
            )
        });

        assert_eq!(
            (
                listed["ServiceCode"].as_str(),
                listed["ServiceName"].as_str(),
                listed["QuotaName"].as_str(),
                listed["Value"].as_f64(),
                listed["Unit"].as_str(),
                listed["Adjustable"].as_bool(),
                listed["GlobalQuota"].as_bool(),
                listed["Description"].as_str(),
            ),
            (
                Some(SERVICE_CODE),
                Some(SERVICE_NAME),
                Some(row.quota_name),
                Some(row.value),
                Some(row.unit),
                Some(row.adjustable),
                Some(false),
                Some(row.description),
            ),
            "case {case}: expected the facts AWS publishes under this code, got {listed}"
        );
        assert_eq!(
            listed["QuotaArn"],
            json!(format!(
                "arn:aws:servicequotas:{region}::{SERVICE_CODE}/{}",
                row.quota_code
            )),
            "case {case}: a default quota's ARN names the Region and no account, got {listed}"
        );

        let pair = json!({"ServiceCode": SERVICE_CODE, "QuotaCode": row.quota_code});
        for operation in ["GetAWSDefaultServiceQuota", "GetServiceQuota"] {
            let read = caller.ok(operation, pair.clone()).await["Quota"].clone();
            for member in ["QuotaName", "Value", "Unit", "Adjustable", "Description"] {
                assert_eq!(
                    read[member], listed[member],
                    "case {case}: {operation} must agree with the listing on {member}, got {read}"
                );
            }
        }
    }
}

/// RULE: a row's published sentence is its own name read as a statement of the bound that
/// name states — asserted over the WHOLE served catalog of the service, with each branch of
/// the wording (a name that already names a ceiling, one that names a floor, one that is
/// already a sentence, and a measure that names neither) shown to be exercised.
#[tokio::test]
async fn every_row_states_its_own_bound_in_the_sentence_published_for_it() {
    let engine = emulator();
    let caller = client(&engine, "ap-northeast-1");
    let catalog = default_quotas_by_code(&caller, SERVICE_CODE).await;

    let mut ceilings = 0_usize;
    let mut floors = 0_usize;
    let mut already_sentences = 0_usize;
    let mut measures = 0_usize;

    for (code, quota) in &catalog {
        let case = format!("{SERVICE_CODE}/{code}");
        let name = quota["QuotaName"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: a row carries a name, got {quota}"));

        if name.starts_with("Maximum ") {
            ceilings += 1;
        } else if name.starts_with("Minimum ") {
            floors += 1;
        } else if name.ends_with('.') {
            already_sentences += 1;
        } else {
            measures += 1;
        }

        assert_eq!(
            quota["Description"],
            json!(class_sentence(name)),
            "case {case}: expected the sentence this class publishes for {name:?}, got {quota}"
        );
    }

    for (branch, published) in [
        ("a name naming a ceiling", ceilings),
        ("a name naming a floor", floors),
        ("a name already a sentence of its own", already_sentences),
        ("a measure naming neither", measures),
    ] {
        assert!(
            published > 0,
            "case {SERVICE_CODE}: expected the catalog to exercise {branch}, got {published} such \
             rows among {:?}",
            catalog.keys().collect::<Vec<_>>()
        );
    }
}

/// RULE: a quota published as a FLOOR bounds its plane from below — it is not the same quota
/// as the ceiling published on a batch job's input, so the two carry different codes, units,
/// limits and sentences, and neither is served under the other's wording.
#[tokio::test]
async fn a_floor_and_a_ceiling_on_one_plane_are_two_quotas() {
    let engine = emulator();
    let caller = client(&engine, "sa-east-1");
    let catalog = default_quotas_by_code(&caller, SERVICE_CODE).await;

    let batch_rows: Vec<(&String, &Value)> = catalog
        .iter()
        .filter(|(_, quota)| {
            quota["QuotaName"]
                .as_str()
                .is_some_and(|name| name.contains("batch job"))
        })
        .collect();

    let floors: Vec<&String> = batch_rows
        .iter()
        .filter(|(_, quota)| {
            quota["Description"]
                .as_str()
                .is_some_and(|sentence| sentence.starts_with("The minimum "))
        })
        .map(|(code, _)| *code)
        .collect();

    assert_eq!(
        floors.len(),
        1,
        "case {SERVICE_CODE}: this service publishes exactly one batch-job floor, got {floors:?} \
         among {:?}",
        batch_rows.iter().map(|(code, _)| code).collect::<Vec<_>>()
    );
    assert!(
        batch_rows.len() > floors.len(),
        "case {SERVICE_CODE}: the batch-job planes must include a ceiling beside the floor, got \
         {:?}",
        batch_rows.iter().map(|(code, _)| code).collect::<Vec<_>>()
    );

    for (code, quota) in &batch_rows {
        let case = format!("{SERVICE_CODE}/{code}");
        let sentence = quota["Description"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: a batch-job row publishes a sentence"));
        let names_a_floor = sentence.starts_with("The minimum ");
        assert_eq!(
            names_a_floor,
            quota["QuotaName"]
                .as_str()
                .is_some_and(|name| name.starts_with("Minimum ")),
            "case {case}: a row's sentence states the bound its own name states, got {quota}"
        );
    }
}
