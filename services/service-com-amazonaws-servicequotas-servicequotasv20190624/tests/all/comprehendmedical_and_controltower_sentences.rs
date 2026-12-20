// SPDX-License-Identifier: CC0-1.0

//! The PER-OPERATION quota class of `comprehendmedical`, and the sentences
//! `controltower` publishes for its governance limits, over the wire.
//!
//! THE RULE: for a `ServiceCode`, `ListAWSDefaultServiceQuotas` publishes one row per
//! `QuotaCode` AWS mints for that service, each row carrying the facts published under
//! THAT code — `QuotaName`, `Value`, `Unit`, `Adjustable`, `GlobalQuota` — and a
//! `Description` wherever AWS publishes a sentence for the quota. Where a service
//! publishes a whole CLASS of quotas under one wording, every row of the class carries
//! that wording with its own operation named in it, so no row of the class is served
//! sentenceless while its siblings carry one.
//!
//! Comprehend Medical publishes exactly such a class: `<measure> for the <Api>
//! operation`, where the measure is the transactions per second the operation is served
//! at or the characters per second it accepts — and the published sentence restates that
//! name as the maximum, `The maximum <measure> for the <Api> operation.`, with the
//! measure's leading word in lower case. A name that states its plane mid-name while this
//! service publishes it AS a sentence is that sentence unchanged, while a name that OPENS
//! with the bound it states is read as a statement of that bound even where it already
//! closes with a full stop. The table below therefore spans the class rather
//! than one recorded row: both rate measures, rows published both ways round on
//! `Adjustable`, limits of 1, 5, 10, 20, 40, 10000 and 40000, the units `None`,
//! `Kilobytes` and `Gigabytes`, nine operation families, this service's batch-job planes
//! beside its per-call ones, and codes this suite's issues never cited beside those they
//! did. Control Tower's three rows span the other half of the rule: two near-identical
//! concurrency planes plus a per-OU account limit, each with the sentence published under
//! its own code, and sentences from 60 to 330 characters.
//!
//! A SIZE row — the document one call of an operation accepts, one individual file of a
//! batch job, or the input one job carries over all its files — publishes a plane, a unit
//! and a LIMIT of its own: this service publishes the document plane at 5, 10 and 20 of its
//! Kilobytes for different operations, including two operations whose own input accepts the
//! same ten thousand UTF-8 characters, so no row of the class takes its figure from a
//! sibling or from the bounded operation's character bound. The size test here pins each
//! such row's own published plane, and that the class spans more than one unit and more
//! than one limit. The operation a size row names is published either as `the <Api>
//! operation` or bare, as `<Api>`, so the published wording is pinned rather than rebuilt
//! from one template.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of
//! each service code (what `aws service-quotas list-aws-default-service-quotas
//! --service-code <code>` reports), the same source `src/state/quota_rows/` carries. That
//! table is the ANCHOR for the wording: the invariant test below derives the class sentence
//! from a row's own name, which is the catalog's rule, and the table is what pins the rule
//! to the sentences AWS publishes.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`) is the one
//! `quota_workflow.rs` owns.

use serde_json::{json, Value};

use crate::quota_workflow::{client, default_quotas_by_code, emulator};

/// The modelled maximum length of `ServiceQuota$Description`
/// (`smithy_query(query="shape", shape="QuotaDescription")`: `@length 0..350`).
const MAX_DESCRIPTION_CHARS: usize = 350;

/// One published row: the quota as AWS publishes it under its own code.
struct Row {
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
    /// The `Unit` the quota is published in: `None` for a count or a rate, a size unit
    /// for a quota that bounds how much input one call or one job may carry.
    unit: &'static str,
    adjustable: bool,
    description: &'static str,
}

/// The rows this suite pins.
const ROWS: &[Row] = &[
    // The REQUEST-rate plane of the class, published for four of this service's job
    // operations — the SNOMED CT starter as a hard limit, the rest as adjustable.
    Row {
        service_code: "comprehendmedical",
        quota_code: "L-23625ADE",
        quota_name: "Transactions per second (TPS) for the StartSNOMEDCTInferenceJob operation",
        value: 5.0,
        unit: "None",
        adjustable: false,
        description: "The maximum transactions per second (TPS) for the StartSNOMEDCTInferenceJob \
                      operation.",
    },
    Row {
        service_code: "comprehendmedical",
        quota_code: "L-3645AB89",
        quota_name: "Transactions per second (TPS) for the StopSNOMEDCTInferenceJob operation",
        value: 5.0,
        unit: "None",
        adjustable: true,
        description: "The maximum transactions per second (TPS) for the StopSNOMEDCTInferenceJob \
                      operation.",
    },
    Row {
        service_code: "comprehendmedical",
        quota_code: "L-63264B74",
        quota_name: "Transactions per second (TPS) for the StartPHIDetectionJob operation",
        value: 5.0,
        unit: "None",
        adjustable: true,
        description: "The maximum transactions per second (TPS) for the StartPHIDetectionJob \
                      operation.",
    },
    Row {
        service_code: "comprehendmedical",
        quota_code: "L-6E23E26F",
        quota_name: "Transactions per second (TPS) for the StopRxNormInferenceJob operation",
        value: 5.0,
        unit: "None",
        adjustable: true,
        description: "The maximum transactions per second (TPS) for the StopRxNormInferenceJob \
                      operation.",
    },
    // The TEXT-rate plane of the same class: the synchronous inference operations are
    // published in characters per second rather than calls per second, at a figure four
    // orders of magnitude above the job rates.
    Row {
        service_code: "comprehendmedical",
        quota_code: "L-2D8DD360",
        quota_name: "Characters per second (CPS) for the InferICD10CM operation",
        value: 40_000.0,
        unit: "None",
        adjustable: true,
        description: "The maximum characters per second (CPS) for the InferICD10CM operation.",
    },
    Row {
        service_code: "comprehendmedical",
        quota_code: "L-EBC89551",
        quota_name: "Characters per second (CPS) for the InferRxNorm operation",
        value: 40_000.0,
        unit: "None",
        adjustable: true,
        description: "The maximum characters per second (CPS) for the InferRxNorm operation.",
    },
    // The same synchronous operation's CALL rate, two orders of magnitude below its text
    // rate and published as a hard limit: one operation carries a row of each measure, so
    // neither row may borrow the other's figure or adjustability.
    Row {
        service_code: "comprehendmedical",
        quota_code: "L-144CE345",
        quota_name: "Transactions per second (TPS) for the InferRxNorm operation",
        value: 40.0,
        unit: "None",
        adjustable: false,
        description: "The maximum transactions per second (TPS) for the InferRxNorm operation.",
    },
    // The SIZE plane this service publishes per operation: the document one call may carry,
    // in Kilobytes, each row at the limit published under its own code (see `SIZE_ROWS`),
    // so the two rows below differ in limit though they share a measure.
    Row {
        service_code: "comprehendmedical",
        quota_code: "L-534E8C6D",
        quota_name: "Maximum document size (UTF-8 characters) for the DetectEntities-v2 operation",
        value: 20.0,
        unit: "Kilobytes",
        adjustable: false,
        description: "The maximum document size (UTF-8 characters) for the DetectEntities-v2 \
                      operation.",
    },
    Row {
        service_code: "comprehendmedical",
        quota_code: "L-7D0DECFE",
        quota_name: "Maximum document size (UTF-8 characters) for the InferRxNorm operation",
        value: 10.0,
        unit: "Kilobytes",
        adjustable: false,
        description: "The maximum document size (UTF-8 characters) for the InferRxNorm \
                      operation.",
    },
    // The first-generation entity-detection operation's CALL rate, published as a hard
    // limit — a code neither this suite's earlier issues nor its table cited before.
    Row {
        service_code: "comprehendmedical",
        quota_code: "L-A7AB2FD9",
        quota_name: "Transactions per second (TPS) for the DetectEntities operation",
        value: 40.0,
        unit: "None",
        adjustable: false,
        description: "The maximum transactions per second (TPS) for the DetectEntities operation.",
    },
    // The ICD-10-CM operation's CALL rate, beside the TEXT rate published for the same
    // operation above: the two rows of one operation carry neither each other's figure nor
    // each other's adjustability.
    Row {
        service_code: "comprehendmedical",
        quota_code: "L-DCCE7022",
        quota_name: "Transactions per second (TPS) for the InferICD10CM operation",
        value: 40.0,
        unit: "None",
        adjustable: false,
        description: "The maximum transactions per second (TPS) for the InferICD10CM operation.",
    },
    // A job-LISTING operation's call rate: a quarter the synchronous rate, published as
    // adjustable, so the class spans both adjustabilities at three different figures.
    Row {
        service_code: "comprehendmedical",
        quota_code: "L-BC0855C2",
        quota_name: "Transactions per second (TPS) for the ListRxNormInferenceJobs operation",
        value: 10.0,
        unit: "None",
        adjustable: true,
        description: "The maximum transactions per second (TPS) for the ListRxNormInferenceJobs \
                      operation.",
    },
    // The job-REPORTING rate of the other two families: the operation that describes a
    // PHI-detection job and the one that lists entity-detection jobs, both published at the
    // listing rate above under codes of their own, so the class spans three operation verbs
    // at that one figure.
    Row {
        service_code: "comprehendmedical",
        quota_code: "L-6D2451A2",
        quota_name: "Transactions per second (TPS) for the DescribePHIDetectionJob operation",
        value: 10.0,
        unit: "None",
        adjustable: true,
        description: "The maximum transactions per second (TPS) for the DescribePHIDetectionJob \
                      operation.",
    },
    Row {
        service_code: "comprehendmedical",
        quota_code: "L-D2B25B86",
        quota_name: "Transactions per second (TPS) for the ListEntitiesDetectionV2Jobs operation",
        value: 10.0,
        unit: "None",
        adjustable: true,
        description: "The maximum transactions per second (TPS) for the ListEntitiesDetectionV2Jobs \
                      operation.",
    },
    // The synchronous PHI-detection operation's call rate, published at the synchronous
    // figure and as a hard limit, beside the document plane the same operation publishes
    // under `L-067D6AC2`.
    Row {
        service_code: "comprehendmedical",
        quota_code: "L-E5CDCBCE",
        quota_name: "Transactions per second (TPS) for the DetectPHI operation",
        value: 40.0,
        unit: "None",
        adjustable: false,
        description: "The maximum transactions per second (TPS) for the DetectPHI operation.",
    },
    // The BATCH planes of this service, which it publishes per analysis family or per file
    // rather than per operation: the job-wide one measured in Gigabytes over every file of
    // one job, published with its own name — stated as a sentence — as its description.
    Row {
        service_code: "comprehendmedical",
        quota_code: "L-74A11988",
        quota_name: "Ontology (ICD10, RxNNorm, SNOMEDCT) Linking maximum batch job size (sum \
                     total for all the files submitted in a batch job).",
        value: 1.0,
        unit: "Gigabytes",
        adjustable: false,
        description: "Ontology (ICD10, RxNNorm, SNOMEDCT) Linking maximum batch job size (sum \
                      total for all the files submitted in a batch job).",
    },
    // The per-FILE batch plane, measured in Kilobytes of one individual file and published
    // under a name the sentence restates: the same class, a different plane, unit and
    // wording rule from the row above.
    Row {
        service_code: "comprehendmedical",
        quota_code: "L-A02E8922",
        quota_name: "Maximum individual file size for batch jobs",
        value: 40.0,
        unit: "Kilobytes",
        adjustable: false,
        description: "The maximum individual file size for batch jobs.",
    },
    // Control Tower's two concurrency planes: named almost alike and measured alike, so
    // the sentence published under each code is what tells the account-scoped one from the
    // OU-scoped one.
    Row {
        service_code: "controltower",
        quota_code: "L-04D09B14",
        quota_name: "Concurrent account operations quota",
        value: 5.0,
        unit: "None",
        adjustable: true,
        description: "The maximum number of concurrent account operations that can be performed \
                      at the same time. Maximum: 10",
    },
    Row {
        service_code: "controltower",
        quota_code: "L-6579BCE4",
        quota_name: "Concurrent organization units (OUs) operations quota",
        value: 1.0,
        unit: "None",
        adjustable: false,
        description: "The maximum number of concurrent OU-related operations that can be \
                      performed at the same time.",
    },
    // The per-OU account limit, whose published sentence is the only place the consequence
    // of exceeding it is stated.
    Row {
        service_code: "controltower",
        quota_code: "L-E9464183",
        quota_name: "Number of accounts in a single OU quota",
        value: 1_000.0,
        unit: "None",
        adjustable: false,
        description: "The maximum number of AWS Control Tower managed accounts that can be \
                      present in one OU. If you add accounts beyond this limit, the OU \
                      registration process in AWS Control Tower cannot be performed. To learn \
                      more about the number of accounts per OU, review Regions and Stackset \
                      Limitations in the AWS Control Tower documentation.",
    },
];

/// The RATE measures Comprehend Medical publishes its per-operation class under, as the
/// quota names open with them.
///
/// SOURCE: the recorded listing of the `comprehendmedical` service code, whose per-call
/// rate rows are all of this shape.
const PER_OPERATION_MEASURES: &[&str] = &[
    "Transactions per second (TPS)",
    "Characters per second (CPS)",
];

/// The `Unit`s this service publishes a SIZE plane in, as against the `None` it publishes a
/// rate or a count in.
///
/// SOURCE: the recorded listing of the `comprehendmedical` service code, whose size rows
/// are published in these three units.
const SIZE_UNITS: &[&str] = &["Bytes", "Kilobytes", "Gigabytes"];

/// `(QuotaCode, the published name of the plane, the Unit it is published in, its limit)`
/// for every SIZE row this service publishes: the document one call of an operation
/// accepts, one individual file of a batch job, the input one job carries over all its
/// files, and the floor that job-wide input must reach.
///
/// SOURCE: the recorded listing of the `comprehendmedical` service code, the same source
/// `src/state/quota_rows/comprehendmedical.rs` carries. The limits are published figures,
/// not figures derived from the bounded operation's own input: two of the document rows
/// name operations whose input accepts the same ten thousand UTF-8 characters
/// (`smithy_query(model_path="services/service-com-amazonaws-comprehendmedical-comprehendmedical-20181030/smithy-model/com-amazonaws-comprehendmedical-comprehendmedical-20181030.json",
/// query="operation", operation="InferRxNorm,InferSNOMEDCT")` reports `Text` with
/// `@length 1..10000` for both) and are published at ten and at five Kilobytes.
const SIZE_ROWS: &[(&str, &str, &str, f64)] = &[
    (
        "L-067D6AC2",
        "Maximum document size (UTF-8 characters) for the DetectPHI operation",
        "Kilobytes",
        20.0,
    ),
    (
        "L-534E8C6D",
        "Maximum document size (UTF-8 characters) for the DetectEntities-v2 operation",
        "Kilobytes",
        20.0,
    ),
    (
        "L-7D0DECFE",
        "Maximum document size (UTF-8 characters) for the InferRxNorm operation",
        "Kilobytes",
        10.0,
    ),
    (
        "L-C66FE385",
        "Maximum document size (UTF-8 characters) for InferSNOMEDCT",
        "Kilobytes",
        5.0,
    ),
    (
        "L-74A11988",
        "Ontology (ICD10, RxNNorm, SNOMEDCT) Linking maximum batch job size (sum total for all \
         the files submitted in a batch job).",
        "Gigabytes",
        1.0,
    ),
    (
        "L-FA0DC70B",
        "Maximum batch job size (sum total for all the files submitted in a batch job).",
        "Gigabytes",
        1.0,
    ),
    (
        "L-A02E8922",
        "Maximum individual file size for batch jobs",
        "Kilobytes",
        40.0,
    ),
    (
        "L-362B6CD2",
        "Maximum individual file size for InferSNOMEDCT batch jobs",
        "Kilobytes",
        5.0,
    ),
    (
        "L-E2695FEA",
        "Minimum size of batch jobs (all files)",
        "Bytes",
        1.0,
    ),
];

/// The `(ServiceCode, QuotaCode, why)` triple this suite pins for CONSISTENCY while the
/// catalog still owes a row: this service's recorded listing publishes a quota under this
/// code, but which plane it bounds — the operation it belongs to, its limit and the unit it
/// is published in — is stated nowhere available here, and a `QuotaCode` identifies ONE
/// quota, so nothing may be served under it. The row is OWED, and this triple is not a
/// claim that the quota does not exist: what it pins is that a code the catalog publishes
/// nothing under is treated the same way by the listing and by both single reads, so no
/// client reads a limit this service contradicts. Publish the row here, and in `ROWS`, the
/// moment its own facts can be sourced.
const GAP_CODE: (&str, &str, &str) = (
    "comprehendmedical",
    "L-0F270C16",
    "a code this service's listing publishes whose plane, limit and unit are stated nowhere \
     available here",
);

/// The words a published quota name opens with when it already names the bound it states.
const BOUND_NAMING_WORDS: [&str; 2] = ["maximum ", "minimum "];

/// The sentence this service publishes for `quota_name`: the name read as a statement of
/// the bound it states, with the measure's leading word in lower case. A measure that OPENS
/// with its bound (a size plane, a ceiling or a floor) states that word once and closes with
/// one full stop however the name itself closes, and a name that states its plane mid-name
/// while this service publishes it AS a sentence — one closing with a full stop — is that
/// sentence.
///
/// This is the catalog's own rule rather than a second source for the wording: `ROWS` is
/// what pins the rule to the sentences AWS publishes.
fn class_sentence(quota_name: &str) -> String {
    let mut characters = quota_name.chars();
    let plane = match characters.next() {
        Some(leading) => leading
            .to_lowercase()
            .chain(characters)
            .collect::<String>(),
        None => String::new(),
    };
    let names_its_bound = BOUND_NAMING_WORDS.iter().any(|word| plane.starts_with(word));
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

/// RULE: a published row reports the facts AWS publishes under its own code, the
/// `Description` included, through the listing and the single reads alike.
#[tokio::test]
async fn a_published_row_carries_the_sentence_aws_publishes_under_its_code() {
    let engine = emulator();
    let region = "eu-west-1";
    let caller = client(&engine, region);

    for row in ROWS {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let catalog = default_quotas_by_code(&caller, row.service_code).await;
        let listed = catalog.get(row.quota_code).unwrap_or_else(|| {
            panic!(
                "case {case}: the code must be published, got {:?}",
                catalog.keys().collect::<Vec<_>>()
            )
        });

        assert_eq!(
            (
                listed["QuotaName"].as_str(),
                listed["Value"].as_f64(),
                listed["Unit"].as_str(),
                listed["Adjustable"].as_bool(),
                listed["GlobalQuota"].as_bool(),
                listed["Description"].as_str(),
            ),
            (
                Some(row.quota_name),
                Some(row.value),
                Some(row.unit),
                Some(row.adjustable),
                Some(false),
                Some(row.description),
            ),
            "case {case}: expected the facts and the sentence AWS publishes under this code, got \
             {listed}"
        );
        assert!(
            row.description.chars().count() <= MAX_DESCRIPTION_CHARS,
            "case {case}: the modelled QuotaDescription is at most {MAX_DESCRIPTION_CHARS} \
             characters, got {}",
            row.description.chars().count()
        );
        assert_eq!(
            listed["QuotaArn"],
            json!(format!(
                "arn:aws:servicequotas:{region}::{}/{}",
                row.service_code, row.quota_code
            )),
            "case {case}: a default quota's ARN names the Region and no account, got {listed}"
        );

        // The single reads carry the same row: a client that resolves the code sees the
        // sentence a client that enumerates the service sees.
        let pair = json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code});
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

/// RULE: every row of a class a service publishes under one wording carries that wording
/// with its own plane named in it — asserted over the WHOLE served catalog of the service,
/// so a row added to the class later cannot be served sentenceless. This service publishes
/// two such classes: the per-operation RATE one, named for the operation it bounds and
/// published in `None`, whose sentence restates the row's own name as the maximum, and the
/// SIZE one, published in a size unit under a name that states the bound it carries. Both
/// branches are asserted non-vacuous below.
#[tokio::test]
async fn every_row_of_the_per_operation_class_carries_the_class_sentence() {
    let engine = emulator();
    let caller = client(&engine, "us-west-2");

    let catalog = default_quotas_by_code(&caller, "comprehendmedical").await;
    let mut per_measure = vec![0_usize; PER_OPERATION_MEASURES.len()];
    let mut size_rows = 0_usize;

    for (code, quota) in &catalog {
        let case = format!("comprehendmedical/{code}");
        let name = quota["QuotaName"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: a row carries a name, got {quota}"));
        let measure = PER_OPERATION_MEASURES
            .iter()
            .position(|measure| name.starts_with(measure));

        match measure {
            Some(measure) => {
                per_measure[measure] += 1;
                assert!(
                    name.ends_with(" operation"),
                    "case {case}: a per-operation rate names the operation it bounds, got \
                     {name:?}"
                );
                assert_eq!(
                    quota["Unit"],
                    json!("None"),
                    "case {case}: a rate is published in None, got {quota}"
                );
            }
            None => {
                // The other class this service publishes: a SIZE plane, bounding how much
                // input one call or one job may carry rather than how often it is served.
                size_rows += 1;
                let unit = quota["Unit"].as_str().unwrap_or_default();
                assert!(
                    SIZE_UNITS.contains(&unit),
                    "case {case}: this service publishes a quota as one of \
                     {PER_OPERATION_MEASURES:?} for an operation or as a size plane in one of \
                     {SIZE_UNITS:?}, got {name:?} in {unit:?}"
                );
                let lower = name.to_lowercase();
                assert!(
                    lower.contains("maximum ") || lower.contains("minimum "),
                    "case {case}: a size plane states the bound it publishes in its own name, \
                     got {name:?}"
                );
            }
        }

        assert_eq!(
            quota["Description"],
            json!(class_sentence(name)),
            "case {case}: expected the sentence this class publishes for {name:?}, got {quota}"
        );
    }

    // The class is exercised in every one of its measures, and the size class too, so no
    // branch of the wording rule is vacuous here.
    for (measure, published) in PER_OPERATION_MEASURES.iter().zip(&per_measure) {
        assert!(
            *published > 0,
            "case comprehendmedical: expected the catalog to publish the {measure:?} plane, got \
             {published} rows of it among {:?}",
            catalog.keys().collect::<Vec<_>>()
        );
    }
    assert!(
        size_rows > 0,
        "case comprehendmedical: expected the catalog to publish a size plane, got {:?}",
        catalog.keys().collect::<Vec<_>>()
    );
}

/// RULE: a quota that bounds how much input a call or a job may carry is published on its
/// own plane — the document of one call, one file of a batch job, or the whole job's input —
/// in its own size unit and at its own hard limit, with the sentence its own name reads as;
/// so no row of the class borrows another's plane, unit or figure, and none of them is
/// derived from the bounded operation's own input bound.
#[tokio::test]
async fn a_size_quota_publishes_its_own_plane_unit_and_limit() {
    let engine = emulator();
    let caller = client(&engine, "eu-north-1");

    let catalog = default_quotas_by_code(&caller, "comprehendmedical").await;
    let mut published = Vec::new();

    for (quota_code, name, unit, limit) in SIZE_ROWS {
        let case = format!("comprehendmedical/{quota_code}");
        let listed = catalog.get(*quota_code).unwrap_or_else(|| {
            panic!(
                "case {case}: the code must be published, got {:?}",
                catalog.keys().collect::<Vec<_>>()
            )
        });

        assert_eq!(
            (
                listed["QuotaName"].as_str(),
                listed["Value"].as_f64(),
                listed["Unit"].as_str(),
                listed["Adjustable"].as_bool(),
                listed["Description"].as_str(),
            ),
            (
                Some(*name),
                Some(*limit),
                Some(*unit),
                Some(false),
                Some(class_sentence(name).as_str()),
            ),
            "case {case}: expected the {unit} plane this code publishes at {limit}, got {listed}"
        );
        published.push((*name, *unit, *limit));
    }

    // No two rows of the class publish the same plane, and the class spans several units
    // and several limits, so each row's facts are its own rather than one figure the class
    // carries.
    for (index, row) in published.iter().enumerate() {
        assert!(
            !published[index + 1..].contains(row),
            "case comprehendmedical: each size row publishes its own plane, got {published:?}"
        );
    }
    let units: std::collections::BTreeSet<&str> =
        published.iter().map(|(_, unit, _)| *unit).collect();
    let limits: std::collections::BTreeSet<String> = published
        .iter()
        .map(|(_, _, limit)| limit.to_string())
        .collect();
    assert!(
        units.len() > 1 && limits.len() > 1,
        "case comprehendmedical: the size class spans several units and limits, got {units:?} \
         and {limits:?}"
    );
}

/// RULE: a published `Description` belongs to ONE quota of a service — the sentence tells
/// two near-identical quotas apart — and it is never served as the empty string the
/// modelled `@length 0..350` would otherwise allow.
#[tokio::test]
async fn a_published_sentence_belongs_to_one_quota_of_its_service() {
    let engine = emulator();
    let caller = client(&engine, "ap-south-1");

    for service_code in ["comprehendmedical", "controltower"] {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        let mut seen: std::collections::BTreeMap<String, String> =
            std::collections::BTreeMap::new();

        for (code, quota) in &catalog {
            let case = format!("{service_code}/{code}");
            match &quota["Description"] {
                Value::String(sentence) => {
                    assert!(
                        !sentence.is_empty()
                            && sentence.chars().count() <= MAX_DESCRIPTION_CHARS,
                        "case {case}: a published sentence is non-empty and at most \
                         {MAX_DESCRIPTION_CHARS} characters, got {sentence:?}"
                    );
                    if let Some(first) = seen.insert(sentence.clone(), code.clone()) {
                        panic!(
                            "case {case}: a sentence belongs to one quota, but {first} publishes \
                             {sentence:?} too"
                        );
                    }
                }
                other => panic!(
                    "case {case}: this service publishes a sentence for every quota, got {other}"
                ),
            }
        }
    }
}

/// RULE: a code the catalog publishes NO row under reads the same way everywhere — absent
/// from the listing and refused alike by both single reads — while the service code itself
/// goes on serving the rest of its catalog. This is consistency, not completeness: the row
/// [`GAP_CODE`] names is still owed (see its comment), and serving it under a limit this
/// service contradicts would be worse than owing it.
#[tokio::test]
async fn a_code_the_catalog_publishes_no_row_under_reads_the_same_way_everywhere() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");

    let (service_code, quota_code, why) = GAP_CODE;
    let catalog = default_quotas_by_code(&caller, service_code).await;
    assert!(
        !catalog.contains_key(quota_code),
        "case {service_code}/{quota_code} ({why}): a code in the gap must not be published, got \
         {:?}",
        catalog.keys().collect::<Vec<_>>()
    );
    for row in ROWS.iter().filter(|row| row.service_code == service_code) {
        assert!(
            catalog.contains_key(row.quota_code),
            "case {service_code}: the service must still serve the rest of its published \
             catalog, but {} is absent from {:?}",
            row.quota_code,
            catalog.keys().collect::<Vec<_>>()
        );
    }

    for operation in ["GetAWSDefaultServiceQuota", "GetServiceQuota"] {
        let (status, error) = caller
            .refused(
                operation,
                json!({"ServiceCode": service_code, "QuotaCode": quota_code}),
            )
            .await;
        assert_eq!(
            (status, error.as_str()),
            (400, "NoSuchResourceException"),
            "case {service_code}/{quota_code} ({why}): {operation} must refuse a quota this \
             service does not publish"
        );
    }
}
