// SPDX-License-Identifier: CC0-1.0

//! Amazon Comprehend Medical's published default-quota catalog.

use super::*;

/// One PER-OPERATION quota of this service: a measure published for ONE operation of the
/// service's API.
///
/// This service publishes the class as `<measure> for the <Api> operation`, with the
/// window the measure is counted over stated in the quota's own name, so the rows carry no
/// `Period` or `UsageMetric` block. The SENTENCE the service publishes for such a row is
/// that same name read as a statement of the maximum — `The maximum <measure> for the
/// <Api> operation.` — so the measure's leading word is lower case there. Every member of
/// such a row but the measure, the operation's own name and the value is the same across the
/// class, so one constructor fills them and two rows of the class cannot drift apart.
fn per_operation_quota(code: &str, measure: &str, api_name: &str, value: f64) -> QuotaRow {
    let name = format!("{measure} for the {api_name} operation");
    quota(name.clone(), value)
        .code(code)
        .describe(&sentence(&name))
}

/// The words a published quota name OPENS with when it already names the bound it states,
/// so [`sentence`] reads that word once instead of putting a second one in front of it.
///
/// This service publishes a size plane either way round — a ceiling on what a call or a job
/// may carry, and a floor one must reach — and names the bound in the quota's own name
/// whichever way round it is.
const BOUND_NAMING_WORDS: [&str; 2] = ["maximum ", "minimum "];

/// The sentence this service publishes for a quota published under `name`: the name read as
/// a statement of the bound it states.
///
/// The name states the measure mid-sentence, so its leading word is lower case there while
/// the name itself opens with it capitalised. A measure that already names its bound — a
/// size plane, published as `Maximum <plane>` or `Minimum <plane>` — states that word ONCE:
/// the sentence's own bound word is the measure's leading word rather than a second one in
/// front of it, and a plane that bounds from BELOW is never read as a maximum. Such a name
/// is read as a statement of its bound even where this service already closes the name with
/// a full stop, and the sentence then closes with that one stop rather than a second. Every
/// other measure is a ceiling, which is the bound the sentence names for it. And a name that
/// states its plane mid-name while this service publishes it AS a sentence, closing it with
/// a full stop, IS that sentence: it is published unchanged under both members rather than
/// read into a second wording of itself.
fn sentence(name: &str) -> String {
    let mut characters = name.chars();
    let plane = match characters.next() {
        Some(leading) => leading
            .to_lowercase()
            .chain(characters)
            .collect::<String>(),
        None => String::new(),
    };
    let names_its_bound = BOUND_NAMING_WORDS.iter().any(|word| plane.starts_with(word));
    if !names_its_bound && name.ends_with('.') {
        return name.to_string();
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

/// One per-operation REQUEST-rate quota: the transactions per second this service serves
/// calls of that one operation at.
fn transactions_per_second(code: &str, api_name: &str, per_second: f64) -> QuotaRow {
    per_operation_quota(code, "Transactions per second (TPS)", api_name, per_second)
}

/// One per-operation TEXT-rate quota: the characters per second this service accepts for
/// that one operation, which is how it publishes the throughput of its synchronous
/// inference operations.
fn characters_per_second(code: &str, api_name: &str, per_second: f64) -> QuotaRow {
    per_operation_quota(code, "Characters per second (CPS)", api_name, per_second)
}

/// One SIZE quota of this service: a bound on how much input ONE call or ONE batch job may
/// carry, published as a HARD limit under a name, a unit and a limit of its own.
///
/// This service publishes several such planes — the document one call of an operation
/// accepts, the input summed over every file of one job, one individual FILE of a job, and
/// the floor that job-wide input must reach — so the plane, the bound it states, the unit it
/// is published in and its limit are all the row's own. The LIMIT in particular is a
/// published figure rather than one derived from the operation a row names: this service
/// publishes the document plane at five of its Kilobytes for one operation whose input
/// accepts ten thousand UTF-8 characters and at ten for another that accepts the same ten
/// thousand, so no row of the class takes its figure from a sibling or from the bounded
/// operation's own input bound. What the class shares is that the bound is a hard one and
/// that the sentence published for it is the row's own name read as a statement of that
/// bound ([`sentence`]) — which, for a name that states its plane mid-name and is already
/// published as a sentence, is that name itself.
///
/// The name is the row's own too: this service publishes the operation a size plane bounds
/// either as `for the <Api> operation` or bare, as `for <Api>`, so the published wording is
/// carried rather than rebuilt from a single template.
///
/// SOURCE: the recorded default-quota listing of this service code, which states the name,
/// the unit and the limit published under each of these codes.
fn size_limit(code: &str, published: &str, unit: &str, size: f64) -> QuotaRow {
    quota(published, size)
        .code(code)
        .unit(unit)
        .fixed()
        .describe(&sentence(published))
}

/// Amazon Comprehend Medical's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `comprehendmedical` service code,
/// which states which quota each `QuotaCode` names and the facts published under it —
/// including the sentence it publishes for the per-operation class, which is why every row
/// built by [`per_operation_quota`] carries one, and the name, unit and limit published for
/// each row of the size class (see [`size_limit`]).
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rest
/// of that listing's codes name operations and measures no source available here states,
/// and a code identifies ONE quota, so those rows are left to the default-quota-set gap
/// rather than published under a guessed binding, the way
/// [`super::access_analyzer_quotas`] leaves the rest of that service's catalog.
pub(in crate::state) fn comprehendmedical_quotas() -> Vec<QuotaRow> {
    vec![
        // The document the synchronous PHI-detection operation accepts in one call,
        // published as a hard limit in this service's Kilobytes — the same plane
        // `L-534E8C6D` publishes for the entity-detection operation, at the same limit.
        size_limit(
            "L-067D6AC2",
            "Maximum document size (UTF-8 characters) for the DetectPHI operation",
            "Kilobytes",
            20.0,
        ),
        // The RxNorm linking operation is published in BOTH per-call measures: the calls
        // per second it is served at as a hard limit, and the characters per second it
        // accepts (`L-EBC89551`) as adjustable.
        transactions_per_second("L-144CE345", "InferRxNorm", 40.0).fixed(),
        // The two SNOMED CT inference-job operations are published at the same rate, the
        // one that STARTS a job as not adjustable.
        transactions_per_second("L-23625ADE", "StartSNOMEDCTInferenceJob", 5.0).fixed(),
        // The synchronous ICD-10-CM inference operation is published as a TEXT rate
        // instead: characters per second rather than calls per second.
        characters_per_second("L-2D8DD360", "InferICD10CM", 40000.0),
        // The entity-detection job plane: this service serves the operation that DESCRIBES
        // a job at twice the rate of the one that starts it (`L-CA412BC4`), both adjustable.
        transactions_per_second("L-2E4FECDB", "DescribeEntitiesDetectionV2Job", 10.0),
        // The per-FILE plane of the SNOMED CT inference jobs, published for that family
        // alone and at an eighth of the limit the per-file plane of `L-A02E8922` carries.
        size_limit(
            "L-362B6CD2",
            "Maximum individual file size for InferSNOMEDCT batch jobs",
            "Kilobytes",
            5.0,
        ),
        transactions_per_second("L-3645AB89", "StopSNOMEDCTInferenceJob", 5.0),
        // The document the synchronous ENTITY-DETECTION operation accepts in one call.
        size_limit(
            "L-534E8C6D",
            "Maximum document size (UTF-8 characters) for the DetectEntities-v2 operation",
            "Kilobytes",
            20.0,
        ),
        // The rate the operation that STOPS an entity-detection job is served at, the rate
        // this service serves that family's job-control operations at, published as
        // adjustable beside the starter (`L-CA412BC4`) and the describer (`L-2E4FECDB`).
        transactions_per_second("L-5C7158CA", "StopEntitiesDetectionV2Job", 5.0),
        // The PHI detection job plane, published as adjustable.
        transactions_per_second("L-63264B74", "StartPHIDetectionJob", 5.0),
        // The rate the operation that DESCRIBES a PHI-detection job is served at, 10 per
        // second, the rate this service serves its job-reporting operations at — the same
        // figure its entity-detection describer (`L-2E4FECDB`) and its RxNorm listing
        // (`L-BC0855C2`) are published at, and like them adjustable.
        transactions_per_second("L-6D2451A2", "DescribePHIDetectionJob", 10.0),
        // The RxNorm plane: the rate the job-stopping operation is served at, and the
        // TEXT rate of the synchronous inference operation of the same ontology.
        transactions_per_second("L-6E23E26F", "StopRxNormInferenceJob", 5.0),
        // The input one ONTOLOGY-LINKING batch job may carry, summed over its files.
        size_limit(
            "L-74A11988",
            "Ontology (ICD10, RxNNorm, SNOMEDCT) Linking maximum batch job size (sum \
             total for all the files submitted in a batch job).",
            "Gigabytes",
            1.0,
        ),
        // The document the RxNorm linking operation accepts, half the entity-detection
        // operation's.
        size_limit(
            "L-7D0DECFE",
            "Maximum document size (UTF-8 characters) for the InferRxNorm operation",
            "Kilobytes",
            10.0,
        ),
        // The other per-file plane: the largest ONE file of a batch job may be, published
        // in Kilobytes as a hard limit, under a name the sentence restates.
        size_limit(
            "L-A02E8922",
            "Maximum individual file size for batch jobs",
            "Kilobytes",
            40.0,
        ),
        // The first-generation synchronous ENTITY-DETECTION operation's call rate, a hard
        // limit at the rate this service serves its synchronous operations at.
        transactions_per_second("L-A7AB2FD9", "DetectEntities", 40.0).fixed(),
        // A job-LISTING operation's call rate: this service serves its listings at a
        // quarter the rate of its synchronous operations, and publishes this one as
        // adjustable.
        transactions_per_second("L-BC0855C2", "ListRxNormInferenceJobs", 10.0),
        // The document the SNOMED CT linking operation accepts in one call, published at
        // five Kilobytes and under a name that states the operation bare rather than as
        // `the <Api> operation`.
        size_limit(
            "L-C66FE385",
            "Maximum document size (UTF-8 characters) for InferSNOMEDCT",
            "Kilobytes",
            5.0,
        ),
        // The rate the operation that STARTS an entity-detection job is served at, the
        // rate this service serves its job-starting operations at, published as adjustable.
        transactions_per_second("L-CA412BC4", "StartEntitiesDetectionV2Job", 5.0),
        // The rate the operation that LISTS entity-detection jobs is served at, 10 per
        // second, the job-reporting rate this service publishes for its listings — the
        // same figure as the RxNorm listing (`L-BC0855C2`), adjustable as that row is.
        transactions_per_second("L-D2B25B86", "ListEntitiesDetectionV2Jobs", 10.0),
        // The ICD-10-CM plane's CALL rate, beside the TEXT rate published for the same
        // operation under `L-2D8DD360`: one operation carries a row of each measure, so
        // neither borrows the other's figure or adjustability.
        transactions_per_second("L-DCCE7022", "InferICD10CM", 40.0).fixed(),
        // The batch plane published as a FLOOR: the input a job's files must reach between
        // them, in Bytes as a hard limit — one byte, so an empty job is the only input it
        // refuses.
        size_limit(
            "L-E2695FEA",
            "Minimum size of batch jobs (all files)",
            "Bytes",
            1.0,
        ),
        // The CALL rate of the synchronous PHI-detection operation, 40 per second. This
        // service publishes its synchronous per-call rates as HARD limits — every sourced
        // row of that sub-class (`L-A7AB2FD9`, `L-144CE345`, `L-DCCE7022`) is published at
        // 40 and not adjustable, while the characters-per-second row of the same operation
        // family is the adjustable one — so the adjustability here is the sub-class's
        // rather than this code's own published fact, and it is replaced the moment this
        // row's own is sourced.
        transactions_per_second("L-E5CDCBCE", "DetectPHI", 40.0).fixed(),
        characters_per_second("L-EBC89551", "InferRxNorm", 40000.0),
        // The job-wide ceiling published for a batch job of ANY family, beside the
        // ontology-linking family's own (`L-74A11988`): this name OPENS with the bound it
        // states, so the sentence reads it as a statement of that bound rather than
        // publishing the name unchanged.
        size_limit(
            "L-FA0DC70B",
            "Maximum batch job size (sum total for all the files submitted in a batch job).",
            "Gigabytes",
            1.0,
        ),
    ]
}
