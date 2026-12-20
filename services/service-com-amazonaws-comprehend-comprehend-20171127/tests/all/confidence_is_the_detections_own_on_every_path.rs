// SPDX-License-Identifier: CC0-1.0

//! ONE confidence per detection, computed from that detection in the document the
//! request carried — asserted across the WHOLE synchronous-inference surface at once
//! rather than one operation at a time.
//!
//! Every confidence-valued member these operations report (`Entity.Score`,
//! `PiiEntity.Score`, `DominantLanguage.Score`, the four `SentimentScore` members,
//! `PartOfSpeechTag.Score`, `ToxicContent.Score` and the overall `Toxicity`) is
//! documented as the analyser's confidence in THAT detection
//! (`smithy_query(query="shape",shape="Entity,PiiEntity,DominantLanguage,PartOfSpeechTag,ToxicContent,ToxicLabels",model_path="services/service-com-amazonaws-comprehend-comprehend-20171127/smithy-model/com-amazonaws-comprehend-comprehend-20171127.json")`),
//! so three things follow, and this suite asserts each of them over a TABLE of
//! operations:
//!
//! 1. A `BatchDetect*` call is a FAN-OUT: the member an entry carries is the member the
//!    single-document `Detect*` operation answers for that same text, to every digit the
//!    wire carries, and it does not depend on which position of the batch the document
//!    rode in. Asserted over every fan-out pair of the family.
//! 2. A member several detections share — the per-segment answers of one
//!    `DetectToxicContent` call — is each segment's OWN reading, so a segment answers the
//!    same whether it rides alone, first or last.
//! 3. The confidences of one answer are each detection's own: a document reporting
//!    several detections does not report one shared value short of certainty for all of
//!    them, and two documents of different material are not answered with one set of
//!    values. A confidence drawn from a pool attached to the response shape fails both.
//!    Exact certainty is the one value several detections may share, because it is what
//!    an analyser reports where no competing reading of the detection is left.
//!
//! No assertion compares a number with a recorded answer: every one is a relation
//! between answers this emulator computed, or between the members of one.

use serde_json::{json, Value};

use crate::batch_inference_calibration::{batch_results, distinct};
use crate::comprehend_client::Comprehend;

/// `(case, document)`. The rows differ along what the rule generalises over: how many
/// detections a document carries and of how many kinds, whether its values are written
/// as closed forms or as bare words, and whether it carries material of a polarity.
const DOCUMENTS: &[(&str, &str)] = &[
    (
        "a notice naming people, an organisation, a place and a date",
        "Dr. Jane Doe joined Example Corporation in Berlin on 14 March 2023.",
    ),
    (
        "a contact line of closed-form values",
        "Write to john.smith@example.com or call 555-0143 about invoice 4711.",
    ),
    (
        "an appraisal carrying both polarities",
        "The release notes were wonderful, although the outage on Tuesday was dreadful \
         for the team in Seattle.",
    ),
];

/// Every confidence a reported member carries, in report order.
///
/// A list member carries one confidence per detection, either directly (`Score`) or
/// under the structure that names what was detected (`PartOfSpeech.Score`); a structure
/// member (`SentimentScore`) carries one per modelled reading.
fn confidences(member: &Value) -> Vec<f64> {
    match member {
        Value::Array(detections) => detections
            .iter()
            .filter_map(|detection| {
                detection["Score"]
                    .as_f64()
                    .or_else(|| detection["PartOfSpeech"]["Score"].as_f64())
            })
            .collect(),
        Value::Object(readings) => readings.values().filter_map(Value::as_f64).collect(),
        _ => Vec::new(),
    }
}

/// Assert every confidence of `values` is on the scale the model reads it on: a
/// confidence, never an impossibility.
fn on_the_modelled_scale(case: &str, member: &str, values: &[f64]) {
    for value in values {
        assert!(
            *value > 0.0 && *value <= 1.0,
            "case {case:?}: expected every {member} confidence inside (0, 1], got \
             {value} in {values:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// 1. Every BatchDetect* entry is the single-document answer for its own document
// ---------------------------------------------------------------------------

/// One fan-out pair: `(case, the batched operation, the single-document operation, the
/// member both report, whether the request names the language)`.
///
/// `DetectDominantLanguage` is the one operation of the family that IDENTIFIES the
/// language, so its request carries no `LanguageCode`.
type FanOut = (&'static str, &'static str, &'static str, &'static str, bool);

/// The fan-out pairs of the synchronous family, one per confidence-valued member.
///
/// `BatchDetectTargetedSentiment` is left to the open issue that owns the entity set its
/// fan-out reports; the confidences of the pairs below are this suite's subject.
const FAN_OUTS: &[FanOut] = &[
    (
        "the dominant-language identification",
        "BatchDetectDominantLanguage",
        "DetectDominantLanguage",
        "Languages",
        false,
    ),
    (
        "the entity recognition",
        "BatchDetectEntities",
        "DetectEntities",
        "Entities",
        true,
    ),
    (
        "the key-phrase extraction",
        "BatchDetectKeyPhrases",
        "DetectKeyPhrases",
        "KeyPhrases",
        true,
    ),
    (
        "the sentiment distribution",
        "BatchDetectSentiment",
        "DetectSentiment",
        "SentimentScore",
        true,
    ),
    (
        "the part-of-speech tagging",
        "BatchDetectSyntax",
        "DetectSyntax",
        "SyntaxTokens",
        true,
    ),
];

/// The request body a batched call over `texts` carries.
fn batched_request(texts: &[&str], language: bool) -> Value {
    let mut body = json!({ "TextList": texts });
    if language {
        body["LanguageCode"] = json!("en");
    }
    body
}

/// The request body a single-document call over `text` carries.
fn single_request(text: &str, language: bool) -> Value {
    let mut body = json!({ "Text": text });
    if language {
        body["LanguageCode"] = json!("en");
    }
    body
}

#[tokio::test]
async fn every_batch_entry_carries_the_single_document_answer_for_its_own_document() {
    let comprehend = Comprehend::new();
    let forwards: Vec<&str> = DOCUMENTS.iter().map(|(_, text)| *text).collect();
    let backwards: Vec<&str> = forwards.iter().rev().copied().collect();
    let last = DOCUMENTS.len() - 1;

    for (family, batched, single, member, language) in FAN_OUTS {
        let in_order = batch_results(
            &comprehend,
            batched,
            &batched_request(&forwards, *language),
        )
        .await;
        let reversed = batch_results(
            &comprehend,
            batched,
            &batched_request(&backwards, *language),
        )
        .await;

        for (position, (document, text)) in DOCUMENTS.iter().enumerate() {
            let case = format!("{family} of {document}");
            let alone = comprehend
                .ok(single, &single_request(text, *language))
                .await[*member]
                .clone();
            let reported = confidences(&alone);
            assert!(
                !reported.is_empty(),
                "case {case:?}: expected {single} to report a confidence per detection \
                 in {member}, got {alone}"
            );
            on_the_modelled_scale(&case, member, &reported);

            assert_eq!(
                in_order[position][*member], alone,
                "case {case:?}: a batched document is analysed by the same path as a \
                 single one, so expected {alone}, got {}",
                in_order[position][*member]
            );
            assert_eq!(
                reversed[last - position][*member], alone,
                "case {case:?}: a document's answer is its own, so it does not depend \
                 on the position it rode in, expected {alone}, got {}",
                reversed[last - position][*member]
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 2. One DetectToxicContent segment is read from itself
// ---------------------------------------------------------------------------

/// The `ResultList` of one `DetectToxicContent` call over `segments`.
async fn toxicity_results(comprehend: &Comprehend, segments: &[&str]) -> Vec<Value> {
    let text_segments: Vec<Value> = segments
        .iter()
        .map(|text| json!({ "Text": text }))
        .collect();
    let output = comprehend
        .ok(
            "DetectToxicContent",
            &json!({ "LanguageCode": "en", "TextSegments": text_segments }),
        )
        .await;
    output["ResultList"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a ResultList array, got {output}"))
        .clone()
}

#[tokio::test]
async fn one_toxicity_result_is_the_reading_of_its_own_segment() {
    let comprehend = Comprehend::new();
    let forwards: Vec<&str> = DOCUMENTS.iter().map(|(_, text)| *text).collect();
    let backwards: Vec<&str> = forwards.iter().rev().copied().collect();
    let last = DOCUMENTS.len() - 1;

    let in_order = toxicity_results(&comprehend, &forwards).await;
    let reversed = toxicity_results(&comprehend, &backwards).await;
    assert_eq!(
        in_order.len(),
        DOCUMENTS.len(),
        "expected one result per submitted segment, got {in_order:?}"
    );

    for (position, (case, text)) in DOCUMENTS.iter().enumerate() {
        let alone = toxicity_results(&comprehend, &[text]).await;
        let reading = alone[0].clone();
        let labels = confidences(&reading["Labels"]);
        assert!(
            labels.len() > 1,
            "case {case:?}: expected one confidence per modelled content type, got \
             {reading}"
        );
        on_the_modelled_scale(case, "Labels[*].Score", &labels);
        on_the_modelled_scale(
            case,
            "Toxicity",
            &[reading["Toxicity"].as_f64().unwrap_or(f64::NAN)],
        );

        assert_eq!(
            in_order[position], reading,
            "case {case:?}: a segment is read from itself, so expected {reading}, got {}",
            in_order[position]
        );
        assert_eq!(
            reversed[last - position], reading,
            "case {case:?}: a segment's reading does not depend on the position it rode \
             in, expected {reading}, got {}",
            reversed[last - position]
        );
    }
}

// ---------------------------------------------------------------------------
// 3. The confidences of one answer are each detection's own
// ---------------------------------------------------------------------------

/// The operations of the bundle, as `(case, operation)`: every synchronous inference
/// that reports a confidence for a document it was handed.
const SINGLE_DOCUMENT_OPERATIONS: &[(&str, &str)] = &[
    ("the dominant-language identification", "DetectDominantLanguage"),
    ("the entity recognition", "DetectEntities"),
    ("the PII recognition", "DetectPiiEntities"),
    ("the sentiment distribution", "DetectSentiment"),
    ("the part-of-speech tagging", "DetectSyntax"),
    ("the toxicity analysis", "DetectToxicContent"),
];

/// How `operation` is asked about `text`.
fn request_for(operation: &str, text: &str) -> Value {
    match operation {
        "DetectDominantLanguage" => json!({ "Text": text }),
        "DetectToxicContent" => {
            json!({ "LanguageCode": "en", "TextSegments": [{ "Text": text }] })
        }
        _ => json!({ "Text": text, "LanguageCode": "en" }),
    }
}

/// Every confidence `operation` reports for one document, in report order: the overall
/// `Toxicity` is one of them, since it too is a confidence the segment's own reading
/// carries.
fn reported_by(operation: &str, answer: &Value) -> Vec<f64> {
    match operation {
        "DetectDominantLanguage" => confidences(&answer["Languages"]),
        "DetectEntities" | "DetectPiiEntities" => confidences(&answer["Entities"]),
        "DetectSentiment" => confidences(&answer["SentimentScore"]),
        "DetectSyntax" => confidences(&answer["SyntaxTokens"]),
        "DetectToxicContent" => {
            let result = &answer["ResultList"][0];
            let mut values = confidences(&result["Labels"]);
            values.extend(result["Toxicity"].as_f64());
            values
        }
        _ => Vec::new(),
    }
}

#[tokio::test]
async fn no_answer_reports_one_value_for_every_detection_it_carries() {
    let comprehend = Comprehend::new();

    for (family, operation) in SINGLE_DOCUMENT_OPERATIONS {
        let mut across: Vec<(&str, Vec<String>)> = Vec::new();
        for (document, text) in DOCUMENTS {
            let case = format!("{family} of {document}");
            let answer = comprehend.ok(operation, &request_for(operation, text)).await;
            let values = reported_by(operation, &answer);
            assert!(
                !values.is_empty(),
                "case {case:?}: expected {operation} to report a confidence per \
                 detection, got {answer}"
            );
            on_the_modelled_scale(&case, "Score", &values);

            // Several detections of ONE document are measured from their own material,
            // so they are not reported as one shared value short of certainty — which
            // is what a client ranking them to pick the best candidate reads. Exact
            // certainty is the one value several detections of a document may share: it
            // is what an analyser reports where no competing reading of the detection
            // is left, rather than a literal the response path supplied.
            let certain = |value: &f64| (value - 1.0).abs() < f64::EPSILON;
            if values.len() > 1 && !values.iter().all(certain) {
                assert!(
                    distinct(values.iter().copied()) > 1,
                    "case {case:?}: every detection is reported at the same confidence \
                     {values:?}, which is a constant of the response shape rather than \
                     evidence for the detection"
                );
            }
            across.push((
                document,
                values.iter().map(|value| format!("{value:.12}")).collect(),
            ));
        }

        // And two documents of different material are not answered with one set of
        // values either: the confidence follows the document it was read in.
        for pair in across.windows(2) {
            let (first, second) = (&pair[0], &pair[1]);
            assert_ne!(
                first.1, second.1,
                "case {family:?}: {:?} and {:?} are documents of different material, so \
                 they are not answered with one set of confidences, got {:?}",
                first.0, second.0, first.1
            );
        }
    }
}
