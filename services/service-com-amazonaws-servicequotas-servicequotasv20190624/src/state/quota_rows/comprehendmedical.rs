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
/// front of it, and a plane that bounds from BELOW is never read as a maximum. Every other
/// measure is a ceiling, which is the bound the sentence names for it. And a name this
/// service already publishes AS a sentence, closing it with a full stop, IS that sentence:
/// it is published unchanged under both members rather than read into a second wording of
/// itself.
fn sentence(name: &str) -> String {
    if name.ends_with('.') {
        return name.to_string();
    }
    let mut characters = name.chars();
    let plane = match characters.next() {
        Some(leading) => leading
            .to_lowercase()
            .chain(characters)
            .collect::<String>(),
        None => String::new(),
    };
    if BOUND_NAMING_WORDS.iter().any(|word| plane.starts_with(word)) {
        format!("The {plane}.")
    } else {
        format!("The maximum {plane}.")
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

/// The UTF-8 characters one published `Kilobytes` of a document-size quota stands for.
///
/// This service bounds a synchronous operation's document in UTF-8 CHARACTERS — the bound
/// is the operation's own, modelled on its input text — and publishes the quota in
/// `Kilobytes` of them, a thousand characters to the unit.
const CHARACTERS_PER_PUBLISHED_KILOBYTE: f64 = 1_000.0;

/// One per-operation DOCUMENT-SIZE quota: the largest document this service accepts in ONE
/// call of that operation, as a hard limit.
///
/// The limit is the operation's OWN published bound on its input text, `characters` UTF-8
/// characters, reported in the `Kilobytes` this service publishes the plane in. So a row of
/// this class is derived from the operation it bounds rather than from a figure of its own:
/// the operations this service accepts ten thousand characters for publish ten, those it
/// accepts twenty thousand for publish twenty.
///
/// SOURCE for each operation's bound: that operation's input in this emulator's
/// Comprehend Medical model — `smithy_query(model_path=
/// "services/service-com-amazonaws-comprehendmedical-comprehendmedical-20181030/\
/// smithy-model/com-amazonaws-comprehendmedical-comprehendmedical-20181030.json",
/// query="operation", operation="DetectEntitiesV2,DetectPHI,InferRxNorm")` reports `Text`
/// with `@length 1..20000` for each entity-and-PHI detection operation and `1..10000` for
/// each ontology-linking one. SOURCE for the plane being published in `Kilobytes` of those
/// characters, as a hard limit: the recorded default-quota listing of this service code,
/// whose entity-detection and PHI-detection rows publish twenty of them.
fn maximum_document_size(code: &str, api_name: &str, characters: f64) -> QuotaRow {
    per_operation_quota(
        code,
        "Maximum document size (UTF-8 characters)",
        api_name,
        characters / CHARACTERS_PER_PUBLISHED_KILOBYTE,
    )
    .unit("Kilobytes")
    .fixed()
}

/// One BATCH-JOB-SIZE quota: the input a batch job of this service may carry, as a hard
/// limit, on the plane and in the size unit the quota is published in.
///
/// This service publishes several such planes — the input summed over every file ONE job
/// submits, the size of one individual FILE of a job, and the floor that same job-wide
/// input must reach — so the plane, the bound it states, its unit and its limit are the
/// row's own; what the class shares is that the bound is a hard one and that the sentence
/// published for it is the row's own name read as a statement of that bound ([`sentence`]),
/// which for a name this service already publishes as a sentence is that name itself.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes the
/// job-wide ceiling in `Gigabytes` under a name that is itself the sentence, the per-file
/// ceiling in `Kilobytes` and the job-wide floor in `Bytes` under names the sentence
/// restates.
fn batch_job_size(code: &str, published: &str, unit: &str, size: f64) -> QuotaRow {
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
/// built by [`per_operation_quota`] carries one — together with, for the document-size
/// class, the bound each operation's own input publishes (see [`maximum_document_size`]).
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rest
/// of that listing's codes name operations and measures no source available here states,
/// and a code identifies ONE quota, so those rows are left to the default-quota-set gap
/// rather than published under a guessed binding, the way
/// [`super::access_analyzer_quotas`] leaves the rest of that service's catalog.
pub(in crate::state) fn comprehendmedical_quotas() -> Vec<QuotaRow> {
    vec![
        // The document the synchronous PHI-detection operation accepts, published as a hard
        // limit: twenty thousand UTF-8 characters by that operation's own input bound, the
        // same plane the entity-detection operation publishes under `L-534E8C6D`.
        maximum_document_size("L-067D6AC2", "DetectPHI", 20_000.0),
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
        transactions_per_second("L-3645AB89", "StopSNOMEDCTInferenceJob", 5.0),
        // The document the synchronous ENTITY-DETECTION operation accepts: twenty
        // thousand UTF-8 characters by that operation's own input bound, published in
        // Kilobytes of them.
        maximum_document_size("L-534E8C6D", "DetectEntities-v2", 20_000.0),
        // The PHI detection job plane, published as adjustable.
        transactions_per_second("L-63264B74", "StartPHIDetectionJob", 5.0),
        // The RxNorm plane: the rate the job-stopping operation is served at, and the
        // TEXT rate of the synchronous inference operation of the same ontology.
        transactions_per_second("L-6E23E26F", "StopRxNormInferenceJob", 5.0),
        // The input one ONTOLOGY-LINKING batch job may carry, summed over its files.
        batch_job_size(
            "L-74A11988",
            "Ontology (ICD10, RxNNorm, SNOMEDCT) Linking maximum batch job size (sum \
             total for all the files submitted in a batch job).",
            "Gigabytes",
            1.0,
        ),
        // The document an ontology-linking operation accepts: half the entity-detection
        // operation's, because its own input bound is half as long.
        maximum_document_size("L-7D0DECFE", "InferRxNorm", 10_000.0),
        // The other batch plane: the largest ONE file of a batch job may be, published in
        // Kilobytes as a hard limit, under a name the sentence restates.
        batch_job_size(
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
        // The rate the operation that STARTS an entity-detection job is served at, the
        // rate this service serves its job-starting operations at, published as adjustable.
        transactions_per_second("L-CA412BC4", "StartEntitiesDetectionV2Job", 5.0),
        // The ICD-10-CM plane's CALL rate, beside the TEXT rate published for the same
        // operation under `L-2D8DD360`: one operation carries a row of each measure, so
        // neither borrows the other's figure or adjustability.
        transactions_per_second("L-DCCE7022", "InferICD10CM", 40.0).fixed(),
        // The third batch plane: the FLOOR a job's input must reach, published in Bytes as
        // a hard limit — one byte, so an empty job is the only input it refuses.
        batch_job_size(
            "L-E2695FEA",
            "Minimum size of batch jobs (all files)",
            "Bytes",
            1.0,
        ),
        characters_per_second("L-EBC89551", "InferRxNorm", 40000.0),
    ]
}
