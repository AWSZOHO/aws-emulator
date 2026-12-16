// SPDX-License-Identifier: CC0-1.0

//! `TargetedSentimentMention$GroupScore` — "the confidence that all the entities
//! mentioned in the group relate to the same entity" — read at the mention that ANCHORS
//! each reported co-reference group, over a table of documents rather than one recorded
//! request.
//!
//! The rule: the member reports what the group CLAIMS, read of the mention it is reported
//! on. A group that holds one mention claims that this mention is the whole of what the
//! document says about the entity it names: no co-reference link had to be believed for
//! that, so it is the weaker claim — but a mention of the same entity the analysis never
//! placed would belong in that group, which the document always leaves open, so the member
//! is a confidence strictly below 1 and never a certainty. A group SEVERAL mentions share
//! claims more than that — each of them relates to one entity, which rests on the links
//! that put them there — so every mention of such a group, the one that opened it
//! included, is reported with what a link's own evidence leaves, below the group of one.
//!
//! The rule is a rule about the group, not about one document, so it is asserted over a
//! table of documents differing along what it generalises over — which rule placed the
//! lone mention (a recognised name, a legal-entity suffix, an honorific, a pronoun, a
//! determiner-headed common noun, a numeral), how many such groups one document yields,
//! and how long the mention is — and through BOTH paths that report a group: the
//! single-document `DetectTargetedSentiment` and the `BatchDetectTargetedSentiment`
//! fan-out, which analyses each document of a batch into the entities of that document
//! alone.

use serde_json::{json, Value};

use crate::comprehend_client::Comprehend;

/// The one language targeted sentiment reads, from the modelled `LanguageCode`
/// documentation of both operations ("Currently, English is the only supported
/// language").
const ANALYSED_LANGUAGE: &str = "en";

/// `(case, document, the text of the mention whose group is read, how many mentions that
/// group holds)`.
const GROUPINGS: &[(&str, &str, &str, usize)] = &[
    (
        "a recognised name mentioned once",
        "Acme shipped the parcel.",
        "Acme",
        1,
    ),
    (
        "a legal-entity suffix mentioned once",
        "Initech Inc. shipped a terrible release.",
        "Initech Inc",
        1,
    ),
    (
        "a determiner-headed common noun",
        "The service was available all morning.",
        "service",
        1,
    ),
    (
        "a name under an honorific",
        "Dr Okonkwo explained the diagnosis clearly.",
        "Okonkwo",
        1,
    ),
    ("a pronoun mentioned once", "I signed the parcel.", "I", 1),
    (
        "a numeral",
        "The invoice total was 1,250 in the end.",
        "1,250",
        1,
    ),
    (
        "a long capitalised span no lexicon names",
        "Zyrtex Qualmon shipped the parcel yesterday.",
        "Zyrtex Qualmon",
        1,
    ),
    (
        "the same name written twice",
        "Amazon refunded the fee. Amazon apologised.",
        "Amazon",
        2,
    ),
    (
        "a surname joining a full name",
        "Alice Lennox filed it. Lennox signed it.",
        "Alice Lennox",
        2,
    ),
    (
        "a pronoun referring back one sentence on",
        "Maria wrote the note. She shipped the parcel.",
        "Maria",
        2,
    ),
    (
        "three mentions of one name",
        "Alice Lennox filed it. Alice Lennox apologised. Lennox signed it.",
        "Alice Lennox",
        3,
    ),
];

/// A single-document request carrying `text`.
fn document(text: &str) -> Value {
    json!({ "Text": text, "LanguageCode": ANALYSED_LANGUAGE })
}

/// The entity groups of one answer, each as its `Mentions` list.
fn groups_of(case: &str, at: &str, output: &Value) -> Vec<Vec<Value>> {
    output["Entities"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: {at}: expected Entities, got {output}"))
        .iter()
        .map(|entity| {
            entity["Mentions"]
                .as_array()
                .cloned()
                .unwrap_or_else(|| panic!("case {case:?}: {at}: expected Mentions, got {entity}"))
        })
        .collect()
}

/// The `GroupScore` of every mention of one group, in the order the group reports them.
fn group_scores(case: &str, at: &str, group: &[Value]) -> Vec<f64> {
    group
        .iter()
        .map(|mention| {
            mention["GroupScore"].as_f64().unwrap_or_else(|| {
                panic!("case {case:?}: {at}: expected a GroupScore on every mention, got {mention}")
            })
        })
        .collect()
}

/// Assert the rule of ONE reported group, whatever document it came from: every mention
/// of it reports a grouping claim the document leaves open, so every value is a
/// confidence inside (0, 1) — a group of one included.
fn assert_group_rule(case: &str, at: &str, group: &[Value]) {
    let scores = group_scores(case, at, group);
    assert!(
        !scores.is_empty(),
        "case {case:?}: {at}: a reported entity holds at least one mention"
    );
    for (position, score) in scores.iter().enumerate() {
        assert!(
            *score > 0.0 && *score < 1.0,
            "case {case:?}: {at}: a group of {} mention(s) claims they are the mentions \
             of one entity, which the document leaves open, so expected mention \
             {position} inside (0, 1), got {score} across {scores:?}",
            scores.len()
        );
    }
}

/// The group a case names, found by the text of the mention that opens it.
fn opened_by<'a>(case: &str, groups: &'a [Vec<Value>], opening: &str) -> &'a Vec<Value> {
    groups
        .iter()
        .find(|group| {
            group
                .first()
                .and_then(|mention| mention["Text"].as_str())
                == Some(opening)
        })
        .unwrap_or_else(|| panic!("case {case:?}: no group opened by {opening:?} in {groups:?}"))
}

#[tokio::test]
async fn a_group_of_one_claims_less_than_a_shared_group_and_neither_is_certain() {
    let comprehend = Comprehend::new();
    // Per case, what the named group reports of the mention that opened it: the claim of a
    // group of one, or the claim a group several mentions share rests on.
    let mut reported: Vec<(&str, usize, f64)> = Vec::new();

    for (case, text, opening, size) in GROUPINGS {
        let output = comprehend
            .ok("DetectTargetedSentiment", &document(text))
            .await;
        let groups = groups_of(case, "Entities", &output);

        // The rule holds of every group the document yields, not only of the one the row
        // names: a document mentioning several entities once each reports the claim of
        // each of them.
        for (position, group) in groups.iter().enumerate() {
            assert_group_rule(case, &format!("Entities[{position}]"), group);
        }

        let named = opened_by(case, &groups, opening);
        assert_eq!(
            named.len(),
            *size,
            "case {case:?}: expected {size} mention(s) of {opening:?}'s entity, got {named:?}"
        );
        let scores = group_scores(case, "the named group", named);
        reported.push((case, *size, scores[0]));
    }

    // Groups of one are reported above every group a link holds together — so a caller
    // gating on the member can tell the weaker claim from the stronger one.
    let lone: Vec<&(&str, usize, f64)> = reported.iter().filter(|(_, size, _)| *size == 1).collect();
    let shared: Vec<&(&str, usize, f64)> = reported.iter().filter(|(_, size, _)| *size > 1).collect();
    assert!(
        lone.len() >= 5 && shared.len() >= 3,
        "expected the table to span both kinds of group, got {lone:?} and {shared:?}"
    );
    let highest_shared = shared
        .iter()
        .map(|(_, _, score)| *score)
        .fold(f64::NEG_INFINITY, f64::max);
    for (case, _, score) in &lone {
        assert!(
            *score > highest_shared,
            "case {case:?}: a group of one rests on no link, so expected it above every \
             group a link holds together ({highest_shared}), got {score}"
        );
    }

    // The claim a shared group rests on follows the links' own evidence, so those groups
    // are not reported alike either.
    let spread =
        crate::batch_inference_calibration::distinct(shared.iter().map(|(_, _, score)| *score));
    assert!(
        spread >= 3,
        "expected each shared group's claim to follow the links behind it, got {spread} \
         distinct value(s) across {shared:?}"
    );
}

#[tokio::test]
async fn the_batch_fan_out_reports_each_documents_groups_by_the_same_rule() {
    let comprehend = Comprehend::new();

    let text_list: Vec<&str> = GROUPINGS.iter().map(|(_, text, ..)| *text).collect();
    let output = comprehend
        .ok(
            "BatchDetectTargetedSentiment",
            &json!({ "TextList": text_list, "LanguageCode": ANALYSED_LANGUAGE }),
        )
        .await;
    let results = output["ResultList"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("expected a ResultList, got {output}"));
    assert_eq!(
        results.len(),
        GROUPINGS.len(),
        "expected one result per submitted document, got {results:?}"
    );

    for (position, (case, text, opening, size)) in GROUPINGS.iter().enumerate() {
        let result = &results[position];
        assert_eq!(
            result["Index"].as_u64(),
            Some(position as u64),
            "case {case:?}: expected the result at position {position} to carry that \
             Index, got {result}"
        );
        let at = format!("ResultList[{position}]");
        let groups = groups_of(case, &at, result);
        for (group_position, group) in groups.iter().enumerate() {
            assert_group_rule(case, &format!("{at}.Entities[{group_position}]"), group);
        }

        let named = opened_by(case, &groups, opening);
        assert_eq!(
            named.len(),
            *size,
            "case {case:?}: expected {size} mention(s) of {opening:?}'s entity in {at}, \
             got {named:?}"
        );

        // A batch is a fan-out: document by document it answers exactly what the
        // single-document path answers for the same text, this member included.
        let single = comprehend
            .ok("DetectTargetedSentiment", &document(text))
            .await;
        assert_eq!(
            result["Entities"], single["Entities"],
            "case {case:?}: expected {at}.Entities to be what DetectTargetedSentiment \
             reports for the same document, got {result} against {single}"
        );
    }
}

/// `(case, document, the mentions whose own group is read, in the order the document
/// writes them)`.
///
/// Every row writes each of these mentions ONCE, so each of them anchors a group of one:
/// the kind of group whose claim — that the document says nothing further about that
/// entity — is the one a member reported as a constant certainty cannot distinguish. The
/// rows differ along what the claim is read off: how MANY such groups the document holds,
/// how long and how distinctive each mention's own form is, what kind of thing it names
/// (a name, a company with a legal-form designator, a determiner-headed common noun, a
/// numeral), and the material the rest of the document writes around it.
type LoneGroupRow = (&'static str, &'static str, &'static [&'static str]);

const LONE_GROUPS: &[LoneGroupRow] = &[
    (
        "two entities of one document, each named once",
        "Acme refunded the fee. Northwind Traders Limited shipped the parcel.",
        &["Acme", "Northwind Traders Limited"],
    ),
    (
        "the same short name among other material",
        "The courier told us that Acme had already closed for the evening.",
        &["Acme"],
    ),
    (
        "a figure and a determiner-headed common noun",
        "The invoice total was 1,250 in the end.",
        &["1,250", "invoice"],
    ),
    (
        "a company with a legal-form designator",
        "Initech Inc. shipped a release.",
        &["Initech Inc"],
    ),
];

/// The `GroupScore` reported on the mention `wanted`, whose group holds it alone.
fn lone_group_score(case: &str, groups: &[Vec<Value>], wanted: &str) -> f64 {
    let group = opened_by(case, groups, wanted);
    assert_eq!(
        group.len(),
        1,
        "case {case:?}: the row writes {wanted:?} once, so expected its group to hold it \
         alone, got {group:?}"
    );
    group_scores(case, wanted, group)[0]
}

/// The claim a group of ONE makes is read off the document like every other confidence
/// this service reports, so it is never the literal certainty 1 and never one literal
/// shared by unrelated groups: `GroupScore` says that the mention it is reported on is
/// the whole of what this document says about that entity, and a mention of the same
/// entity the analysis never placed would belong in the group.
#[tokio::test]
async fn a_lone_groups_claim_is_read_off_its_own_mention_in_its_own_document() {
    let comprehend = Comprehend::new();
    let mut read: Vec<(&str, &str, f64)> = Vec::new();

    for (case, text, wanted) in LONE_GROUPS {
        let output = comprehend
            .ok("DetectTargetedSentiment", &document(text))
            .await;
        let groups = groups_of(case, "Entities", &output);
        let mut of_this_document: Vec<f64> = Vec::new();
        for mention in *wanted {
            let score = lone_group_score(case, &groups, mention);
            assert!(
                score > 0.0 && score < 1.0,
                "case {case:?}: the group of {mention:?} claims the document mentions its \
                 entity once, which a mention the analysis never placed leaves open, so \
                 expected a GroupScore inside (0, 1), got {score}"
            );
            of_this_document.push(score);
            read.push((case, mention, score));
        }
        // Two groups of one in ONE document are two different claims about two different
        // spans, so they are reported apart rather than sharing the value a constant
        // would give both.
        assert_eq!(
            crate::batch_inference_calibration::distinct(of_this_document.iter().copied()),
            of_this_document.len(),
            "case {case:?}: expected one claim per group rather than one shared value, \
             got {of_this_document:?} for {wanted:?}"
        );
    }

    let score_in = |wanted_case: &str, wanted_mention: &str| -> f64 {
        read.iter()
            .find(|(case, mention, _)| *case == wanted_case && *mention == wanted_mention)
            .map(|(_, _, score)| *score)
            .unwrap_or_else(|| {
                panic!("no group read for {wanted_mention:?} of case {wanted_case:?} in {read:?}")
            })
    };

    // The claim follows the mention's OWN form: the longer the form the document spells
    // out, the more a further mention of that entity would have had to agree with and the
    // less room the analysis had to miss one, so the long name of the first row is
    // reported above the short one standing beside it.
    const TWO_ENTITIES: &str = "two entities of one document, each named once";
    assert!(
        score_in(TWO_ENTITIES, "Northwind Traders Limited") > score_in(TWO_ENTITIES, "Acme"),
        "expected the group of the longer, fully spelled-out name above the group of the \
         short one in the same document, got {} against {}",
        score_in(TWO_ENTITIES, "Northwind Traders Limited"),
        score_in(TWO_ENTITIES, "Acme")
    );

    // And it is read in the DOCUMENT the mention stands in: the same name written among
    // other material is read there, so its claim is that document's own rather than one
    // value the name carries wherever it appears.
    const SAME_NAME_AGAIN: &str = "the same short name among other material";
    assert!(
        (score_in(TWO_ENTITIES, "Acme") - score_in(SAME_NAME_AGAIN, "Acme")).abs()
            > f64::EPSILON,
        "expected the same name read in two documents to be read in each of them, got {} \
         against {}",
        score_in(TWO_ENTITIES, "Acme"),
        score_in(SAME_NAME_AGAIN, "Acme")
    );

    // No group of this table is reported as a certainty, whichever rule placed its
    // mention: that is the whole difference between a member read off the document and
    // one standing for the shape of the answer.
    for (case, mention, score) in &read {
        assert!(
            (score - 1.0).abs() > f64::EPSILON,
            "case {case:?}: {mention:?} is reported at exactly 1, which is a literal \
             certainty and not a confidence the document left"
        );
    }
}
