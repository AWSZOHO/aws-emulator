// SPDX-License-Identifier: CC0-1.0

//! What a locale makes of an utterance that says one of its sample utterances
//! AND something else beside it — a greeting, a please, a sentence about how the
//! user feels.
//!
//! RULE: an intent's confidence in an utterance is how much of one of its sample
//! utterances that utterance says — the sample's own words, said in order, over
//! the longer of its own word count and the stretch of the utterance they span.
//! So the words a user puts before and after the sample utterance he said are not
//! part of it and do not count against the intent, while a sample whose words are
//! merely scattered across a sentence accounts for little of itself and scores
//! low. Full confidence stays the sample said as it is written: "ranges between
//! 0.00 and 1.00"
//! (`smithy_query(query="shape",shape="ConfidenceScore")`), and the locale's own
//! `nluIntentConfidenceThreshold` — "the specified confidence threshold for
//! inserting the AMAZON.FallbackIntent" — decides what is a match at all.
//!
//! The rows span what the rule generalises over: where the extra words sit
//! (nowhere, before, after, on both sides, inside the sample), how much of the
//! sample was said, and a sentence that shares a word with a sample without
//! saying it. What one sample utterance scores on its own is the table in
//! `src/state/nlu.rs`.

use serde_json::Value;

use crate::harness::Emulator;
use crate::recognize_text_nlu::{at, pizza_bot, say, ORDER_PIZZA, THRESHOLD};

/// The intent Amazon Lex invokes "when it can't determine another intent to
/// invoke", which every locale carries.
const FALLBACK_INTENT: &str = "FallbackIntent";

/// What one row expects of the turn: the intent it is read as, and whether the
/// confidence it earned is the full one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reading {
    /// The utterance IS a sample utterance of the intent, nothing else said
    /// around it: the one reading that is certain.
    Verbatim,
    /// The utterance says a sample utterance and something else beside it: the
    /// intent is recognised, at a confidence below the full one.
    Carried,
    /// Nothing of the locale was said: the turn falls to the fallback intent,
    /// which is not scored against the utterance at all.
    Fallback,
}

/// RULE: the words said around a sample utterance do not make it another
/// utterance, while a sentence that merely shares a word with one does not say
/// it.
#[tokio::test]
async fn an_utterance_is_read_as_the_sample_utterance_it_carries() {
    let emulator = Emulator::new();
    // The bot authors "I want to order a pizza" and "I want a {PizzaSize} pizza"
    // as its sample utterances.
    let bot = pizza_bot(&emulator, "CarriedSamplePizzaBot", None, true, None).await;

    // (case, what the user said, how the turn must read it)
    let rows: [(&str, &str, Reading); 8] = [
        (
            "the sample utterance said as it is written",
            "I want to order a pizza",
            Reading::Verbatim,
        ),
        (
            "a greeting before the sample utterance",
            "hello there I want to order a pizza",
            Reading::Carried,
        ),
        (
            "a please after the sample utterance",
            "I want to order a pizza please",
            Reading::Carried,
        ),
        (
            // Every word of the sample, in order, with one of the user's own
            // INSIDE it: what was said is not that sample utterance as it is
            // written, so the reading is not the certain one.
            "a word of the user's own inside the sample utterance",
            "I want to order a big pizza",
            Reading::Carried,
        ),
        (
            "words on both sides of the sample utterance",
            "good evening I want to order a pizza if that is alright",
            Reading::Carried,
        ),
        (
            // How the user FEELS about it, which is the kind of sentence an
            // alias that detects sentiment is asked about.
            "the sample utterance inside a sentence that carries a sentiment",
            "I love this place so much and I want to order a pizza right now",
            Reading::Carried,
        ),
        (
            "a sentence the locale has nothing for",
            "what is the weather like tomorrow",
            Reading::Fallback,
        ),
        (
            // One word of a sample, said in a sentence that says nothing else of
            // it: the sample's words span the whole sentence and account for
            // almost none of it.
            "a sentence sharing a single word with a sample utterance",
            "I think the weather in Boston will be fine tomorrow",
            Reading::Fallback,
        ),
    ];

    for (index, (case, text, reading)) in rows.iter().enumerate() {
        let turn = say(&emulator, &bot, &format!("carried-{index}"), text).await;
        let expected_intent = match reading {
            Reading::Fallback => FALLBACK_INTENT,
            _ => ORDER_PIZZA,
        };
        assert_eq!(
            at(&turn, "/sessionState/intent/name").as_deref(),
            Some(expected_intent),
            "case {case:?}: expected the utterance to be read as {expected_intent}, \
             got {turn}"
        );
        let score = turn
            .pointer("/interpretations/0/nluConfidence/score")
            .and_then(Value::as_f64);
        match reading {
            Reading::Verbatim => assert_eq!(
                score,
                Some(1.0),
                "case {case:?}: the sample said as written is the certain reading, \
                 got {score:?} in {turn}"
            ),
            Reading::Carried => {
                let score = score.unwrap_or_else(|| {
                    panic!("case {case:?}: a recognised intent carries a confidence, got {turn}")
                });
                assert!(
                    (THRESHOLD..1.0).contains(&score),
                    "case {case:?}: expected a confidence in [{THRESHOLD}, 1.00), \
                     got {score}"
                );
            }
            Reading::Fallback => assert_eq!(
                score, None,
                "case {case:?}: nothing of the locale matched, so no confidence is \
                 reported, got {turn}"
            ),
        }
    }
}
