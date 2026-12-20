// SPDX-License-Identifier: CC0-1.0

//! Every annotation a synchronous inference call reports is read off the SUBMITTED
//! document, and every tag it reports carries the certainty the evidence for that tag
//! really gives it.
//!
//! Two rules, asserted over a table of documents rather than over one:
//!
//! 1. An annotation names a substring of the document it was read in. `KeyPhrase`,
//!    `SyntaxToken`, `Entity` and `TargetedSentimentMention` each carry `Text` beside
//!    `BeginOffset`/`EndOffset`, documented as "the zero-based offset … in the input
//!    text", so slicing the submitted document at an annotation's own offsets must
//!    give back that annotation's own `Text`, and the span must lie inside the
//!    document — for a one-sentence document, for a multi-sentence one, for a document
//!    written outside ASCII and for a document of thousands of words alike.
//!
//! 2. `PartOfSpeechTag$Score` is "the confidence that Amazon Comprehend has that the
//!    part of speech was correctly identified", so it is the confidence in THAT
//!    tagging decision. A capital is evidence about how a word is USED and not about
//!    its class — English capitalises common nouns inside a title, a heading or a
//!    compound borrowed from a language that capitalises its nouns — so a word
//!    NOTHING but a capital speaks for leaves the common-noun reading open and cannot
//!    be reported as a certainty, while a word a word class claims outright, and a
//!    token its own characters decide, can.
//!
//! The documents below include the degenerate ones a caller is free to submit: a
//! document of one repeated pair of nouns filling the whole real-time quota, and a
//! capitalised compound repeated until the quota is full. Neither may come back with
//! an annotation that is not a span of it.

use serde_json::{json, Value};

use crate::comprehend_client::Comprehend;

/// The real-time per-document quota every synchronous inference call of this service
/// enforces, in UTF-8 bytes (`crate::realtime_text_quotas`).
const QUOTA_BYTES: usize = 5_000;

/// A document of one alternating noun pair, written on with no punctuation until the
/// real-time quota is full: the degenerate input a phrase chunker reaching to wherever
/// nominal material stops has to stay inside.
fn repeated_nouns() -> String {
    let mut text = String::new();
    let mut index = 0usize;
    while text.len() < QUOTA_BYTES {
        text.push_str(if index.is_multiple_of(2) { "river" } else { "stone" });
        text.push(' ');
        index += 1;
    }
    text.truncate(QUOTA_BYTES);
    text
}

/// A document written outside ASCII: a capitalised German compound — a COMMON noun in
/// a language that capitalises every one of them — repeated until the quota is full,
/// with an unbroken run of one letter behind it. Its UTF-8 length and its character
/// length differ, which is where an annotation reported at a byte offset shows.
fn capitalised_compound() -> String {
    let word = "Grundstücksverkehrsgenehmigungszuständigkeitsübertragungsverordnung";
    let mut text = String::new();
    while text.len() + word.len() < QUOTA_BYTES {
        text.push_str(word);
        text.push(' ');
    }
    while text.len() < QUOTA_BYTES {
        text.push('x');
    }
    text
}

/// The documents both rules are asserted over: a single clause, a document of two
/// sentences carrying names, a place and a mail address, a document whose nominals run
/// on without punctuation, and a document written outside ASCII.
fn documents() -> Vec<(&'static str, String)> {
    vec![
        ("one clause", "Dogs bark loudly.".to_string()),
        (
            "two sentences with names, a place and a mail address",
            "Amazon Comprehend is a natural language processing service that uses machine \
             learning to find insights and relationships in text. John Smith works at \
             Example Corp in Seattle and can be reached at john.smith@example.com."
                .to_string(),
        ),
        (
            "a clause whose nominals the document writes on",
            "The harbor ferry leaves at noon.".to_string(),
        ),
        ("nominals written on to the quota", repeated_nouns()),
        ("a capitalised compound to the quota", capitalised_compound()),
    ]
}

/// The annotation lists a document's own spans are reported in, as
/// `(operation, the member holding the annotations, how to reach each annotation)`.
///
/// `DetectTargetedSentiment` nests its spans one level down — an entity is a
/// co-reference GROUP and each of its `Mentions` is the span — so it is walked
/// separately below.
const SPAN_MEMBERS: &[(&str, &str)] = &[
    ("DetectKeyPhrases", "KeyPhrases"),
    ("DetectSyntax", "SyntaxTokens"),
    ("DetectEntities", "Entities"),
    ("DetectPiiEntities", "Entities"),
];

/// The document sliced at `begin..end`, counted in CHARACTERS: an offset is "the
/// zero-based offset from the beginning of the source text", which is a position in
/// the text and not in its encoding.
fn sliced(document: &str, begin: usize, end: usize) -> String {
    document
        .chars()
        .skip(begin)
        .take(end.saturating_sub(begin))
        .collect()
}

/// Assert that `annotation` names the slice of `document` its own offsets point at.
///
/// `DetectPiiEntities` reports a span with no `Text` member — the model gives
/// `PiiEntity` offsets and a `Type` only — so a span carrying no `Text` is checked for
/// its bounds alone.
fn assert_span(case: &str, at: &str, document: &str, annotation: &Value) {
    let characters = document.chars().count();
    let begin = annotation["BeginOffset"].as_u64().unwrap_or_else(|| {
        panic!("case {case:?}: {at}: expected a BeginOffset, got {annotation}")
    }) as usize;
    let end = annotation["EndOffset"].as_u64().unwrap_or_else(|| {
        panic!("case {case:?}: {at}: expected an EndOffset, got {annotation}")
    }) as usize;
    assert!(
        begin < end && end <= characters,
        "case {case:?}: {at}: expected a span inside the {characters}-character \
         document, got {begin}..{end}"
    );
    if let Some(text) = annotation["Text"].as_str() {
        let slice = sliced(document, begin, end);
        assert_eq!(
            slice, text,
            "case {case:?}: {at}: the document sliced at {begin}..{end} must be the \
             annotation's own Text, got {slice:?} for {text:?}"
        );
    }
}

#[tokio::test]
async fn every_annotation_names_the_submitted_document_at_its_own_offsets() {
    let comprehend = Comprehend::new();

    for (case, document) in documents() {
        assert!(
            document.len() <= QUOTA_BYTES,
            "case {case:?}: the document has to fit the real-time quota, got {} bytes",
            document.len()
        );

        for (operation, member) in SPAN_MEMBERS {
            let answer = comprehend
                .ok(
                    operation,
                    &json!({ "Text": document, "LanguageCode": "en" }),
                )
                .await;
            let annotations = answer[*member].as_array().unwrap_or_else(|| {
                panic!("case {case:?}: {operation}: expected {member}, got {answer}")
            });
            for (index, annotation) in annotations.iter().enumerate() {
                assert_span(
                    case,
                    &format!("{operation}.{member}[{index}]"),
                    &document,
                    annotation,
                );
            }
        }

        let answer = comprehend
            .ok(
                "DetectTargetedSentiment",
                &json!({ "Text": document, "LanguageCode": "en" }),
            )
            .await;
        let groups = answer["Entities"].as_array().unwrap_or_else(|| {
            panic!("case {case:?}: DetectTargetedSentiment: expected Entities, got {answer}")
        });
        for (group, entity) in groups.iter().enumerate() {
            let mentions = entity["Mentions"].as_array().unwrap_or_else(|| {
                panic!("case {case:?}: Entities[{group}]: expected Mentions, got {entity}")
            });
            assert!(
                !mentions.is_empty(),
                "case {case:?}: Entities[{group}]: a co-reference group holds at least \
                 the mention it was opened for, got {entity}"
            );
            for (index, mention) in mentions.iter().enumerate() {
                assert_span(
                    case,
                    &format!("DetectTargetedSentiment.Entities[{group}].Mentions[{index}]"),
                    &document,
                    mention,
                );
            }
        }
    }
}

/// What the evidence for a token's class is, and therefore whether the analysis can be
/// CERTAIN of it: `(case, document, the token, the tag it is reported with, whether a
/// second reading competes for it)`.
///
/// The rows span the kinds of evidence the tagger reads — a word class the closed-class
/// lexicon claims, a token its own Unicode categories decide, a word English's own
/// common-noun class holds, a derivational suffix, an all-capital abbreviation, and a
/// capital with nothing behind it — and the capital-only rows differ in length, in
/// script and in the position they stand in, because the rule is about the EVIDENCE
/// and not about any one word.
const TOKEN_EVIDENCE: &[(&str, &str, &str, &str, bool)] = &[
    (
        "a word the closed-class lexicon claims",
        "The clerk filed it today.",
        "The",
        "DET",
        false,
    ),
    (
        "a token its own Unicode categories decide",
        "The clerk filed it today.",
        ".",
        "PUNCT",
        false,
    ),
    (
        "a word English's own common-noun class holds",
        "The clerk filed it today.",
        "clerk",
        "NOUN",
        false,
    ),
    (
        "an all-capital abbreviation, which is no way to write a common noun",
        "The team met in Seattle, WA last week.",
        "WA",
        "PROPN",
        false,
    ),
    (
        "a capitalised coinage of many characters",
        "The delegates from Qwertzuiopasd arrived today.",
        "Qwertzuiopasd",
        "PROPN",
        true,
    ),
    (
        "a short capitalised coinage",
        "The team shipped Zyx last week.",
        "Zyx",
        "PROPN",
        true,
    ),
    (
        "a capitalised compound borrowed from a language that capitalises its nouns",
        "The clerk cited Grundbuchordnung at length.",
        "Grundbuchordnung",
        "PROPN",
        true,
    ),
];

/// Every `(token text, tag, score)` of `text`, as `DetectSyntax` reports them.
async fn tagged(comprehend: &Comprehend, case: &str, text: &str) -> Vec<(String, String, f64)> {
    let answer = comprehend
        .ok("DetectSyntax", &json!({ "Text": text, "LanguageCode": "en" }))
        .await;
    answer["SyntaxTokens"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected SyntaxTokens, got {answer}"))
        .iter()
        .map(|token| {
            (
                token["Text"].as_str().unwrap_or_default().to_string(),
                token["PartOfSpeech"]["Tag"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                token["PartOfSpeech"]["Score"].as_f64().unwrap_or(f64::NAN),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_tagging_carries_the_certainty_its_own_evidence_gives_it() {
    let comprehend = Comprehend::new();

    for (case, text, word, expected_tag, contested) in TOKEN_EVIDENCE {
        let tokens = tagged(&comprehend, case, text).await;
        let (_, tag, score) = tokens
            .iter()
            .find(|(token, _, _)| token == word)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the token {word:?} among {tokens:?}")
            });
        assert_eq!(
            tag, expected_tag,
            "case {case:?}: expected {word:?} tagged {expected_tag}, got {tag} in {tokens:?}"
        );
        assert!(
            *score > 0.0 && *score <= 1.0,
            "case {case:?}: expected a Score inside (0, 1] for {word:?}, got {score}"
        );
        if *contested {
            assert!(
                *score < 1.0,
                "case {case:?}: nothing but a capital speaks for {word:?}, so the \
                 common-noun reading stays open and the tagging is no certainty, got \
                 {score}"
            );
        } else {
            assert_eq!(
                *score, 1.0,
                "case {case:?}: the class of {word:?} rests on evidence about the word \
                 itself and nothing competes for it, so the analysis is certain of it, \
                 got {score}"
            );
        }
    }
}

#[tokio::test]
async fn a_capital_alone_never_outranks_the_evidence_a_word_class_gives() {
    let comprehend = Comprehend::new();
    // One document carrying both kinds of capitalised word: a name the recogniser's own
    // lexicon holds and a coinage nothing but the capital speaks for. The analysis is
    // more certain of the first than of the second, whatever else the two share.
    let case = "a known name beside a coinage";
    let tokens = tagged(
        &comprehend,
        case,
        "The delegates from Seattle met Qwertzuiopasd today.",
    )
    .await;
    let score_of = |word: &str| {
        tokens
            .iter()
            .find(|(token, _, _)| token == word)
            .map(|(_, _, score)| *score)
            .unwrap_or_else(|| panic!("case {case:?}: expected {word:?} among {tokens:?}"))
    };
    let known = score_of("Seattle");
    let coined = score_of("Qwertzuiopasd");
    assert!(
        known > coined,
        "case {case:?}: a name a lexicon holds is read off the word and a coinage off \
         the orthography alone, so expected Seattle above Qwertzuiopasd, got {known} \
         against {coined}"
    );
}

/// The synchronous families whose batch form is a FAN-OUT of the single-document one,
/// as `(batch operation, single-document operation, the member each result carries)`.
const FAN_OUT: &[(&str, &str, &str)] = &[
    (
        "BatchDetectDominantLanguage",
        "DetectDominantLanguage",
        "Languages",
    ),
    ("BatchDetectKeyPhrases", "DetectKeyPhrases", "KeyPhrases"),
    ("BatchDetectSyntax", "DetectSyntax", "SyntaxTokens"),
    ("BatchDetectEntities", "DetectEntities", "Entities"),
    (
        "BatchDetectTargetedSentiment",
        "DetectTargetedSentiment",
        "Entities",
    ),
];

#[tokio::test]
async fn a_batched_document_is_answered_with_the_single_document_answer() {
    let comprehend = Comprehend::new();
    let batch: Vec<String> = documents()
        .into_iter()
        .filter(|(_, document)| document.len() < 200)
        .map(|(_, document)| document)
        .collect();

    for (batch_operation, operation, member) in FAN_OUT {
        let mut request = json!({ "TextList": batch });
        if *batch_operation != "BatchDetectDominantLanguage" {
            request["LanguageCode"] = json!("en");
        }
        let answer = comprehend.ok(batch_operation, &request).await;
        let results = answer["ResultList"].as_array().unwrap_or_else(|| {
            panic!("{batch_operation}: expected a ResultList, got {answer}")
        });
        assert_eq!(
            results.len(),
            batch.len(),
            "{batch_operation}: every accepted document is answered, got {answer}"
        );

        for (index, document) in batch.iter().enumerate() {
            let mut single = json!({ "Text": document });
            if *operation != "DetectDominantLanguage" {
                single["LanguageCode"] = json!("en");
            }
            let alone = comprehend.ok(operation, &single).await;
            assert_eq!(
                results[index]["Index"].as_u64(),
                Some(index as u64),
                "{batch_operation}: result {index} carries its document's own position, \
                 got {answer}"
            );
            assert_eq!(
                results[index][*member], alone[*member],
                "{batch_operation}: document {index} is the document it is, so the \
                 batched {member} must be the answer {operation} gives it alone, got \
                 {} against {}",
                results[index][*member], alone[*member]
            );
        }
    }
}
