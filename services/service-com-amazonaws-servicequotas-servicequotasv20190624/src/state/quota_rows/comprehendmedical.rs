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

/// The sentence this service publishes for a per-operation quota `name`: the name read as a
/// statement of the maximum it bounds.
///
/// The name states the measure mid-sentence, so its leading word is lower case there while
/// the name itself opens with it capitalised. A measure that already names the maximum — a
/// size plane, published as `Maximum <plane>` — states that word ONCE: the sentence's own
/// "maximum" is the measure's leading word rather than a second one in front of it.
fn sentence(name: &str) -> String {
    let mut characters = name.chars();
    let plane = match characters.next() {
        Some(leading) => leading
            .to_lowercase()
            .chain(characters)
            .collect::<String>(),
        None => String::new(),
    };
    if plane.starts_with("maximum ") {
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
/// query="operation", operation="DetectEntitiesV2,InferRxNorm")` reports `Text` with
/// `@length 1..20000` for the entity-detection operation and `1..10000` for each
/// ontology-linking one. SOURCE for the plane being published in `Kilobytes` of those
/// characters, as a hard limit: the recorded default-quota listing of this service code,
/// whose entity-detection row publishes twenty of them.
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

/// One BATCH-JOB-SIZE quota: the bytes of input one batch job of an analysis family may
/// carry, summed over every file submitted to it, as a hard limit.
///
/// This service publishes such a row's sentence as the quota's own NAME stated as a
/// sentence, so both members carry the one text rather than a second wording of it.
///
/// SOURCE: the recorded default-quota listing of this service code, whose ontology-linking
/// row publishes exactly that text under both members, in `Gigabytes`, as a hard limit.
fn batch_job_size(code: &str, published: &str, gigabytes: f64) -> QuotaRow {
    quota(published, gigabytes)
        .code(code)
        .unit("Gigabytes")
        .fixed()
        .describe(published)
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
            1.0,
        ),
        // The document an ontology-linking operation accepts: half the entity-detection
        // operation's, because its own input bound is half as long.
        maximum_document_size("L-7D0DECFE", "InferRxNorm", 10_000.0),
        characters_per_second("L-EBC89551", "InferRxNorm", 40000.0),
    ]
}
