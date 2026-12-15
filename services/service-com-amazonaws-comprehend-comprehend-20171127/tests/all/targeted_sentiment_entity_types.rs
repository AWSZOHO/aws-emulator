// SPDX-License-Identifier: CC0-1.0

//! What `TargetedSentimentMention$Type` reports for a mention the document writes as a
//! COMMON NOUN, on the single-document path and through the batch fan-out.
//!
//! The rule asserted here: `Type` is "the type of the entity", so the member a mention
//! carries is the CLASS of the thing that mention's span denotes, decided from the span
//! in its document; `OTHER` is the residual class — the member a span none of the named
//! `TargetedSentimentEntityType` members holds falls back to — and not the value a
//! mention gets when nothing classified it. A name is typed by what the document shows
//! about it (a recognition, an honorific, a legal-entity suffix, a calendar name); what
//! a common noun denotes is the word itself, so the word types it.
//!
//! The rows span the classes the rule generalises over rather than the one the recorded
//! divergence named: people, bodies, buildings, places, happenings, calendar periods,
//! amounts and properties, each with the residual rows that must stay `OTHER`, and the
//! plural forms English writes those nouns in. Every batched row is read back through
//! `BatchDetectTargetedSentiment` as well, because the batch is a fan-out over the same
//! analyser: document `i`'s entities are what the single-document path answers for that
//! text.

use serde_json::{json, Value};
use service_com_amazonaws_comprehend_comprehend_20171127::ops::types::TARGETED_SENTIMENT_ENTITY_TYPE_VALUES;

use crate::comprehend_client::Comprehend;

/// The single-document operation.
const SINGLE: &str = "DetectTargetedSentiment";
/// The batched operation, a fan-out over the same analyser.
const BATCH: &str = "BatchDetectTargetedSentiment";
/// The one language targeted sentiment reads.
const LANGUAGE: &str = "en";

/// `(case, document, the mention the document writes as a common noun, the modelled
/// member that mention must carry)`.
///
/// Each row names a class the modelled enum holds, with a noun that class plainly
/// holds; the last two rows are the control — a noun no named class holds, which must
/// come back as the residual `OTHER`, so a response typing every common noun alike
/// cannot pass either direction of the rule.
type TypeRow = (&'static str, &'static str, &'static str, &'static str);

/// The classified rows. Deliberately not the noun the recorded divergence named: the
/// rule is about the class a span denotes, so the table tests entries the report did
/// not cite as well as the one it did (`the staff`).
const CLASSIFIED: &[TypeRow] = &[
    (
        "a group of people",
        "The staff were helpful and kind.",
        "staff",
        "PERSON",
    ),
    (
        "a person named by their role",
        "The driver arrived very late.",
        "driver",
        "PERSON",
    ),
    (
        "a body named by the kind of body it is",
        "The airline cancelled it without warning.",
        "airline",
        "ORGANIZATION",
    ),
    (
        "a building",
        "The airport was crowded and noisy.",
        "airport",
        "FACILITY",
    ),
    (
        "a place",
        "The city was beautiful in spring.",
        "city",
        "LOCATION",
    ),
    (
        "a happening",
        "The wedding was wonderful.",
        "wedding",
        "EVENT",
    ),
    (
        "a calendar period",
        "The weekend was quiet.",
        "weekend",
        "DATE",
    ),
    (
        "a quantified amount",
        "The total was wrong again.",
        "total",
        "QUANTITY",
    ),
    (
        "a property of something",
        "The price was reasonable.",
        "price",
        "ATTRIBUTE",
    ),
    (
        "a thing no named class holds",
        "The parcel arrived undamaged.",
        "parcel",
        "OTHER",
    ),
    (
        "another thing no named class holds",
        "The invoice was clear enough.",
        "invoice",
        "OTHER",
    ),
];

/// The plural rows: a plural denotes what its singular denotes, so it carries the same
/// class. They differ along the plural English writes — `-s`, `-es` and `-ies` — and
/// the last is the one English writes without a suffix at all.
const PLURALS: &[TypeRow] = &[
    (
        "a plural in -s",
        "The drivers were polite.",
        "drivers",
        "PERSON",
    ),
    (
        "a plural in -es",
        "The coaches were late.",
        "coaches",
        "PERSON",
    ),
    (
        "a plural in -ies",
        "The cities were crowded.",
        "cities",
        "LOCATION",
    ),
    (
        "a plural written with no suffix",
        "The children were noisy.",
        "children",
        "PERSON",
    ),
];

/// The request body of a single-document call.
fn document(text: &str) -> Value {
    json!({ "Text": text, "LanguageCode": LANGUAGE })
}

/// Every mention of one `Entities` array, as `(Text, Type, Score)`, with each
/// mention's `Text` checked against the characters its own offsets delimit and its
/// `Type` checked to be a modelled member.
fn mentions_of(case: &str, text: &str, entities: &Value) -> Vec<(String, String, f64)> {
    let characters: Vec<char> = text.chars().collect();
    let mut read = Vec::new();
    for entity in entities
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected an Entities array, got {entities}"))
    {
        for mention in entity["Mentions"].as_array().cloned().unwrap_or_default() {
            let begin = mention["BeginOffset"].as_i64().unwrap_or(-1);
            let end = mention["EndOffset"].as_i64().unwrap_or(-1);
            assert!(
                begin >= 0 && end > begin && end as usize <= characters.len(),
                "case {case:?}: expected 0 <= BeginOffset < EndOffset <= {} characters, \
                 got [{begin}, {end}) in {mention}",
                characters.len()
            );
            let slice: String = characters[begin as usize..end as usize].iter().collect();
            assert_eq!(
                mention["Text"].as_str().unwrap_or_default(),
                slice,
                "case {case:?}: a mention's Text is the document's substring at \
                 [{begin}, {end}), which is {slice:?}"
            );
            let entity_type = mention["Type"].as_str().unwrap_or_default().to_string();
            assert!(
                TARGETED_SENTIMENT_ENTITY_TYPE_VALUES.contains(&entity_type.as_str()),
                "case {case:?}: {entity_type:?} is not a modelled \
                 TargetedSentimentEntityType value, in {mention}"
            );
            read.push((
                slice,
                entity_type,
                mention["Score"].as_f64().unwrap_or(f64::NAN),
            ));
        }
    }
    read
}

/// The one mention of `wanted` in `read`, asserted to have been reported exactly once.
fn mention(case: &str, wanted: &str, read: &[(String, String, f64)]) -> (String, f64) {
    let found: Vec<&(String, String, f64)> =
        read.iter().filter(|(text, ..)| text == wanted).collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one mention of {wanted:?}, got {read:?}"
    );
    (found[0].1.clone(), found[0].2)
}

#[tokio::test]
async fn a_common_noun_mention_is_typed_by_the_class_its_word_denotes() {
    let comprehend = Comprehend::new();

    for (case, text, wanted, expected) in CLASSIFIED.iter().chain(PLURALS) {
        let answer = comprehend.ok(SINGLE, &document(text)).await;
        let read = mentions_of(case, text, &answer["Entities"]);
        let (reported, _) = mention(case, wanted, &read);
        assert_eq!(
            reported, *expected,
            "case {case:?}: {wanted:?} denotes a {expected}, so expected that member, got \
             {reported:?} in {read:?}"
        );
    }
}

#[tokio::test]
async fn the_batch_fan_out_reports_the_same_classification() {
    let comprehend = Comprehend::new();

    let text_list: Vec<&str> = CLASSIFIED.iter().map(|(_, text, ..)| *text).collect();
    let answer = comprehend
        .ok(
            BATCH,
            &json!({ "TextList": text_list, "LanguageCode": LANGUAGE }),
        )
        .await;
    let results = answer["ResultList"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("expected a ResultList array, got {answer}"));
    assert_eq!(
        results.len(),
        text_list.len(),
        "expected one result per submitted document, got {answer}"
    );
    assert_eq!(
        answer["ErrorList"].as_array().map(Vec::len),
        Some(0),
        "an accepted batch leaves no document unanalysed, got {answer}"
    );

    for (position, (case, text, wanted, expected)) in CLASSIFIED.iter().enumerate() {
        let result = &results[position];
        assert_eq!(
            result["Index"].as_i64(),
            Some(position as i64),
            "case {case:?}: expected the result at position {position} to carry that \
             Index, got {result}"
        );
        let read = mentions_of(case, text, &result["Entities"]);
        let (reported, _) = mention(case, wanted, &read);
        assert_eq!(
            reported, *expected,
            "case {case:?}: batching changes how many documents one request carries, \
             never what a document is analysed into, so expected {wanted:?} typed \
             {expected}, got {reported:?} in {read:?}"
        );

        // And the whole of document i's answer is what the single-document path returns
        // for that text: the batch is a fan-out over one analyser.
        let single = comprehend.ok(SINGLE, &document(text)).await;
        assert_eq!(
            result["Entities"], single["Entities"],
            "case {case:?}: expected the entities {SINGLE} reports for {text:?}, got \
             {result}"
        );
    }
}

/// A mention the document gives more evidence for is reported as more relevant: `Score`
/// is "model confidence that the entity is relevant", so two common nouns of ONE
/// document — one whose word says what kind of thing is named there, one no class holds
/// — are not reported at one shared value.
#[tokio::test]
async fn a_classified_mention_is_not_scored_from_the_same_value_as_an_unclassified_one() {
    let comprehend = Comprehend::new();

    // Each row writes the two mentions in ONE document, in both orders, so neither the
    // position in the document nor the position in the answer can account for the
    // difference.
    for (case, text, classified, residual) in [
        (
            "the classified mention first",
            "The driver ignored the parcel.",
            "driver",
            "parcel",
        ),
        (
            "the classified mention second",
            "The parcel reached the driver.",
            "driver",
            "parcel",
        ),
    ] {
        let answer = comprehend.ok(SINGLE, &document(text)).await;
        let read = mentions_of(case, text, &answer["Entities"]);
        let (classified_type, classified_score) = mention(case, classified, &read);
        let (residual_type, residual_score) = mention(case, residual, &read);

        assert_eq!(
            classified_type, "PERSON",
            "case {case:?}: {classified:?} denotes a person, so expected PERSON, got \
             {classified_type:?} in {read:?}"
        );
        assert_eq!(
            residual_type, "OTHER",
            "case {case:?}: no named class holds {residual:?}, so expected the residual \
             OTHER, got {residual_type:?} in {read:?}"
        );
        for (wanted, score) in [(classified, classified_score), (residual, residual_score)] {
            assert!(
                score > 0.0 && score < 1.0,
                "case {case:?}: a relevance confidence is strictly inside (0, 1), got \
                 {score} for {wanted:?}"
            );
        }
        assert!(
            classified_score > residual_score,
            "case {case:?}: the document says what kind of thing {classified:?} names and \
             nothing says that of {residual:?}, so expected a higher Score for it, got \
             {classified_score} against {residual_score}"
        );
    }
}

/// `(case, document, (mention, whether its clause is positive) for each of the two
/// mentions the document writes)`.
type ClauseRow = (&'static str, &'static str, (&'static str, bool), (&'static str, bool));

/// `MentionSentiment` is ONE normalised distribution for THAT mention with `Sentiment`
/// its argmax, on the batch path as on the single-document one.
///
/// The rows are two-clause documents of the shape a review writes — one clause carrying
/// each polarity, the other mention of the document standing in the other clause — so a
/// scorer reading one distribution for the whole document, or filling the members from a
/// table, reports both mentions alike and cannot pass. They differ along which clause
/// carries which polarity, along what separates the clauses (a contrastive conjunction, a
/// plain one, a sentence boundary) and along what the mentions denote.
#[tokio::test]
async fn each_mention_carries_one_normalised_distribution_concentrated_on_its_own_clause() {
    let comprehend = Comprehend::new();

    // (case, document, (mention, whether its clause is positive) for each of the two)
    let rows: &[ClauseRow] = &[
        (
            "a contrastive conjunction, the praise last",
            "The flight was delayed but the staff were helpful.",
            ("flight", false),
            ("staff", true),
        ),
        (
            "a contrastive conjunction, the praise first",
            "The room was lovely but the price was outrageous.",
            ("room", true),
            ("price", false),
        ),
        (
            "two sentences",
            "The driver was rude. The hotel was wonderful.",
            ("driver", false),
            ("hotel", true),
        ),
    ];

    let text_list: Vec<&str> = rows.iter().map(|(_, text, ..)| *text).collect();
    let batched = comprehend
        .ok(
            BATCH,
            &json!({ "TextList": text_list, "LanguageCode": LANGUAGE }),
        )
        .await;
    let results = batched["ResultList"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("expected a ResultList array, got {batched}"));

    for (position, (case, text, first, second)) in rows.iter().enumerate() {
        let single = comprehend.ok(SINGLE, &document(text)).await;
        assert_eq!(
            results[position]["Entities"], single["Entities"],
            "case {case:?}: the batch answers document {position} with what {SINGLE} answers \
             for it, got {}",
            results[position]
        );

        let distributions = distributions_of(case, text, &results[position]["Entities"]);
        let find = |wanted: &str| -> (String, [f64; 4]) {
            distributions
                .iter()
                .find(|(mention, ..)| mention == wanted)
                .map(|(_, sentiment, members)| (sentiment.clone(), *members))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: no mention {wanted:?} in {distributions:?}")
                })
        };

        let mut seen: Vec<[f64; 4]> = Vec::new();
        for (wanted, positive_clause) in [first, second] {
            let (sentiment, members) = find(wanted);
            let total: f64 = members.iter().sum();
            assert!(
                (total - 1.0).abs() < 1e-4,
                "case {case:?}: {wanted:?} carries one normalised distribution, got \
                 {members:?} summing to {total}"
            );
            // The reported class is the arg-max of the four, in the order the modelled
            // structure lists them.
            let argmax = ["POSITIVE", "NEGATIVE", "NEUTRAL", "MIXED"]
                .into_iter()
                .zip(members)
                .reduce(|best, candidate| if candidate.1 > best.1 { candidate } else { best })
                .map(|(label, _)| label)
                .unwrap_or_default();
            assert_eq!(
                sentiment, argmax,
                "case {case:?}: Sentiment is the arg-max of this mention's distribution, got \
                 {sentiment:?} with {members:?} for {wanted:?}"
            );
            // And the direction is the one the mention's own clause carries.
            assert_eq!(
                members[0] > members[1],
                *positive_clause,
                "case {case:?}: {wanted:?} is described by the words of its own clause, so \
                 expected Positive > Negative to be {positive_clause}, got {members:?}"
            );
            seen.push(members);
        }
        assert_ne!(
            seen[0], seen[1],
            "case {case:?}: the two mentions stand in clauses of opposite polarity, so they \
             do not share one distribution, got {:?} for both",
            seen[0]
        );
    }
}

/// Every mention of one `Entities` array as `(Text, Sentiment, the four SentimentScore
/// members in the order the modelled structure lists them)`.
fn distributions_of(case: &str, text: &str, entities: &Value) -> Vec<(String, String, [f64; 4])> {
    let characters: Vec<char> = text.chars().collect();
    let mut read = Vec::new();
    for entity in entities
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected an Entities array, got {entities}"))
    {
        for mention in entity["Mentions"].as_array().cloned().unwrap_or_default() {
            let begin = mention["BeginOffset"].as_u64().unwrap_or_default() as usize;
            let end = mention["EndOffset"].as_u64().unwrap_or_default() as usize;
            let slice: String = characters[begin.min(characters.len())..end.min(characters.len())]
                .iter()
                .collect();
            let scores = &mention["MentionSentiment"]["SentimentScore"];
            let member = |name: &str| {
                scores[name].as_f64().unwrap_or_else(|| {
                    panic!("case {case:?}: expected SentimentScore.{name}, got {mention}")
                })
            };
            read.push((
                slice,
                mention["MentionSentiment"]["Sentiment"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                [
                    member("Positive"),
                    member("Negative"),
                    member("Neutral"),
                    member("Mixed"),
                ],
            ));
        }
    }
    read
}
