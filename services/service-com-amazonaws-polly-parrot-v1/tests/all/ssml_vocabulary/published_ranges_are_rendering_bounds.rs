// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what `SynthesizeSpeech` does with an SSML attribute value that
//! sits OUTSIDE the range its documentation publishes.
//!
//! RULE: a published value range of an SSML attribute is a RENDERING bound, not an
//! admission one — a well-formed value outside the range is synthesized at the nearest
//! bound, with HTTP 200 and the usual media type and billed-character count, and only a
//! value of the wrong FORM (or markup outside the published vocabulary) is
//! `InvalidSsmlException`.
//!
//! Each test checks that over a TABLE spanning the class: both published ranges
//! (`<break time>`'s maximum pause and `<prosody rate>`'s minimum percentage), both
//! spellings of each value, values at the bound, just past it and far past it, and the
//! relative spelling beside the absolute one. The request an issue happens to quote is
//! one row.
//!
//! The bounds come from the service's transcription of Amazon Polly's break-tag and
//! prosody-tag documentation (`ops::synthesize_speech::ssml::MAX_BREAK_MS` and
//! `MIN_RATE_PERCENT`), which these tests read rather than restate.

use service_com_amazonaws_polly_parrot_v1::ops::synthesize_speech::ssml;
use service_com_amazonaws_polly_parrot_v1::service::errors;

use crate::lexicons_and_speech::{error_code, json, Polly};

/// 16 kHz signed 16-bit mono `pcm` is 32 bytes a millisecond, so the length of that
/// stream IS how long the speech lasts.
const BYTES_PER_MS: f64 = 32.0;

/// One `ssml` synthesis request at 16 kHz `pcm`, as the checks behind this rule make it.
fn ssml_request(markup: &str) -> serde_json::Value {
    serde_json::json!({
        "Text": markup,
        "TextType": "ssml",
        "VoiceId": "Joanna",
        "Engine": "standard",
        "OutputFormat": "pcm",
        "SampleRate": "16000",
    })
}

/// How long, in milliseconds, the document `markup` is spoken as, asserting it was served
/// with the media type and the billed count a synthesis answers with.
async fn spoken_ms(polly: &Polly, case: &str, markup: &str) -> f64 {
    let response = polly.synthesize(&ssml_request(markup)).await;
    assert_eq!(
        response.status().as_u16(),
        200,
        "case {case:?} ({markup:?}): expected synthesized audio, got {:?}",
        String::from_utf8_lossy(response.body())
    );
    let content_type = response
        .headers()
        .get(http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        content_type, "audio/pcm",
        "case {case:?} ({markup:?}): expected the pcm media type, got {content_type:?}"
    );
    let billed = response
        .headers()
        .get("x-amzn-requestcharacters")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<usize>().ok());
    assert!(
        billed.is_some_and(|count| count > 0),
        "case {case:?} ({markup:?}): expected a billed character count, got {billed:?}"
    );
    response.body().len() as f64 / BYTES_PER_MS
}

/// Assert that `text` is refused as SSML: HTTP 400 `InvalidSsmlException`.
async fn assert_refused(polly: &Polly, case: &str, text: &str) {
    let response = polly.synthesize(&ssml_request(text)).await;
    assert_eq!(
        (
            response.status().as_u16(),
            error_code(&response),
            json(&response)
                .get("message")
                .and_then(|message| message.as_str())
                .unwrap_or_default()
                .to_string()
        ),
        (
            400,
            "InvalidSsmlException".to_string(),
            errors::INVALID_SSML.to_string()
        ),
        "case {case:?} ({text:?}): expected a 400 InvalidSsmlException, got status {} body {:?}",
        response.status().as_u16(),
        String::from_utf8_lossy(response.body())
    );
}

/// RULE: the published maximum of `<break time>` bounds the pause that is RENDERED, so a
/// document asking for a longer pause is synthesized with a pause of the maximum length
/// rather than refused.
#[tokio::test]
async fn a_break_longer_than_the_published_maximum_is_rendered_at_the_maximum() {
    let polly = Polly::new();
    assert_eq!(
        ssml::MAX_BREAK_MS,
        10_000.0,
        "the published break maximum must be ten seconds"
    );
    // The same document with the shortest pause it can carry is the baseline: it holds
    // the same elements and the same text, so what any other row adds is the pause.
    let document =
        |time: &str| format!("<speak>Hold on a moment.<break time=\"{time}\"/> Here it is.</speak>");
    const BASELINE_MS: f64 = 1.0;
    let baseline = spoken_ms(&polly, "the shortest pause", &document("1ms")).await;

    for (case, time, pause_ms) in [
        ("half the maximum in seconds", "5s", 5_000.0f64),
        ("half the maximum in milliseconds", "5000ms", 5_000.0),
        ("one second under the maximum", "9s", 9_000.0),
        ("the maximum in seconds", "10s", 10_000.0),
        ("the maximum in milliseconds", "10000ms", 10_000.0),
        // Past the maximum, in both spellings, by one millisecond and by a lot: the pause
        // rendered is the maximum one.
        ("one millisecond past the maximum", "10001ms", 10_000.0),
        ("a second past the maximum", "11s", 10_000.0),
        ("twice the maximum in milliseconds", "20000ms", 10_000.0),
        ("thirty times the maximum", "300s", 10_000.0),
    ] {
        let spoken = spoken_ms(&polly, case, &document(time)).await;
        let added = spoken - baseline;
        let expected = pause_ms - BASELINE_MS;
        assert!(
            (added - expected).abs() < 60.0,
            "case {case:?} (time {time:?}): expected about {expected} ms more audio than the \
             {baseline} ms baseline, got {added} ms more ({spoken} ms)"
        );
    }
}

/// RULE: the published minimum of a `<prosody rate>` percentage bounds the rate that is
/// SPOKEN, so a document asking for a slower rate is spoken at the minimum rather than
/// refused — however the document spells that rate.
#[tokio::test]
async fn a_rate_below_the_published_minimum_is_spoken_at_the_minimum() {
    let polly = Polly::new();
    assert_eq!(
        ssml::MIN_RATE_PERCENT,
        20.0,
        "the published rate minimum must be twenty percent"
    );
    const SENTENCE: &str = "Each word is drawn out for the listener.";
    let document =
        |value: &str| format!("<speak><prosody rate=\"{value}\">{SENTENCE}</prosody></speak>");

    let at_the_floor = spoken_ms(&polly, "the published minimum", &document("20%")).await;
    let unslowed = spoken_ms(&polly, "no change", &document("100%")).await;
    assert!(
        at_the_floor > unslowed * 2.0,
        "the minimum rate must stretch the speech past twice its unslowed length: {unslowed} ms \
         unslowed, {at_the_floor} ms at the minimum"
    );

    // Every spelling of a rate under the floor — just under, far under, none at all, and a
    // relative change that LANDS under it — is spoken at the floor, so it lasts exactly as
    // long as the floor does.
    for (case, value) in [
        ("one percent under the minimum", "19%"),
        ("a quarter of the minimum", "5%"),
        ("one percent", "1%"),
        ("none of the rate", "0%"),
        ("a relative change onto the minimum", "-80%"),
        ("a relative change past the minimum", "-90%"),
    ] {
        let spoken = spoken_ms(&polly, case, &document(value)).await;
        assert!(
            (spoken - at_the_floor).abs() < 1.0,
            "case {case:?} (rate {value:?}): expected the {at_the_floor} ms the published minimum \
             is spoken at, got {spoken} ms"
        );
    }

    // A rate the range admits is still the document's own, so the floor bounds nothing it
    // does not have to.
    for (case, value, slower) in [
        ("just above the minimum", "21%", true),
        ("half the unslowed rate", "50%", true),
        ("the unslowed rate", "100%", false),
        ("well above the unslowed rate", "250%", false),
    ] {
        let spoken = spoken_ms(&polly, case, &document(value)).await;
        assert_eq!(
            spoken > unslowed,
            slower,
            "case {case:?} (rate {value:?}): expected {} than the {unslowed} ms unslowed \
             rendering, got {spoken} ms",
            if slower { "longer" } else { "no longer" }
        );
        assert!(
            spoken <= at_the_floor,
            "case {case:?} (rate {value:?}): a rate above the minimum must not be spoken slower \
             than the minimum's {at_the_floor} ms, got {spoken} ms"
        );
    }
}

/// RULE: only the FORM is admission. A value that cannot be read as the published kind of
/// value at all, and markup outside the published vocabulary, stay
/// `InvalidSsmlException`.
#[tokio::test]
async fn a_value_of_the_wrong_form_is_still_refused() {
    let polly = Polly::new();
    for (case, text) in [
        (
            "a tag outside the vocabulary",
            "<speak><bogus>hi</bogus></speak>",
        ),
        (
            "a rate that is not a value at all",
            "<speak><prosody rate=\"supersonic\">hi</prosody></speak>",
        ),
        (
            "a rate with no unit",
            "<speak><prosody rate=\"100\">hi</prosody></speak>",
        ),
        (
            "a rate with a space before its unit",
            "<speak><prosody rate=\"100 %\">hi</prosody></speak>",
        ),
        (
            "an empty rate",
            "<speak><prosody rate=\"\">hi</prosody></speak>",
        ),
        (
            "a break time with no unit",
            "<speak>a<break time=\"500\"/>b</speak>",
        ),
        (
            "a break time with a unit of its own",
            "<speak>a<break time=\"1sec\"/>b</speak>",
        ),
        (
            "a break time that is a keyword of another attribute",
            "<speak>a<break time=\"x-long\"/>b</speak>",
        ),
        ("an empty break time", "<speak>a<break time=\"\"/>b</speak>"),
    ] {
        assert_refused(&polly, case, text).await;
    }
}
