// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the Lex Models V2 bot recommendation slice:
//! `StartBotRecommendation`, `DescribeBotRecommendation`, `ListRecommendedIntents`,
//! `ListBotRecommendations` and `SearchAssociatedTranscripts`.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves on
//! its socket, so the restJson1 routing, the modelled constraints and the error envelopes are
//! exercised exactly as a client sees them. The transcripts are staged in the Amazon S3 this
//! emulator mounts beside the service, as a caller stages its own, so what a recommendation
//! reports is read off bytes that were really there.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one case:
//!
//! * a recommendation is made for a locale that holds no intent besides the fallback intent
//!   Amazon Lex creates it with, and a locale holding any OTHER intent is refused with the
//!   modelled `ValidationException` and records nothing — so a listing of that locale stays
//!   empty;
//! * the feature is offered in only some of the locales Amazon Lex V2 accepts, and a request
//!   for one outside them is refused as a validation failure naming that locale, whether or
//!   not the bot defines it;
//! * a started recommendation is `Processing` until the status the clock owes falls due, and
//!   then reports the two addresses its results are served at and the statistics of what it
//!   found;
//! * what it found is read off the transcripts: an intent per intent the source recorded, and
//!   per subject the customers raised in a source that recorded none, each carrying the
//!   utterances the transcripts hold for it;
//! * a `botRecommendationId` nothing issued is refused with the 404 every read of this
//!   service answers a resource it does not hold with;
//! * a recommendation asked for a locale the bot version does not HOLD is refused as the
//!   precondition it is, naming that locale, and records nothing;
//! * the transcripts of one recommended intent are what a search filtered by its id serves.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{call, emulator, error_code, member, text};
use crate::bot_locale::{host_bot, locale_body, locale_uri, locales_uri};
use crate::export_archive::fetch;
use crate::intents_and_builds::{create_intent, intent_body};
use crate::slot_type::{create_slot_type, host_locale, slot_type_body};

/// How long a poll for a due status transition may run before the test gives up. Generous on
/// purpose: the loop waits for the CONDITION, and only a host that never applies the
/// transition at all runs it out.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The locale every case of this suite is served in.
const LOCALE: &str = "en_US";

/// A `botRecommendationId` of the modelled `Id` shape (len 10..10, pattern `^[0-9a-zA-Z]+$`)
/// that nothing was ever issued under: the syntactically valid id of a recommendation that is
/// not there.
const UNISSUED_RECOMMENDATION_ID: &str = "Rk8Qm2Zb4T";

/// One row of the discovery table: the case, the prefixes the source narrows the listing to,
/// and the intents the transcripts under them hold with the count of utterances each carries.
type DiscoveryRow = (&'static str, Value, Vec<(&'static str, i64)>);

/// One row of the search table: the case, the request body, and the transcripts served.
type SearchRow = (&'static str, Value, Vec<&'static str>);

/// One row of the pre-flight table: the case, the intent the locale is given (its name and
/// the built-in its `parentIntentSignature` names, if any), whether a slot type is added, and
/// whether the recommendation is then admitted.
type PreflightRow = (
    &'static str,
    Option<(&'static str, Option<&'static str>)>,
    bool,
    bool,
);

/// The sentence Amazon Lex V2 refuses a bot recommendation for a locale that holds an intent
/// of its own with, written out here rather than read off the implementation's own constant:
/// the message is part of what a client reads, so the test states it. It carries no variable
/// part.
const NOT_SUPPORTED_MESSAGE: &str =
    "Bot recommendation requests aren't supported when the locale contains an intent other \
     than the FallbackIntent.";

/// The sentence Amazon Lex V2 refuses a bot recommendation asked for in a locale the feature
/// is not offered in with — fixed text apart from the locale the request named — written out
/// here for the same reason as [`NOT_SUPPORTED_MESSAGE`].
fn unsupported_locale_message(locale_id: &str) -> String {
    format!("StartBotRecommendation isn't supported in locale {locale_id}.")
}

/// The sentence Amazon Lex V2 refuses a recommendation asked for in a locale the bot version
/// does not HOLD with — fixed text apart from the `localeId` the request named — written out
/// here for the same reason as [`NOT_SUPPORTED_MESSAGE`].
fn missing_locale_message(locale_id: &str) -> String {
    format!("Failed to retrieve resource with name {locale_id} since it does not exist")
}

/// `StartBotRecommendation`'s URI, which is `ListBotRecommendations`'s too.
fn recommendations_uri(bot_id: &str, locale_id: &str) -> String {
    format!("/bots/{bot_id}/botversions/DRAFT/botlocales/{locale_id}/botrecommendations")
}

/// `DescribeBotRecommendation`'s URI.
fn recommendation_uri(bot_id: &str, locale_id: &str, recommendation_id: &str) -> String {
    format!(
        "{}/{recommendation_id}",
        recommendations_uri(bot_id, locale_id)
    )
}

/// `ListRecommendedIntents`'s URI.
fn recommended_intents_uri(bot_id: &str, locale_id: &str, recommendation_id: &str) -> String {
    format!(
        "{}/intents",
        recommendation_uri(bot_id, locale_id, recommendation_id)
    )
}

/// `SearchAssociatedTranscripts`'s URI.
fn associated_transcripts_uri(
    bot_id: &str,
    locale_id: &str,
    recommendation_id: &str,
) -> String {
    format!(
        "{}/associatedtranscripts",
        recommendation_uri(bot_id, locale_id, recommendation_id)
    )
}

/// A `StartBotRecommendation` request body naming one bucket and one set of prefixes.
fn start_body(bucket: &str, prefixes: Value, extra: Value) -> Value {
    let mut source = json!({
        "s3BucketName": bucket,
        "transcriptFormat": state::TRANSCRIPT_FORMATS[0],
    });
    if !prefixes.is_null() {
        source
            .as_object_mut()
            .expect("the source is a JSON object")
            .insert("pathFormat".to_string(), json!({ "objectPrefixes": prefixes }));
    }
    let mut body = json!({ "transcriptSourceSetting": { "s3BucketTranscriptSource": source } });
    let object = body.as_object_mut().expect("the body is a JSON object");
    for (key, value) in extra.as_object().expect("extras are a JSON object") {
        object.insert(key.clone(), value.clone());
    }
    body
}

/// Stage one object in the object store this emulator serves, as a caller staging a
/// transcript file does, and assert the store took it.
async fn stage_object(router: &MultiServiceRouter, path: &str, document: &[u8]) {
    let request = http::Request::builder()
        .method("PUT")
        .uri(path)
        .header("host", "s3.us-east-1.amazonaws.com")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/s3/aws4_request, \
             SignedHeaders=host, Signature=0000",
        )
        .header("content-length", document.len().to_string())
        .body(bytes::Bytes::copy_from_slice(document))
        .expect("the staging request builds");
    let status = router.dispatch(request).await.status().as_u16();
    assert_eq!(status, 200, "expected {path:?} to be staged, got {status}");
}

/// One contact analysis of a conversation, as a contact centre writes one: who took part, and
/// the turns each of them took.
fn analysed_call(turns: &[(&str, &str)]) -> Vec<u8> {
    json!({
        "Version": "1.1.0",
        "Participants": [
            { "ParticipantId": "AGENT", "ParticipantRole": "AGENT" },
            { "ParticipantId": "CUSTOMER", "ParticipantRole": "CUSTOMER" },
        ],
        "Transcript": turns
            .iter()
            .enumerate()
            .map(|(position, (participant, content))| {
                json!({
                    "Id": format!("T{position}"),
                    "ParticipantId": participant,
                    "Content": content,
                    "BeginOffsetMillis": position * 1000,
                })
            })
            .collect::<Vec<Value>>(),
    })
    .to_string()
    .into_bytes()
}

/// One Amazon Lex conversation-log record, the other document a conversation is recorded as.
fn logged_turn(utterance: &str, intent: &str) -> String {
    json!({
        "inputTranscript": utterance,
        "sessionState": { "intent": { "name": intent, "slots": {} } },
        "missedUtterance": false,
        "timestamp": "2026-01-01T00:00:00.000Z",
    })
    .to_string()
}

/// Start a recommendation, assert it was accepted, and return the response.
async fn start_recommendation(
    router: &MultiServiceRouter,
    case: &str,
    bot_id: &str,
    body: &Value,
) -> Value {
    let (status, started) = call(
        router,
        "PUT",
        &recommendations_uri(bot_id, LOCALE),
        Some(body.clone()),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected StartBotRecommendation to answer 202, got {status} {started:?}"
    );
    started
}

/// Read the recommendation back until it leaves the transient status, or the deadline passes.
///
/// The transition the clock owes is materialised by the next read, so this looks AGAIN rather
/// than waiting a fixed time for it.
async fn settled_recommendation(
    router: &MultiServiceRouter,
    case: &str,
    bot_id: &str,
    recommendation_id: &str,
) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, described) = call(
            router,
            "GET",
            &recommendation_uri(bot_id, LOCALE, recommendation_id),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeBotRecommendation to answer 200, got {status} \
             {described:?}"
        );
        if text(&described, "botRecommendationStatus")
            != state::BOT_RECOMMENDATION_STATUS_PROCESSING
        {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected recommendation {recommendation_id} to leave the \
             processing status, got {described:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The recommended intents of one recommendation, as `ListRecommendedIntents` serves them:
/// each entry's name with the count of utterances it carries.
async fn listed_intents(
    router: &MultiServiceRouter,
    case: &str,
    bot_id: &str,
    recommendation_id: &str,
) -> Vec<(String, i64)> {
    let (status, listed) = call(
        router,
        "POST",
        &recommended_intents_uri(bot_id, LOCALE, recommendation_id),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListRecommendedIntents to answer 200, got {status} {listed:?}"
    );
    member(&listed, "summaryList")
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    (
                        text(entry, "intentName"),
                        member(entry, "sampleUtterancesCount")
                            .as_i64()
                            .unwrap_or(i64::MIN),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A bot with one locale holding nothing a bot author defined, which is the locale a
/// recommendation can be made for, and the bucket its transcripts are staged in.
async fn recommendable_locale(
    router: &MultiServiceRouter,
    bot_name: &str,
    bucket: &str,
) -> String {
    let bot_id = host_locale(router, bot_name, LOCALE).await;
    stage_object(router, &format!("/{bucket}"), b"").await;
    bot_id
}

/// RULE: a recommendation is made from the transcripts the request points at, and what it
/// reports is read off those transcripts — one intent per intent they state, each carrying the
/// distinct utterances they recorded for it, and one intent per subject their customers raised
/// where they state none.
///
/// The rows differ in the DOCUMENT the conversations are recorded as, in how many objects
/// carry them, and in whether the source narrows the listing by prefix.
#[tokio::test]
async fn a_recommendation_reports_what_its_transcripts_hold() {
    let router = emulator();
    let bucket = "lex-recommendation-suite-transcripts";
    let bot_id = recommendable_locale(&router, "RecommendationSourceBot", bucket).await;

    // Two conversations as a contact analysis, one per object, under one prefix: a contact
    // centre's transcript records what was said and no intent for it.
    stage_object(
        &router,
        &format!("/{bucket}/calls/first.json"),
        &analysed_call(&[
            ("AGENT", "Thank you for calling, how can I help?"),
            ("CUSTOMER", "I would like to order a pizza please"),
            ("CUSTOMER", "yes"),
        ]),
    )
    .await;
    stage_object(
        &router,
        &format!("/{bucket}/calls/second.json"),
        &analysed_call(&[
            ("AGENT", "How can I help?"),
            ("CUSTOMER", "I would like to order a pizza"),
            ("CUSTOMER", "I would like to cancel my delivery"),
        ]),
    )
    .await;
    // Two objects of conversation-log records, under another prefix, which name their intents.
    stage_object(
        &router,
        &format!("/{bucket}/logs/turns.jsonl"),
        [
            logged_turn("book a flight", "BookFlight"),
            logged_turn("book a flight", "BookFlight"),
            logged_turn("i want to fly to Berlin", "BookFlight"),
        ]
        .join("\n")
        .as_bytes(),
    )
    .await;
    stage_object(
        &router,
        &format!("/{bucket}/logs/more.json"),
        format!("[{}]", logged_turn("cancel my booking", "CancelBooking")).as_bytes(),
    )
    .await;

    let rows: &[DiscoveryRow] = &[
        (
            "the conversation logs under one prefix",
            json!(["logs"]),
            vec![("BookFlight", 2), ("CancelBooking", 1)],
        ),
        (
            "the logs and the contact analyses together, whose turns name no intent",
            json!(["logs", "calls"]),
            vec![("BookFlight", 2), ("Pizza", 2), ("CancelBooking", 1)],
        ),
        (
            "every object of the bucket, the source narrowing nothing",
            Value::Null,
            vec![("BookFlight", 2), ("Pizza", 2), ("CancelBooking", 1)],
        ),
    ];

    for (case, prefixes, expected) in rows {
        let started = start_recommendation(
            &router,
            case,
            &bot_id,
            &start_body(bucket, prefixes.clone(), json!({})),
        )
        .await;
        assert_eq!(
            (
                text(&started, "botRecommendationStatus"),
                text(&started, "botId"),
                text(&started, "localeId"),
            ),
            (
                state::BOT_RECOMMENDATION_STATUS_PROCESSING.to_string(),
                bot_id.clone(),
                LOCALE.to_string(),
            ),
            "case {case:?}: a started recommendation is processing for the locale it was \
             asked for, got {started:?}"
        );
        let recommendation_id = text(&started, "botRecommendationId");

        let described = settled_recommendation(&router, case, &bot_id, &recommendation_id).await;
        assert_eq!(
            text(&described, "botRecommendationStatus"),
            state::BOT_RECOMMENDATION_STATUS_AVAILABLE,
            "case {case:?}: a recommendation over transcripts that were read becomes \
             available, got {described:?}"
        );

        let listed = listed_intents(&router, case, &bot_id, &recommendation_id).await;
        let reported: Vec<(&str, i64)> = listed
            .iter()
            .map(|(name, count)| (name.as_str(), *count))
            .collect();
        assert_eq!(
            reported, *expected,
            "case {case:?}: expected the intents the transcripts hold, got {reported:?}"
        );

        // The statistics are the same records, counted: what the listing serves is what the
        // read reports the count of.
        let statistics = member(
            &member(&described, "botRecommendationResults"),
            "statistics",
        );
        assert_eq!(
            member(&member(&statistics, "intents"), "discoveredIntentCount").as_i64(),
            Some(expected.len() as i64),
            "case {case:?}: the statistics count the intents the listing serves, got \
             {statistics:?}"
        );
    }
}

/// RULE: a finished recommendation serves its results at the two addresses it announces, and
/// each is fetched exactly as it was handed out.
#[tokio::test]
async fn the_results_are_served_at_the_addresses_the_read_announces() {
    let router = emulator();
    let bucket = "lex-recommendation-suite-results";
    let bot_id = recommendable_locale(&router, "RecommendationResultsBot", bucket).await;
    stage_object(
        &router,
        &format!("/{bucket}/turns.jsonl"),
        logged_turn("book a flight", "BookFlight").as_bytes(),
    )
    .await;

    let case = "the results of a finished recommendation";
    let started = start_recommendation(
        &router,
        case,
        &bot_id,
        &start_body(bucket, Value::Null, json!({})),
    )
    .await;
    let recommendation_id = text(&started, "botRecommendationId");
    let described = settled_recommendation(&router, case, &bot_id, &recommendation_id).await;
    let results = member(&described, "botRecommendationResults");

    for member_name in ["botLocaleExportUrl", "associatedTranscriptsUrl"] {
        let url = text(&results, member_name);
        assert!(
            url.starts_with("https://"),
            "case {case:?}: expected {member_name} to be announced, got {results:?}"
        );
        let fetched = fetch(&router, &url).await;
        assert_eq!(
            (fetched.status, fetched.media_type.as_str()),
            (200, state::EXPORT_ARCHIVE_MEDIA_TYPE),
            "case {case:?}: expected the {member_name} artifact at {url:?}, got {} {:?}",
            fetched.status,
            String::from_utf8_lossy(&fetched.body)
        );
        assert!(
            !fetched.body.is_empty(),
            "case {case:?}: expected {member_name} to serve the artifact it announced"
        );
    }
}

/// RULE: a recommendation is offered for a bot locale that holds no intent besides the
/// fallback intent Amazon Lex creates it with, so a locale holding any OTHER intent — one the
/// bot defines itself or one built on another built-in — is refused with the modelled
/// `ValidationException` and records nothing, while what the locale holds besides intents is
/// not what the feature is refused on.
///
/// The rows differ in WHAT the locale holds: no addition, a custom intent, an intent built on
/// another built-in, a slot type, and an intent together with a slot type.
#[tokio::test]
async fn a_locale_holding_an_intent_other_than_the_fallback_is_refused() {
    let bucket = "lex-recommendation-suite-refusals";

    // The intent each row adds, as `parentIntentSignature` names what it is built on: `None`
    // for an intent the bot defines itself, and a built-in signature for one built on an
    // Amazon Lex built-in other than the fallback intent.
    let rows: &[PreflightRow] = &[
        ("a locale nothing was added to", None, false, true),
        (
            "a locale holding a custom intent",
            Some(("OrderPizza", None)),
            false,
            false,
        ),
        (
            "a locale holding an intent built on another built-in",
            Some(("KendraSearch", Some("AMAZON.KendraSearchIntent"))),
            false,
            false,
        ),
        ("a locale holding only a slot type", None, true, true),
        (
            "a locale holding an intent and a slot type",
            Some(("OrderPizza", None)),
            true,
            false,
        ),
    ];

    for (case, with_intent, with_slot_type, admitted) in rows {
        // One emulator per row, so what one row added to its locale cannot reach another's.
        let router = emulator();
        let bot_id = recommendable_locale(&router, "RecommendationGateBot", bucket).await;
        stage_object(
            &router,
            &format!("/{bucket}/turns.jsonl"),
            logged_turn("book a flight", "BookFlight").as_bytes(),
        )
        .await;
        if let Some((intent_name, parent_signature)) = with_intent {
            let extra = match parent_signature {
                Some(signature) => json!({ "parentIntentSignature": signature }),
                None => json!({}),
            };
            create_intent(&router, &bot_id, LOCALE, &intent_body(intent_name, extra)).await;
        }
        if *with_slot_type {
            create_slot_type(
                &router,
                &bot_id,
                LOCALE,
                &slot_type_body("PizzaSize", json!({})),
            )
            .await;
        }

        let body = start_body(bucket, Value::Null, json!({}));
        let (status, answered) = call(
            &router,
            "PUT",
            &recommendations_uri(&bot_id, LOCALE),
            Some(body),
        )
        .await;
        if *admitted {
            assert_eq!(
                status, 202,
                "case {case:?}: expected the recommendation to be accepted, got {status} \
                 {answered:?}"
            );
            continue;
        }
        assert_eq!(
            (
                status,
                error_code(&answered),
                text(&answered, "message").as_str()
            ),
            (400, "ValidationException", NOT_SUPPORTED_MESSAGE),
            "case {case:?}: expected the modelled refusal for a locale that holds an intent \
             other than the fallback intent, got {status} {answered:?}"
        );

        // Nothing was recorded for the refused request, so the locale's listing stays empty.
        let (status, listed) = call(
            &router,
            "POST",
            &recommendations_uri(&bot_id, LOCALE),
            Some(json!({})),
        )
        .await;
        assert_eq!(
            (status, member(&listed, "botRecommendationSummaries")),
            (200, json!([])),
            "case {case:?}: a refused request records no recommendation, got {status} \
             {listed:?}"
        );
    }
}

/// RULE: the bot recommendation feature is offered in only a SUBSET of the locales Amazon Lex
/// V2 accepts, so a request asking for it in a locale outside that subset is refused as a
/// validation failure (HTTP 400, the modelled `ValidationException`) naming the locale it
/// asked for — whatever the bot and the locale themselves stand at, because the request is
/// invalid rather than the resource missing — while every locale the feature IS offered in is
/// accepted.
///
/// The rows differ in WHICH accepted locale is asked for, including ones the fixture that
/// found this did not name, and in whether the bot defines that locale at all.
#[tokio::test]
async fn a_locale_the_feature_is_not_offered_in_is_refused() {
    let bucket = "lex-recommendation-suite-locales";

    // Locales Amazon Lex V2 itself accepts (`state::SUPPORTED_LOCALES`) that the
    // recommendation feature is not offered in (`state::BOT_RECOMMENDATION_LOCALE_IDS`).
    let rows: &[(&str, &str, bool)] = &[
        ("an accepted locale the bot defines", "en_GB", true),
        ("an accepted locale the bot never defined", "en_GB", false),
        ("another accepted locale the bot defines", "de_DE", true),
        ("another accepted locale the bot never defined", "ja_JP", false),
    ];

    for (case, locale_id, defined) in rows {
        assert!(
            !state::BOT_RECOMMENDATION_LOCALE_IDS.contains(locale_id)
                && state::locale_name(locale_id).is_some(),
            "case {case:?}: {locale_id} must be a locale Amazon Lex accepts and the \
             recommendation feature is not offered in"
        );
        // One emulator per row, so what one row defined cannot reach another's.
        let router = emulator();
        let bot_id = host_bot(&router, "RecommendationLocaleBot").await;
        // The source is staged and valid, so the locale is the only thing the refusal can be
        // about.
        stage_object(&router, &format!("/{bucket}"), b"").await;
        stage_object(
            &router,
            &format!("/{bucket}/turns.jsonl"),
            logged_turn("book a flight", "BookFlight").as_bytes(),
        )
        .await;
        if *defined {
            let (status, created) = call(
                &router,
                "PUT",
                &locales_uri(&bot_id, "DRAFT"),
                Some(locale_body(locale_id, 0.4, json!({}))),
            )
            .await;
            assert_eq!(
                status, 202,
                "case {case:?}: expected CreateBotLocale to answer 202, got {status} \
                 {created:?}"
            );
        }

        let body = start_body(bucket, Value::Null, json!({}));
        let (status, answered) = call(
            &router,
            "PUT",
            &recommendations_uri(&bot_id, locale_id),
            Some(body),
        )
        .await;
        assert_eq!(
            (
                status,
                error_code(&answered),
                text(&answered, "message").as_str()
            ),
            (
                400,
                "ValidationException",
                unsupported_locale_message(locale_id).as_str()
            ),
            "case {case:?}: expected the modelled refusal naming the locale, got {status} \
             {answered:?}"
        );

        // Nothing was recorded for the refused request: the locale's listing reports no
        // recommendation — an empty listing where the bot defines the locale, and the 404 of
        // a resource this control plane does not hold where it does not.
        let (status, listed) = call(
            &router,
            "POST",
            &recommendations_uri(&bot_id, locale_id),
            Some(json!({})),
        )
        .await;
        let summaries = member(&listed, "botRecommendationSummaries");
        assert!(
            summaries
                .as_array()
                .is_none_or(|entries| entries.is_empty()),
            "case {case:?}: a refused request records no recommendation, got {status} \
             {listed:?}"
        );
    }

    // Every locale the feature IS offered in takes the request.
    for locale_id in state::BOT_RECOMMENDATION_LOCALE_IDS {
        let router = emulator();
        let bot_id = host_locale(&router, "RecommendationOfferedBot", locale_id).await;
        stage_object(&router, &format!("/{bucket}"), b"").await;
        stage_object(
            &router,
            &format!("/{bucket}/turns.jsonl"),
            logged_turn("book a flight", "BookFlight").as_bytes(),
        )
        .await;
        let body = start_body(bucket, Value::Null, json!({}));
        let (status, answered) = call(
            &router,
            "PUT",
            &recommendations_uri(&bot_id, locale_id),
            Some(body),
        )
        .await;
        assert_eq!(
            status, 202,
            "locale {locale_id}: expected the recommendation to be accepted, got {status} \
             {answered:?}"
        );
    }
}

/// RULE: a request naming a resource this control plane does not hold is refused with the 404
/// every read of this service answers one with, and records nothing.
///
/// The rows differ in WHICH identifier does not resolve and in the operation that reads it.
#[tokio::test]
async fn an_unissued_identifier_is_refused() {
    let router = emulator();
    let bucket = "lex-recommendation-suite-missing";
    let bot_id = recommendable_locale(&router, "RecommendationMissingBot", bucket).await;
    stage_object(
        &router,
        &format!("/{bucket}/turns.jsonl"),
        logged_turn("book a flight", "BookFlight").as_bytes(),
    )
    .await;
    let started = start_recommendation(
        &router,
        "the recommendation the reads below are scoped against",
        &bot_id,
        &start_body(bucket, Value::Null, json!({})),
    )
    .await;
    let issued = text(&started, "botRecommendationId");
    // A `botId` of the modelled `Id` shape that nothing was created under.
    let uncreated_bot = "Qb3Nf7Xz1R";

    let rows: &[(&str, &str, String, Value)] = &[
        (
            "a recommendation id nothing issued, described",
            "GET",
            recommendation_uri(&bot_id, LOCALE, UNISSUED_RECOMMENDATION_ID),
            Value::Null,
        ),
        (
            "a recommendation id nothing issued, its intents listed",
            "POST",
            recommended_intents_uri(&bot_id, LOCALE, UNISSUED_RECOMMENDATION_ID),
            json!({}),
        ),
        (
            "a recommendation id nothing issued, its transcripts searched",
            "POST",
            associated_transcripts_uri(&bot_id, LOCALE, UNISSUED_RECOMMENDATION_ID),
            json!({ "filters": [{ "name": "IntentId", "values": ["Zz9Yy8Xx7W"] }] }),
        ),
        (
            "an issued recommendation of a bot nothing created",
            "GET",
            recommendation_uri(uncreated_bot, LOCALE, &issued),
            Value::Null,
        ),
        (
            "an issued recommendation of a locale the bot does not hold",
            "GET",
            recommendation_uri(&bot_id, "de_DE", &issued),
            Value::Null,
        ),
        (
            "a locale nothing created, its recommendations listed",
            "POST",
            recommendations_uri(uncreated_bot, LOCALE),
            json!({}),
        ),
    ];

    for (case, method, uri, body) in rows {
        let request = (!body.is_null()).then(|| body.clone());
        let (status, answered) = call(&router, method, uri, request).await;
        assert_eq!(
            (
                status,
                error_code(&answered),
                text(&answered, "message").as_str()
            ),
            (404, "ResourceNotFoundException", state::RESOURCE_NOT_FOUND_MESSAGE),
            "case {case:?}: expected the resource this service does not hold, got {status} \
             {answered:?}"
        );
    }
}

/// RULE: a recommendation is started only for a locale the bot version HOLDS; a request naming
/// one it does not hold states a precondition the caller can meet by creating that locale, so
/// it is refused with the modelled `PreconditionFailedException` (HTTP 412) NAMING the locale
/// the request asked for, and records nothing.
///
/// The rows span why the version holds no such locale — a bot that defines no locale at all,
/// one that defines another locale Amazon Lex V2 supports, one whose locale was deleted again,
/// and a `botId` nothing was created under — and the refusal of each names the locale its own
/// request carried, over every locale the feature is offered in.
#[tokio::test]
async fn a_recommendation_for_a_locale_the_bot_does_not_hold_fails_the_precondition() {
    // A locale Amazon Lex V2 supports that is NOT the one the request names, for the row whose
    // bot defines a locale of its own (`state::SUPPORTED_LOCALES`).
    const OTHER_LOCALE: &str = "de_DE";

    for locale_id in state::BOT_RECOMMENDATION_LOCALE_IDS {
        let router = emulator();
        let bucket = "lex-recommendation-suite-precondition";
        stage_object(&router, &format!("/{bucket}"), b"").await;
        stage_object(
            &router,
            &format!("/{bucket}/turns.jsonl"),
            logged_turn("book a flight", "BookFlight").as_bytes(),
        )
        .await;

        let no_locale = host_bot(&router, "RecommendationNoLocaleBot").await;
        let other_locale = host_locale(&router, "RecommendationOtherLocaleBot", OTHER_LOCALE).await;
        let deleted_locale = host_locale(&router, "RecommendationGoneLocaleBot", locale_id).await;
        let (status, removed) = call(
            &router,
            "DELETE",
            &locale_uri(&deleted_locale, state::DRAFT_BOT_VERSION, locale_id),
            None,
        )
        .await;
        assert_eq!(
            status, 202,
            "locale {locale_id}: expected DeleteBotLocale to answer 202, got {status} \
             {removed:?}"
        );

        // (case, the bot the request names)
        let rows: &[(&str, &str)] = &[
            ("a bot that defines no locale at all", &no_locale),
            ("a bot that defines another locale", &other_locale),
            ("a bot whose locale was deleted again", &deleted_locale),
            // A `botId` of the modelled `Id` shape that nothing was created under.
            ("a bot nothing created", "Qb3Nf7Xz1R"),
        ];

        for (case, bot_id) in rows {
            let (status, refused) = call(
                &router,
                "PUT",
                &recommendations_uri(bot_id, locale_id),
                Some(start_body(bucket, Value::Null, json!({}))),
            )
            .await;
            assert_eq!(
                (
                    status,
                    error_code(&refused),
                    text(&refused, "message").as_str()
                ),
                (
                    412,
                    "PreconditionFailedException",
                    missing_locale_message(locale_id).as_str()
                ),
                "case {case:?}/{locale_id}: expected the precondition naming the locale, got \
                 {status} {refused:?}"
            );
        }

        // And nothing was recorded for the locale the one bot of the rows DOES hold: a refused
        // start leaves that locale's listing exactly as empty as it was.
        let (status, listed) = call(
            &router,
            "POST",
            &recommendations_uri(&other_locale, OTHER_LOCALE),
            Some(json!({})),
        )
        .await;
        assert_eq!(
            (status, member(&listed, "botRecommendationSummaries")),
            (200, json!([])),
            "locale {locale_id}: a refused start records nothing, got {status} {listed:?}"
        );
    }
}

/// RULE: the transcripts of one recommended intent are the utterances it was found from, which
/// is what a search filtered by its id serves, in the order the request asked for; a filter
/// naming something the recommendation did not find reaches nothing.
#[tokio::test]
async fn a_search_serves_the_transcripts_of_the_intent_it_names() {
    let router = emulator();
    let bucket = "lex-recommendation-suite-search";
    let bot_id = recommendable_locale(&router, "RecommendationSearchBot", bucket).await;
    stage_object(
        &router,
        &format!("/{bucket}/turns.jsonl"),
        [
            logged_turn("book a flight", "BookFlight"),
            logged_turn("i want to fly to Berlin", "BookFlight"),
            logged_turn("cancel my booking", "CancelBooking"),
        ]
        .join("\n")
        .as_bytes(),
    )
    .await;

    let case = "the transcripts of a recommended intent";
    let started = start_recommendation(
        &router,
        case,
        &bot_id,
        &start_body(bucket, Value::Null, json!({})),
    )
    .await;
    let recommendation_id = text(&started, "botRecommendationId");
    settled_recommendation(&router, case, &bot_id, &recommendation_id).await;

    let (status, listed) = call(
        &router,
        "POST",
        &recommended_intents_uri(&bot_id, LOCALE, &recommendation_id),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the recommended intents, got {status} {listed:?}"
    );
    let entries = member(&listed, "summaryList");
    let entries = entries
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a list of intents, got {listed:?}"));
    let flight = entries
        .iter()
        .find(|entry| text(entry, "intentName") == "BookFlight")
        .unwrap_or_else(|| panic!("case {case:?}: expected the intent the log named, got {listed:?}"));
    let flight_id = text(flight, "intentId");

    let rows: &[SearchRow] = &[
        (
            "the intent's transcripts, newest first by default",
            json!({ "filters": [{ "name": "IntentId", "values": [flight_id.clone()] }] }),
            vec!["i want to fly to Berlin", "book a flight"],
        ),
        (
            "the same transcripts in ascending order",
            json!({
                "searchOrder": "Ascending",
                "filters": [{ "name": "IntentId", "values": [flight_id.clone()] }],
            }),
            vec!["book a flight", "i want to fly to Berlin"],
        ),
        (
            "one transcript at a time, the rest reachable by index",
            json!({
                "maxResults": 1,
                "searchOrder": "Ascending",
                "filters": [{ "name": "IntentId", "values": [flight_id.clone()] }],
            }),
            vec!["book a flight"],
        ),
        (
            "the second page of the same search",
            json!({
                "maxResults": 1,
                "nextIndex": 1,
                "searchOrder": "Ascending",
                "filters": [{ "name": "IntentId", "values": [flight_id.clone()] }],
            }),
            vec!["i want to fly to Berlin"],
        ),
    ];

    for (row, body, expected) in rows {
        let (status, searched) = call(
            &router,
            "POST",
            &associated_transcripts_uri(&bot_id, LOCALE, &recommendation_id),
            Some(body.clone()),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {row:?}: expected the search to answer 200, got {status} {searched:?}"
        );
        let served: Vec<String> = member(&searched, "associatedTranscripts")
            .as_array()
            .map(|entries| entries.iter().map(|entry| text(entry, "transcript")).collect())
            .unwrap_or_default();
        assert_eq!(
            served, *expected,
            "case {row:?}: expected the transcripts the intent was found from, got {served:?}"
        );
        assert_eq!(
            member(&searched, "totalResults").as_i64(),
            Some(2),
            "case {row:?}: the total is every transcript the filter matched, got {searched:?}"
        );
    }

    // An id the recommendation found nothing under reaches nothing at all.
    let (status, answered) = call(
        &router,
        "POST",
        &associated_transcripts_uri(&bot_id, LOCALE, &recommendation_id),
        Some(json!({ "filters": [{ "name": "IntentId", "values": [UNISSUED_RECOMMENDATION_ID] }] })),
    )
    .await;
    assert_eq!(
        (status, error_code(&answered)),
        (404, "ResourceNotFoundException"),
        "a filter naming an intent the recommendation did not find reaches nothing, got \
         {status} {answered:?}"
    );
}

/// RULE: every recommendation started for one locale is reported by that locale's listing, in
/// one order and paged, and each entry carries the status a per-recommendation read reports.
#[tokio::test]
async fn the_listing_reports_every_recommendation_of_the_locale() {
    let router = emulator();
    let bucket = "lex-recommendation-suite-listing";
    let bot_id = recommendable_locale(&router, "RecommendationListingBot", bucket).await;
    stage_object(
        &router,
        &format!("/{bucket}/turns.jsonl"),
        logged_turn("book a flight", "BookFlight").as_bytes(),
    )
    .await;

    let case = "three recommendations of one locale";
    let mut issued: Vec<String> = Vec::new();
    for _ in 0..3 {
        let started = start_recommendation(
            &router,
            case,
            &bot_id,
            &start_body(bucket, Value::Null, json!({})),
        )
        .await;
        issued.push(text(&started, "botRecommendationId"));
    }

    let (status, listed) = call(
        &router,
        "POST",
        &recommendations_uri(&bot_id, LOCALE),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListBotRecommendations to answer 200, got {status} {listed:?}"
    );
    let reported: Vec<String> = member(&listed, "botRecommendationSummaries")
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| text(entry, "botRecommendationId"))
                .collect()
        })
        .unwrap_or_default();
    let mut expected = issued.clone();
    expected.sort();
    let mut served = reported.clone();
    served.sort();
    assert_eq!(
        served, expected,
        "case {case:?}: expected every recommendation of the locale, got {reported:?}"
    );

    // One entry at a time, with the remainder reachable through the token the listing hands
    // back: the pages together are the whole listing, each entry once.
    let mut paged: Vec<String> = Vec::new();
    let mut token = Value::Null;
    loop {
        let mut body = json!({ "maxResults": 1 });
        if let Some(next) = token.as_str() {
            body.as_object_mut()
                .expect("the body is a JSON object")
                .insert("nextToken".to_string(), json!(next));
        }
        let (status, page) = call(
            &router,
            "POST",
            &recommendations_uri(&bot_id, LOCALE),
            Some(body),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a page of the listing, got {status} {page:?}"
        );
        let entries = member(&page, "botRecommendationSummaries");
        let entries = entries.as_array().cloned().unwrap_or_default();
        assert!(
            entries.len() <= 1,
            "case {case:?}: a page is within the size that was asked for, got {page:?}"
        );
        paged.extend(
            entries
                .iter()
                .map(|entry| text(entry, "botRecommendationId")),
        );
        token = member(&page, "nextToken");
        if token.is_null() {
            break;
        }
    }
    paged.sort();
    assert_eq!(
        paged, expected,
        "case {case:?}: the pages together are the whole listing, got {paged:?}"
    );
}

/// RULE: the one transcript format the model admits is the one this service reads, so a
/// request naming any other value is refused with the modelled `ValidationException`; and a
/// source that could not be PROCESSED at all records a job that reaches the modelled `Failed`
/// status reporting WHY, rather than one reporting results it does not hold.
///
/// The rows differ in why the source could not be processed: one holding no object at all, and
/// one whose objects are no conversation. A source that WAS read is never one of them, however
/// little it recommends.
#[tokio::test]
async fn a_source_this_service_cannot_read_is_reported_as_such() {
    let router = emulator();
    let bucket = "lex-recommendation-suite-sources";
    let bot_id = recommendable_locale(&router, "RecommendationSourceGateBot", bucket).await;

    // A format outside the modelled enum is refused before anything is recorded.
    let mut body = start_body(bucket, Value::Null, json!({}));
    body["transcriptSourceSetting"]["s3BucketTranscriptSource"]["transcriptFormat"] =
        json!("Connect");
    let (status, answered) = call(
        &router,
        "PUT",
        &recommendations_uri(&bot_id, LOCALE),
        Some(body),
    )
    .await;
    assert_eq!(
        (status, error_code(&answered)),
        (400, "ValidationException"),
        "a transcript format outside the modelled enum is refused, got {status} {answered:?}"
    );

    stage_object(
        &router,
        &format!("/{bucket}/unreadable/notes.txt"),
        b"this file is no conversation",
    )
    .await;

    let rows: &[(&str, Value)] = &[
        ("a source holding no object at all", json!(["nothing"])),
        (
            "a source whose object is no conversation",
            json!(["unreadable"]),
        ),
    ];

    for (case, prefixes) in rows {
        let started = start_recommendation(
            &router,
            case,
            &bot_id,
            &start_body(bucket, prefixes.clone(), json!({})),
        )
        .await;
        let recommendation_id = text(&started, "botRecommendationId");
        let described = settled_recommendation(&router, case, &bot_id, &recommendation_id).await;
        assert_eq!(
            (
                text(&described, "botRecommendationStatus"),
                member(&described, "botRecommendationResults"),
            ),
            (
                state::BOT_RECOMMENDATION_STATUS_FAILED.to_string(),
                Value::Null,
            ),
            "case {case:?}: a recommendation this emulator can make nothing of fails and \
             reports no results, got {described:?}"
        );
        let reasons = member(&described, "failureReasons");
        assert_eq!(
            reasons.as_array().map(Vec::len),
            Some(1),
            "case {case:?}: a failed recommendation explains why, got {reasons:?}"
        );
        // Nothing of the failed job is listed or searchable: it reached no results.
        let listed = listed_intents(&router, case, &bot_id, &recommendation_id).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: a failed recommendation lists no intent, got {listed:?}"
        );
    }
}

/// One row of the designer table: the case, the prefix its conversations are staged under, the
/// customer turns of each conversation, and the intents the recommendation discovers in them
/// with the count of utterances each carries.
type DesignerRow = (
    &'static str,
    &'static str,
    Vec<Vec<&'static str>>,
    Vec<(&'static str, i64)>,
);

/// RULE: the conversations a recommendation is made from carry no intent of their own, so the
/// intents it reports are the SUBJECTS their customers raised, grouped out of the utterances
/// themselves — each carrying the utterances it was found from — and a source of such
/// conversations that was read finishes available whatever it found, never failed.
///
/// The rows differ in how many subjects the customers raised, in how often each was raised,
/// and in whether any was raised often enough to recommend at all.
#[tokio::test]
async fn the_intents_of_unlabelled_conversations_are_discovered_from_their_utterances() {
    let router = emulator();
    let bucket = "lex-recommendation-suite-designer";
    let bot_id = recommendable_locale(&router, "RecommendationDesignerBot", bucket).await;

    let rows: &[DesignerRow] = &[
        (
            "two subjects, each raised in conversations of its own",
            "subjects",
            vec![
                vec![
                    "I would like to reset my password",
                    "can you reset the password on my account",
                ],
                vec!["my password needs resetting", "I want to check my balance"],
                vec![
                    "what is the balance of my account",
                    "check the balance please",
                ],
            ],
            vec![("CheckBalance", 3), ("ResetPassword", 3)],
        ),
        (
            "a subject raised once beside two the customers kept raising",
            "mixed",
            vec![
                vec!["I want to book a flight", "book a flight to Berlin"],
                vec!["I would like to rent a car", "rent a car for the weekend"],
                vec!["is the lounge open on Sundays"],
            ],
            vec![("BookFlight", 2), ("RentCar", 2)],
        ),
        (
            "conversations whose customers each raised a subject of their own",
            "singletons",
            vec![
                vec!["I would like to order a pizza"],
                vec!["where is my delivery driver"],
            ],
            vec![],
        ),
    ];

    for (case, prefix, conversations, expected) in rows {
        for (position, said) in conversations.iter().enumerate() {
            let mut turns: Vec<(&str, &str)> =
                vec![("AGENT", "Thank you for calling, how can I help?")];
            turns.extend(said.iter().map(|utterance| ("CUSTOMER", *utterance)));
            stage_object(
                &router,
                &format!("/{bucket}/{prefix}/call-{position}.json"),
                &analysed_call(&turns),
            )
            .await;
        }

        let started = start_recommendation(
            &router,
            case,
            &bot_id,
            &start_body(bucket, json!([prefix]), json!({})),
        )
        .await;
        let recommendation_id = text(&started, "botRecommendationId");
        let described = settled_recommendation(&router, case, &bot_id, &recommendation_id).await;
        assert_eq!(
            (
                text(&described, "botRecommendationStatus"),
                member(&described, "failureReasons"),
            ),
            (
                state::BOT_RECOMMENDATION_STATUS_AVAILABLE.to_string(),
                Value::Null,
            ),
            "case {case:?}: a source of conversations that was read finishes available, got \
             {described:?}"
        );

        let listed = listed_intents(&router, case, &bot_id, &recommendation_id).await;
        let reported: Vec<(&str, i64)> = listed
            .iter()
            .map(|(name, count)| (name.as_str(), *count))
            .collect();
        assert_eq!(
            reported, *expected,
            "case {case:?}: expected one intent per subject the customers raised, got \
             {reported:?}"
        );
        let statistics = member(
            &member(&described, "botRecommendationResults"),
            "statistics",
        );
        assert_eq!(
            member(&member(&statistics, "intents"), "discoveredIntentCount").as_i64(),
            Some(expected.len() as i64),
            "case {case:?}: the statistics count the intents the listing serves, got \
             {statistics:?}"
        );

        // Every transcript a discovered intent was found from is an utterance the staged
        // conversations really hold, and the count the listing reports is how many it carries.
        let staged: Vec<&str> = conversations.iter().flatten().copied().collect();
        for (intent_id, intent_name, count) in
            intent_ids(&router, case, &bot_id, &recommendation_id).await
        {
            let served = searched_transcripts(&router, case, &bot_id, &recommendation_id, &intent_id).await;
            assert_eq!(
                i64::try_from(served.len()).expect("the count fits an i64"),
                count,
                "case {case:?}: intent {intent_name:?} serves the utterances it was found \
                 from, got {served:?}"
            );
            for transcript in &served {
                assert!(
                    staged.contains(&transcript.as_str()),
                    "case {case:?}: intent {intent_name:?} carries {transcript:?}, which no \
                     staged conversation holds"
                );
            }
        }
    }
}

/// The recommended intents of one recommendation as the listing serves them, each with its id,
/// its name and the count of utterances it carries.
async fn intent_ids(
    router: &MultiServiceRouter,
    case: &str,
    bot_id: &str,
    recommendation_id: &str,
) -> Vec<(String, String, i64)> {
    let (status, listed) = call(
        router,
        "POST",
        &recommended_intents_uri(bot_id, LOCALE, recommendation_id),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListRecommendedIntents to answer 200, got {status} {listed:?}"
    );
    member(&listed, "summaryList")
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    (
                        text(entry, "intentId"),
                        text(entry, "intentName"),
                        member(entry, "sampleUtterancesCount")
                            .as_i64()
                            .unwrap_or(i64::MIN),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The transcripts a search filtered by one recommended intent's id serves.
async fn searched_transcripts(
    router: &MultiServiceRouter,
    case: &str,
    bot_id: &str,
    recommendation_id: &str,
    intent_id: &str,
) -> Vec<String> {
    let (status, searched) = call(
        router,
        "POST",
        &associated_transcripts_uri(bot_id, LOCALE, recommendation_id),
        Some(json!({ "filters": [{ "name": "IntentId", "values": [intent_id] }] })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the search to answer 200, got {status} {searched:?}"
    );
    member(&searched, "associatedTranscripts")
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| text(entry, "transcript"))
                .collect()
        })
        .unwrap_or_default()
}
