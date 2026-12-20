// SPDX-License-Identifier: CC0-1.0

//! A `KeyPhrase$Score` is the JOINT reading the span's own words make, not a measure of
//! how far the span reaches.
//!
//! The modelled member is "the level of confidence that Amazon Comprehend has in the
//! accuracy of the detection"
//! (`smithy_query(query="shape",shape="KeyPhrase",model_path="services/service-com-amazonaws-comprehend-comprehend-20171127/smithy-model/com-amazonaws-comprehend-comprehend-20171127.json")`),
//! and the detection is that the WHOLE reported span is one key noun phrase of the
//! submitted document. That claim is the conjunction of one claim per word the span
//! reaches over — each of them had to be read as part of that one phrase — so the
//! confidence is bounded above by every one of them: a span extended over a further word
//! states a strictly STRONGER claim and can therefore never be reported as the more
//! certain detection. A scorer that sums the span's words into one reading instead
//! reports the opposite, which ranks a document's phrases by which of them is longest —
//! a property of the span's size rather than of the analysis of it, and the ordering a
//! client ranking phrases by `Score` reads.
//!
//! One rule, asserted over a table whose rows differ along what it generalises over: how
//! many words the extension adds, where it adds them (in front of the span, inside it),
//! how many words the span already held, and which language's word classes read the
//! document (the part-of-speech chunker reads every value of the modelled
//! `SyntaxLanguageCode` enum, each with its own lexicon, so each is a row).
//!
//! Every row writes the bare span and the extended one in ONE document, so both are
//! weighed against the same material and what separates them is the extension alone.
//!
//! No assertion compares a number with a recorded answer: every one is a relation between
//! answers this emulator computed. The batched fan-out analyses one document exactly as
//! the single-document path does, so every row is read through both.

use std::collections::BTreeSet;

use serde_json::json;

use crate::comprehend_client::Comprehend;

/// `(case, language code, document, the bare span, the span the document extends it
/// into)`.
const EXTENDED_SPANS: &[(&str, &str, &str, &str, &str)] = &[
    (
        "a name the document also writes modified",
        "en",
        "Boston opened. Greater Boston closed.",
        "Boston",
        "Greater Boston",
    ),
    (
        "a determiner-opened phrase the document also writes as a compound",
        "en",
        "The budget rose. The migration budget rose.",
        "The budget",
        "The migration budget",
    ),
    (
        "a compound the document also writes with a further modifier",
        "en",
        "The processing service reads. The language processing service reads.",
        "The processing service",
        "The language processing service",
    ),
    (
        "a german noun phrase the document also writes with a modifier",
        "de",
        "Der Bericht, der genaue Bericht.",
        "Der Bericht",
        "der genaue Bericht",
    ),
    (
        "a spanish noun phrase the document also writes with a modifier",
        "es",
        "El informe, el informe anual.",
        "El informe",
        "el informe anual",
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
        !listed.is_empty(),
        "case {case:?}: expected the document's key phrases, got {single}"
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
            assert!(
                score > 0.0 && score < 1.0,
                "case {case:?}: a key phrase is a detection and never a certainty, so \
                 expected the confidence of {text:?} strictly inside (0, 1), got {score}"
            );
            (text, score)
        })
        .collect()
}

/// The confidence `reported` carries for the span written exactly `span`.
fn score_of(case: &str, span: &str, reported: &[(String, f64)]) -> f64 {
    reported
        .iter()
        .find(|(text, _)| text == span)
        .map(|(_, score)| *score)
        .unwrap_or_else(|| panic!("case {case:?}: expected the span {span:?} among {reported:?}"))
}

#[tokio::test]
async fn a_span_extended_over_a_further_word_is_never_the_more_certain_detection() {
    let comprehend = Comprehend::new();

    for (case, language, document, bare, extended) in EXTENDED_SPANS {
        let reported = phrases(&comprehend, case, language, document).await;
        let (bare_score, extended_score) = (
            score_of(case, bare, &reported),
            score_of(case, extended, &reported),
        );
        assert!(
            extended_score < bare_score,
            "case {case:?}: {extended:?} claims everything {bare:?} claims and one word \
             more, so expected its confidence strictly below that of {bare:?} rather \
             than raised by the material the extra word adds, got {extended_score} \
             against {bare_score} in {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_documents_phrases_are_not_ranked_by_how_far_each_one_reaches() {
    let comprehend = Comprehend::new();

    for (case, language, document, _, _) in EXTENDED_SPANS {
        let reported = phrases(&comprehend, case, language, document).await;
        let widest = reported
            .iter()
            .max_by_key(|(text, _)| text.split_whitespace().count())
            .map(|(text, score)| (text.clone(), *score))
            .unwrap_or_else(|| panic!("case {case:?}: expected the document's key phrases"));
        let highest = reported
            .iter()
            .map(|(_, score)| *score)
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(
            widest.1 < highest,
            "case {case:?}: the confidence answers how sure the analysis is of a span, \
             not how far that span reaches, so expected the document's widest phrase \
             {:?} below the highest confidence it reports, got {} against {highest} in \
             {reported:?}",
            widest.0,
            widest.1
        );
    }
}

/// The documents the cross-member check reads: one per analyser, written so each yields
/// several phrases.
const DOCUMENTS: &[(&str, &str, &str)] = &[
    (
        "an english document the chunker reads",
        "en",
        "The quarterly compliance report covers the migration budget and the gate.",
    ),
    (
        "a german document the content-run extractor reads",
        "de",
        "Der Quartalsbericht nennt den Haushalt und das Protokoll.",
    ),
];

#[tokio::test]
async fn no_key_phrase_confidence_is_a_value_another_inference_also_reports() {
    let comprehend = Comprehend::new();

    for (case, language, document) in DOCUMENTS {
        let reported = phrases(&comprehend, case, language, document).await;
        // Every digit the wire carries, so two members scored off one value are read as
        // the one value they share.
        let key_phrase_values: BTreeSet<String> = reported
            .iter()
            .map(|(_, score)| format!("{score:.12}"))
            .collect();
        assert_eq!(
            key_phrase_values.len(),
            reported.len(),
            "case {case:?}: a confidence follows the span's own words, so two phrases of \
             one document are not reported with one value, got {reported:?}"
        );

        // The same document's language identification answers a DIFFERENT question about
        // the whole document rather than about any of its spans, so no phrase can be
        // reported with a value that identification also returns: a float shared by two
        // unrelated annotations is the tell of a value table rather than of two analyses.
        // `DetectDominantLanguageRequest` models `Text` alone — inferring the language is
        // the operation's whole point — so the request carries nothing else.
        let languages = comprehend
            .ok("DetectDominantLanguage", &json!({ "Text": document }))
            .await;
        let identified: Vec<(String, String)> = languages["Languages"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected a Languages array, got {languages}"))
            .iter()
            .map(|candidate| {
                (
                    candidate["LanguageCode"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    format!("{:.12}", candidate["Score"].as_f64().unwrap_or(f64::NAN)),
                )
            })
            .collect();
        for (code, value) in &identified {
            assert!(
                !key_phrase_values.contains(value),
                "case {case:?}: the confidence that {code:?} is the document's language \
                 answers a different question than any of its key phrases, so expected \
                 no phrase reported with {value}, got {reported:?} against {identified:?}"
            );
        }
    }
}
