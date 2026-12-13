// SPDX-License-Identifier: CC0-1.0

//! What a `KeyPhrase$Score` is, as a CONVENTION over documents written here rather than
//! over one recorded answer.
//!
//! The modelled member is "the level of confidence that Amazon Comprehend has in the
//! accuracy of the detection"
//! (`smithy_query(query="shape",shape="KeyPhrase",model_path="services/service-com-amazonaws-comprehend-comprehend-20171127/smithy-model/com-amazonaws-comprehend-comprehend-20171127.json")`),
//! so it answers ONE question about ONE span: how sure the analysis is that this span
//! really is a key noun phrase of the submitted document. How IMPORTANT that span is to
//! the document — how often the document returns to it, how it ranks against the other
//! spans the document holds — is a different question, and this member does not answer
//! it.
//!
//! One rule, asserted over a table whose rows differ along what it generalises over: how
//! often the document repeats one of its phrases, how many phrases it holds, how long
//! they are, which function words they carry, and which language the document is read in
//! (the part-of-speech chunker reads `en`; every other code the modelled `LanguageCode`
//! enum admits is read by the content-run extractor, so each is a row).
//!
//! 1. Every phrase a document yields is reported as the near-certain detection it is:
//!    the analysis found a whole phrase of the document, so no span is reported
//!    hundredths below its siblings for being mentioned once, and a document's phrases
//!    stay inside one detection band.
//! 2. A client thresholding the list to drop noise keeps the same phrases the service
//!    reports: no plausible gate partitions a document whose phrases the analysis is
//!    equally sure of.
//! 3. Two spans of one document written differently are reported with two confidences:
//!    the value follows the span's own material, so it is never a literal recurring
//!    across unrelated phrases.
//!
//! The same rule holds for the batched fan-out, which analyses one document exactly as
//! the single-document path does, so every row is read through both. No assertion
//! compares a number with a recorded answer: every one is a relation between answers
//! this emulator computed.

use std::collections::BTreeMap;

use serde_json::json;

use crate::comprehend_client::Comprehend;

/// How close to certain a reported key phrase is.
///
/// A key phrase is a DETECTION, so its confidence is strictly below 1; it is a detection
/// the analysis made from a whole phrase of the document, so it sits just below it. This
/// floor is what a ranking reported in the member's place cannot clear: a ranking places
/// a document's least-prominent span a fraction of the way down the scale — hundredths
/// below its siblings — whatever the analysis makes of the span itself.
const NEAR_CERTAIN: f64 = 0.99;

/// The widest a document's own phrases may spread apart.
///
/// Two phrases of one document are two detections resting on their own material, so they
/// are separated by the material each is written with — in the thousandths and below, the
/// room [`NEAR_CERTAIN`] leaves. A spread beyond this band is the signature of a
/// within-document ranking reported as a confidence.
const DETECTION_BAND: f64 = 0.01;

/// The confidence gates a client sets to drop noise from a key-phrase list before
/// indexing, tagging or displaying what is left.
const THRESHOLDS: &[f64] = &[0.95, 0.99];

/// `(case, language code, document)`.
///
/// The rows differ in how often the document repeats one of its phrases (never, twice,
/// three times), in how many phrases it holds, in how long they are, in which function
/// words they carry, and in the language they are read in. Every document writes a phrase
/// it mentions ONCE beside phrases it returns to, which is where a confidence sourced from
/// a within-document ranking shows.
const DOCUMENTS: &[(&str, &str, &str)] = &[
    (
        "a repeated head beside a span mentioned once",
        "en",
        "The migration plan describes the migration schedule and the migration budget. \
         A note follows.",
    ),
    (
        "one subject carried through the document",
        "en",
        "The language processing service reads the language processing request and \
         writes a summary.",
    ),
    (
        "spans the document supports alike",
        "en",
        "The report lists a table. The summary lists a figure.",
    ),
    (
        "a long phrase beside a short one the document repeats",
        "en",
        "The quarterly compliance report covers the gate. The gate opened. The gate \
         closed.",
    ),
    (
        "a bare name beside a determiner-opened phrase",
        "en",
        "Boston closed the gate.",
    ),
    (
        "a german document read by the content-run extractor",
        "de",
        "Der Quartalsbericht nennt den Haushalt. Der Haushalt bleibt offen.",
    ),
    (
        "a spanish document read by the content-run extractor",
        "es",
        "El informe trimestral cita el presupuesto. El presupuesto sigue abierto.",
    ),
];

/// Every `(Text, Score)` the single-document and the batched path report for `document`,
/// asserted to be the same list on both.
async fn phrases(
    comprehend: &Comprehend,
    case: &str,
    language: &str,
    document: &str,
) -> Vec<(String, f64)> {
    let single = comprehend
        .ok(
            "DetectKeyPhrases",
            &json!({ "Text": document, "LanguageCode": language }),
        )
        .await;
    let batched = comprehend
        .ok(
            "BatchDetectKeyPhrases",
            &json!({ "TextList": [document], "LanguageCode": language }),
        )
        .await;
    assert_eq!(
        single["KeyPhrases"], batched["ResultList"][0]["KeyPhrases"],
        "case {case:?}: one document is analysed alike alone and in a batch, so the \
         confidences are one answer, got {single} against {batched}"
    );

    let listed = single["KeyPhrases"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected a KeyPhrases array, got {single}"));
    assert!(
        listed.len() > 1,
        "case {case:?}: expected the document's phrases, got {single}"
    );
    listed
        .iter()
        .map(|phrase| {
            let text = phrase["Text"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected KeyPhrase.Text, got {phrase}"))
                .to_string();
            let score = phrase["Score"]
                .as_f64()
                .unwrap_or_else(|| panic!("case {case:?}: expected KeyPhrase.Score, got {phrase}"));
            (text, score)
        })
        .collect()
}

#[tokio::test]
async fn every_key_phrase_is_reported_as_the_detection_the_analysis_made() {
    let comprehend = Comprehend::new();

    for (case, language, document) in DOCUMENTS {
        let reported = phrases(&comprehend, case, language, document).await;
        for (text, score) in &reported {
            assert!(
                *score > 0.0 && *score < 1.0,
                "case {case:?}: a key phrase is a detection and never a certainty, so \
                 expected the confidence of {text:?} strictly inside (0, 1), got {score} \
                 in {reported:?}"
            );
            assert!(
                *score > NEAR_CERTAIN,
                "case {case:?}: the analysis found {text:?} as a whole phrase of the \
                 document, so expected its confidence above {NEAR_CERTAIN} rather than \
                 placed by how prominent the span is among the document's others, got \
                 {score} in {reported:?}"
            );
        }
        let highest = reported
            .iter()
            .map(|(_, score)| *score)
            .fold(f64::NEG_INFINITY, f64::max);
        let lowest = reported
            .iter()
            .map(|(_, score)| *score)
            .fold(f64::INFINITY, f64::min);
        assert!(
            highest - lowest < DETECTION_BAND,
            "case {case:?}: the document's phrases are detections the analysis is \
             equally sure of, so expected them within {DETECTION_BAND} of each other \
             rather than spread by a ranking, got {lowest} to {highest} in {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_client_threshold_keeps_every_phrase_the_document_yields() {
    let comprehend = Comprehend::new();

    for (case, language, document) in DOCUMENTS {
        let reported = phrases(&comprehend, case, language, document).await;
        for threshold in THRESHOLDS {
            let dropped: Vec<&(String, f64)> = reported
                .iter()
                .filter(|(_, score)| *score < *threshold)
                .collect();
            assert!(
                dropped.is_empty(),
                "case {case:?}: a gate at {threshold} drops noise, not the phrases the \
                 analysis found, so expected the whole list to survive it, got \
                 {dropped:?} dropped out of {reported:?}"
            );
        }
    }
}

#[tokio::test]
async fn two_phrases_of_one_document_never_share_a_confidence() {
    let comprehend = Comprehend::new();

    for (case, language, document) in DOCUMENTS {
        let reported = phrases(&comprehend, case, language, document).await;
        // The document's DISTINCT spans: two occurrences of one spelling are one span's
        // material read twice, so they carry one value; what may not recur is a value
        // standing for two spans the document writes differently.
        let mut by_text: BTreeMap<&str, f64> = BTreeMap::new();
        for (text, score) in &reported {
            by_text.insert(text.as_str(), *score);
        }
        let mut values: Vec<String> = by_text
            .values()
            // Every digit the wire carries, so two spans scored off one value are read
            // as the one value they share.
            .map(|score| format!("{score:.12}"))
            .collect();
        values.sort();
        let before = values.len();
        values.dedup();
        assert_eq!(
            values.len(),
            before,
            "case {case:?}: a confidence follows the span's own material, so two spans \
             the document writes differently are not reported with one value, got \
             {by_text:?}"
        );
    }
}
