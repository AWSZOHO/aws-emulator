// SPDX-License-Identifier: CC0-1.0

//! `DetectEntities` reads a document in the LANGUAGE the request names, for every
//! language the modelled `LanguageCode` enum names.
//!
//! RULE: the pre-trained recognizer answers 200 with the entities of the submitted
//! document for ANY value of that enum, with each entity's `BeginOffset`/`EndOffset`
//! indexing the document in code points; the modelled `UnsupportedLanguageException`
//! — "Amazon Comprehend can't process the language of the input text" — reports a
//! language OUTSIDE the set, never a member of it.
//!
//! What a recognizer can read off a document is a property of the SCRIPT it is
//! written in, so the rows below differ along the writing system as well as the
//! language: a cased script (the Latin-script languages, where a capital away from
//! the start of a sentence marks a name), a cased script whose orthography
//! capitalises every noun (German, where it marks none), and the scripts that carry
//! no capital at all (Japanese, Chinese in both its scripts, Korean, Arabic, Hindi),
//! where the evidence is the language's own name lists and the words it writes beside
//! a name. Every value of the enum is a row, which the suite asserts.
//!
//! The offsets are checked by SLICING the submitted document in characters: every row
//! but the English one is written with characters outside ASCII, so a byte offset
//! reported where a character offset is modelled fails here.

use serde_json::json;
use service_com_amazonaws_comprehend_comprehend_20171127::ops::types::{
    ENTITY_TYPE_VALUES, LANGUAGE_CODE_VALUES,
};

use crate::comprehend_client::{error_code, Comprehend};

/// One row: `(the LanguageCode, a document in that language, an entity the recognizer
/// must find in it as (Text, Type))`.
type Row = (&'static str, &'static str, (&'static str, &'static str));

/// One document per value of the modelled `LanguageCode` enum, each written in that
/// language, with a name the document itself spells out.
const DOCUMENTS: &[Row] = &[
    (
        "en",
        "Jane Doe lives in Seattle with her family.",
        ("Seattle", "LOCATION"),
    ),
    (
        "es",
        "Jane Doe vive en Madrid desde hace muchos años con su familia.",
        ("Madrid", "LOCATION"),
    ),
    (
        "de",
        "Jane Doe wohnt seit vielen Jahren mit ihrer Familie in Berlin.",
        ("Berlin", "LOCATION"),
    ),
    (
        "fr",
        "Marie Dupont habite à Paris depuis dix ans.",
        ("Paris", "LOCATION"),
    ),
    (
        "it",
        "Marco Rossi vive a Roma da molti anni.",
        ("Roma", "LOCATION"),
    ),
    (
        "pt",
        "Ana Silva mora em Lisboa há muitos anos.",
        ("Lisboa", "LOCATION"),
    ),
    (
        "ja",
        "田中さんは東京に住んでいます。",
        ("東京", "LOCATION"),
    ),
    ("zh", "李明在北京工作。", ("北京", "LOCATION")),
    ("zh-TW", "他在台北工作。", ("台北", "LOCATION")),
    ("ko", "홍길동씨는 서울에 삽니다.", ("서울", "LOCATION")),
    (
        "ar",
        "يعيش محمد في القاهرة منذ سنوات.",
        ("القاهرة", "LOCATION"),
    ),
    ("hi", "राहुल दिल्ली में रहता है।", ("दिल्ली", "LOCATION")),
];

/// The `(Text, Type)` of every entity reported for `document` in `code`, after
/// checking that each one's offsets slice the document to its own text.
async fn entities(comprehend: &Comprehend, code: &str, document: &str) -> Vec<(String, String)> {
    let (status, body) = comprehend
        .call(
            "DetectEntities",
            &json!({ "Text": document, "LanguageCode": code }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {code:?}: every value of the LanguageCode enum is analysed, expected 200, \
         got {status}: {body}"
    );
    let reported = body["Entities"]
        .as_array()
        .unwrap_or_else(|| panic!("case {code:?}: expected an Entities list, got {body}"))
        .clone();

    let characters: Vec<char> = document.chars().collect();
    let mut found = Vec::new();
    for entity in &reported {
        let text = entity["Text"].as_str().unwrap_or_default().to_string();
        let entity_type = entity["Type"].as_str().unwrap_or_default().to_string();
        let begin = entity["BeginOffset"].as_u64().unwrap_or_default() as usize;
        let end = entity["EndOffset"].as_u64().unwrap_or_default() as usize;
        assert!(
            begin < end && end <= characters.len(),
            "case {code:?}: expected a non-empty span inside the {} characters of \
             {document:?}, got {entity}",
            characters.len()
        );
        let spanned: String = characters[begin..end].iter().collect();
        assert_eq!(
            spanned, text,
            "case {code:?}: the offsets of {entity} must index {document:?} in code \
             points and span the entity's own text"
        );
        assert!(
            ENTITY_TYPE_VALUES.contains(&entity_type.as_str()),
            "case {code:?}: {entity_type:?} is outside the modelled EntityType set, got \
             {entity}"
        );
        let score = entity["Score"].as_f64().unwrap_or_default();
        assert!(
            score > 0.0 && score <= 1.0,
            "case {code:?}: expected a Score in (0, 1], got {entity}"
        );
        found.push((text, entity_type));
    }
    found
}

#[tokio::test]
async fn every_modelled_language_is_analysed_in_its_own_script() {
    let comprehend = Comprehend::new();

    let covered: Vec<&str> = DOCUMENTS.iter().map(|(code, _, _)| *code).collect();
    for code in LANGUAGE_CODE_VALUES {
        assert!(
            covered.contains(code),
            "case {code:?}: every value of the LanguageCode enum needs a row, covered: \
             {covered:?}"
        );
    }

    for (code, document, (text, entity_type)) in DOCUMENTS {
        let found = entities(&comprehend, code, document).await;
        assert!(
            found
                .iter()
                .any(|(reported, reported_type)| reported == text
                    && reported_type == entity_type),
            "case {code:?}: expected {text:?} as {entity_type} in {document:?}, got \
             {found:?}"
        );
    }
}

/// RULE: the answer is a function of the document and the language alone, so a
/// repeated call reports the same entities and the analysis changes nothing a later
/// caller reads.
#[tokio::test]
async fn repeating_a_call_in_any_language_reports_the_same_entities() {
    let comprehend = Comprehend::new();

    for (code, document, _) in DOCUMENTS {
        let first = entities(&comprehend, code, document).await;
        let second = entities(&comprehend, code, document).await;
        assert_eq!(
            first, second,
            "case {code:?}: expected the same entities for {document:?} on a repeated \
             call"
        );
    }
}

/// RULE: a document in a language whose orthography capitalises every common noun
/// carries no name evidence in a capital, so a capitalised common noun of such a
/// document is not reported as a name — while the names its lexicons spell out still
/// are.
#[tokio::test]
async fn a_capital_names_nothing_where_the_orthography_puts_one_on_every_noun() {
    let comprehend = Comprehend::new();

    // The same sentence in German and in English. Its nouns — the German ones
    // capitalised as that orthography demands — are common nouns in both.
    let german = "Der Bericht über die Lieferung erreichte das Büro in Hamburg.";
    let english = "The report about the delivery reached the office in Hamburg.";

    let found = entities(&comprehend, "de", german).await;
    for (text, entity_type) in &found {
        assert_eq!(
            text, "Hamburg",
            "case \"de\": only the name the lexicon spells out is reported, got \
             {text:?} as {entity_type} among {found:?}"
        );
    }
    assert!(
        found
            .iter()
            .any(|(text, entity_type)| text == "Hamburg" && entity_type == "LOCATION"),
        "case \"de\": expected Hamburg as LOCATION in {german:?}, got {found:?}"
    );

    // The English row is the control: the same place is read there too, so what the
    // German row asserts is the orthography and not a lexicon that holds nothing.
    let found = entities(&comprehend, "en", english).await;
    assert!(
        found
            .iter()
            .any(|(text, entity_type)| text == "Hamburg" && entity_type == "LOCATION"),
        "case \"en\": expected Hamburg as LOCATION in {english:?}, got {found:?}"
    );
}

/// RULE: a `LanguageCode` outside the modelled enum is refused by the enum
/// validation — 400 `ValidationException` — and never served.
#[tokio::test]
async fn a_language_code_outside_the_modelled_enum_is_refused() {
    let comprehend = Comprehend::new();

    for code in ["xx", "EN", "english", "zh-tw", ""] {
        let (status, body) = comprehend
            .call(
                "DetectEntities",
                &json!({ "Text": "Jane Doe visited Seattle.", "LanguageCode": code }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {code:?}: expected 400 for a value outside the LanguageCode enum, got \
             {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {code:?}: a value outside the enum is the validator's refusal, got \
             {body}"
        );
    }
}
