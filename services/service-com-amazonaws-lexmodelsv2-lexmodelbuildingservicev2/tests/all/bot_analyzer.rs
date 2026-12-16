// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the Lex Models V2 bot analyzer slice: `StartBotAnalyzer`,
//! `DescribeBotAnalyzerRecommendation`, `StopBotAnalyzer`,
//! `DeleteBotAnalyzerRecommendation` and `ListBotAnalyzerHistory`.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves on
//! its socket, so the restJson1 routing, the modelled constraints and the error envelopes are
//! exercised exactly as a client sees them.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one case:
//!
//! * an analysis is recorded against the locale of the bot version the request names — the
//!   draft when it names none — under an id of the modelled `UUID` shape, starts
//!   `Processing`, and is read back through that id, reporting its results once the status the
//!   clock owes has fallen due;
//! * what the analysis FINDS is examined off the stored configuration of that locale: one
//!   recommendation per configuration fault, located at the locale and at the intent and slot
//!   it was found in, and none at all for a locale nothing is wrong with;
//! * a locale the analyzer does not analyse is refused with the modelled
//!   `ValidationException`, a bot or locale this control plane does not hold with the modelled
//!   `ResourceNotFoundException` naming the identifier that failed to resolve, and neither
//!   records anything;
//! * the findings are paged in the order they were examined, whatever page size is asked for;
//! * a cancelled analysis settles stopped and generates no recommendations, and a cancel of
//!   one that is not ongoing is refused;
//! * deleting an analysis forgets only that run — it leaves the bot's history and a read of
//!   its recommendations answers 404 — and the history lists a bot's analyses newest first.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{call, emulator, error_code, member, text};
use crate::bot_locale::{host_bot, locale_body, locales_uri};
use crate::intents_and_builds::{create_intent, intent_body, intent_uri};
use crate::slot_type::host_locale;
use crate::slots::{slot_body, slots_uri};

/// How long a poll for a due status transition may run before the test gives up. Generous on
/// purpose: the loop waits for the CONDITION, and only a host that never applies the
/// transition at all runs it out.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// A `botAnalyzerRequestId` of the modelled `UUID` shape that nothing was ever issued under:
/// the syntactically valid id of an analysis that is not there.
const UNISSUED_REQUEST_ID: &str = "11111111-2222-3333-4444-555555555555";

/// `StartBotAnalyzer`'s URI: `POST /bots/{botId}/botanalyzer`.
fn analyzer_uri(bot_id: &str) -> String {
    format!("/bots/{bot_id}/botanalyzer")
}

/// `DescribeBotAnalyzerRecommendation`'s URI:
/// `POST /bots/{botId}/botanalyzer/describe/{botAnalyzerRequestId}`, which is
/// `DeleteBotAnalyzerRecommendation`'s bar the `describe` segment.
fn describe_uri(bot_id: &str, request_id: &str) -> String {
    format!("{}/describe/{request_id}", analyzer_uri(bot_id))
}

/// `DeleteBotAnalyzerRecommendation`'s URI:
/// `DELETE /bots/{botId}/botanalyzer/{botAnalyzerRequestId}`.
fn recommendation_uri(bot_id: &str, request_id: &str) -> String {
    format!("{}/{request_id}", analyzer_uri(bot_id))
}

/// `StopBotAnalyzer`'s URI:
/// `PUT /bots/{botId}/botanalyzer/{botAnalyzerRequestId}/stop`.
fn stop_uri(bot_id: &str, request_id: &str) -> String {
    format!("{}/stop", recommendation_uri(bot_id, request_id))
}

/// `ListBotAnalyzerHistory`'s URI: `POST /bots/{botId}/botanalyzer/history`.
fn history_uri(bot_id: &str) -> String {
    format!("{}/history", analyzer_uri(bot_id))
}

/// A `StartBotAnalyzer` request body for one locale, plus `extra`.
fn start_body(locale_id: &str, extra: Value) -> Value {
    let mut body = json!({
        "analysisScope": state::ANALYSIS_SCOPE_BOT_LOCALE,
        "localeId": locale_id,
    });
    let object = body.as_object_mut().expect("the body is a JSON object");
    for (key, value) in extra.as_object().expect("extras are a JSON object") {
        object.insert(key.clone(), value.clone());
    }
    body
}

/// Does `value` satisfy the modelled `UUID` shape (len 36..36, pattern
/// `^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$`)?
fn is_uuid(value: &str) -> bool {
    let lengths = [8usize, 4, 4, 4, 12];
    let groups: Vec<&str> = value.split('-').collect();
    groups.len() == lengths.len()
        && groups.iter().zip(lengths).all(|(group, length)| {
            group.len() == length
                && group
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        })
}

/// Start an analysis, assert it was accepted, and return the response.
async fn start_analysis(
    router: &MultiServiceRouter,
    case: &str,
    bot_id: &str,
    body: &Value,
) -> Value {
    let (status, started) = call(router, "POST", &analyzer_uri(bot_id), Some(body.clone())).await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected StartBotAnalyzer to answer 202, got {status} {started:?}"
    );
    started
}

/// Start an analysis of one locale and return the id it was minted under.
async fn started_id(router: &MultiServiceRouter, case: &str, bot_id: &str, locale_id: &str) -> String {
    let started = start_analysis(router, case, bot_id, &start_body(locale_id, json!({}))).await;
    text(&started, "botAnalyzerRequestId")
}

/// Read the analysis back once, asserting it is served.
async fn describe_analysis(
    router: &MultiServiceRouter,
    case: &str,
    bot_id: &str,
    request_id: &str,
    body: Value,
) -> Value {
    let (status, described) = call(
        router,
        "POST",
        &describe_uri(bot_id, request_id),
        Some(body),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeBotAnalyzerRecommendation to answer 200, got {status} \
         {described:?}"
    );
    described
}

/// Read the analysis back until it leaves the status it is in, or the deadline passes.
///
/// The transition the clock owes is materialised by the next read, so this looks AGAIN rather
/// than waiting a fixed time for it.
async fn settled_analysis(
    router: &MultiServiceRouter,
    case: &str,
    bot_id: &str,
    request_id: &str,
    leaving: &str,
    body: Value,
) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = describe_analysis(router, case, bot_id, request_id, body.clone()).await;
        if text(&described, "botAnalyzerStatus") != leaving {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected analysis {request_id} to leave the {leaving} status, got \
             {described:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Where one reported recommendation was found and how much it matters: the priority, the
/// intent id and the slot id its location carries, with an absent member read as the empty
/// string.
type Finding = (String, String, String);

/// The findings a read reports, in the order it served them, each checked for the parts every
/// recommendation of this analysis carries: the locale it analysed, and a description and a
/// proposed fix that say something.
fn findings(case: &str, described: &Value, locale_id: &str) -> Vec<Finding> {
    member(described, "botAnalyzerRecommendationList")
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    let location = member(entry, "issueLocation");
                    assert_eq!(
                        text(&location, "botLocale"),
                        locale_id,
                        "case {case:?}: a finding is located in the locale that was analysed, \
                         got {entry:?}"
                    );
                    for named in ["issueDescription", "proposedFix"] {
                        assert!(
                            !text(entry, named).is_empty(),
                            "case {case:?}: a finding states its {named}, got {entry:?}"
                        );
                    }
                    (
                        text(entry, "priority"),
                        text(&location, "intentId"),
                        text(&location, "slotId"),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The analyses `ListBotAnalyzerHistory` reports for one bot, in the order it serves them:
/// each entry's request id with the status it carries.
async fn history(
    router: &MultiServiceRouter,
    case: &str,
    bot_id: &str,
    body: Value,
) -> Vec<(String, String)> {
    let (status, listed) = call(router, "POST", &history_uri(bot_id), Some(body)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListBotAnalyzerHistory to answer 200, got {status} {listed:?}"
    );
    member(&listed, "botAnalyzerHistoryList")
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    (
                        text(entry, "botAnalyzerRequestId"),
                        text(entry, "botAnalyzerStatus"),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Add one locale to the draft version of a bot, as a bot author hosting another language
/// does.
async fn add_locale(router: &MultiServiceRouter, bot_id: &str, locale_id: &str) {
    let (status, created) = call(
        router,
        "PUT",
        &locales_uri(bot_id, "DRAFT"),
        Some(locale_body(locale_id, 0.4, json!({}))),
    )
    .await;
    assert_eq!(
        status, 202,
        "locale {locale_id}: expected CreateBotLocale to answer 202, got {status} {created:?}"
    );
}

/// A `CreateIntent` body for an intent a user can reach and that answers when it is done —
/// the configuration the analyzer finds nothing wrong with.
fn sound_intent(name: &str) -> Value {
    intent_body(
        name,
        json!({
            "sampleUtterances": [{ "utterance": "I want to order a pizza" }],
            "intentClosingSetting": {
                "closingResponse": {
                    "messageGroups": [{
                        "message": { "plainTextMessage": { "value": "Your order is on its way." } },
                    }],
                },
                "active": true,
            },
        }),
    )
}

/// Create one slot on an intent, assert it was accepted, and return its minted id.
async fn create_slot(
    router: &MultiServiceRouter,
    bot_id: &str,
    locale_id: &str,
    intent_id: &str,
    name: &str,
    elicitation: Value,
) -> String {
    let body = slot_body(name, json!({ "valueElicitationSetting": elicitation }));
    let (status, created) = call(
        router,
        "PUT",
        &slots_uri(bot_id, "DRAFT", locale_id, intent_id),
        Some(body.clone()),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateSlot {body:?}: expected 200, got {status} {created:?}"
    );
    text(&created, "slotId")
}

/// Order `slot_ids` on an intent through `UpdateIntent`, keeping what the intent already
/// carries.
async fn order_slots(
    router: &MultiServiceRouter,
    bot_id: &str,
    locale_id: &str,
    intent_id: &str,
    intent_name: &str,
    slot_ids: &[String],
) {
    let priorities: Value = slot_ids
        .iter()
        .enumerate()
        .map(|(index, slot_id)| json!({ "priority": index + 1, "slotId": slot_id }))
        .collect();
    let mut body = sound_intent(intent_name);
    body.as_object_mut()
        .expect("the body is a JSON object")
        .insert("slotPriorities".to_string(), priorities);
    let (status, updated) = call(
        router,
        "PUT",
        &intent_uri(bot_id, "DRAFT", locale_id, intent_id),
        Some(body),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected UpdateIntent to answer 200, got {status} {updated:?}"
    );
}

/// RULE: an analysis is recorded against one locale of the bot version the request names, under
/// an id of the modelled `UUID` shape, and is read back through that id: it starts
/// `Processing`, reports its results once the status the clock owes has fallen due, and
/// reports what the record holds for the bot, the version and the locale it analysed.
///
/// The rows differ in the locale analysed and in whether the request names the bot version at
/// all — "Defaults to DRAFT if not specified."
#[tokio::test]
async fn an_analysis_is_recorded_for_one_locale_and_read_back_through_its_id() {
    let router = emulator();

    let rows: Vec<(&str, &str, Value)> = vec![
        ("the bot version left to its default", "en_US", json!({})),
        (
            "the draft version named outright",
            "en_GB",
            json!({ "botVersion": "DRAFT" }),
        ),
        ("another locale the analyzer analyses", "en_AU", json!({})),
    ];

    let mut issued: Vec<String> = Vec::new();
    for (case, locale_id, extra) in rows {
        let bot_id = host_locale(&router, &format!("Analyzer{locale_id}Bot"), locale_id).await;
        create_intent(&router, &bot_id, locale_id, &sound_intent("OrderPizza")).await;

        let started = start_analysis(&router, case, &bot_id, &start_body(locale_id, extra)).await;
        let request_id = text(&started, "botAnalyzerRequestId");
        assert!(
            is_uuid(&request_id),
            "case {case:?}: expected a UUID-shaped botAnalyzerRequestId, got {request_id:?}"
        );
        assert_eq!(
            text(&started, "botAnalyzerStatus"),
            state::BOT_ANALYZER_STATUS_PROCESSING,
            "case {case:?}: a started analysis reports the transient status, got {started:?}"
        );
        for (named, expected) in [
            ("botId", bot_id.as_str()),
            ("botVersion", "DRAFT"),
            ("localeId", locale_id),
        ] {
            assert_eq!(
                text(&started, named),
                expected,
                "case {case:?}: expected {named} {expected:?}, got {started:?}"
            );
        }
        assert!(
            member(&started, "creationDateTime").as_f64().is_some(),
            "case {case:?}: a started analysis states when it was initiated, got {started:?}"
        );

        // Read straight back, the analysis is still the transient status and serves no
        // results: "The analysis must be in Available status before recommendations can be
        // retrieved."
        let described = describe_analysis(&router, case, &bot_id, &request_id, json!({})).await;
        assert_eq!(
            text(&described, "botAnalyzerStatus"),
            state::BOT_ANALYZER_STATUS_PROCESSING,
            "case {case:?}: the analysis is still processing when it is read straight back, got \
             {described:?}"
        );
        assert!(
            findings(case, &described, locale_id).is_empty(),
            "case {case:?}: a processing analysis serves no recommendations, got {described:?}"
        );

        let settled = settled_analysis(
            &router,
            case,
            &bot_id,
            &request_id,
            state::BOT_ANALYZER_STATUS_PROCESSING,
            json!({}),
        )
        .await;
        assert_eq!(
            text(&settled, "botAnalyzerStatus"),
            state::BOT_ANALYZER_STATUS_AVAILABLE,
            "case {case:?}: the analysis settles available, got {settled:?}"
        );
        for (named, expected) in [
            ("botId", bot_id.as_str()),
            ("botVersion", "DRAFT"),
            ("localeId", locale_id),
        ] {
            assert_eq!(
                text(&settled, named),
                expected,
                "case {case:?}: a read reports the record's {named} {expected:?}, got {settled:?}"
            );
        }
        assert_eq!(
            member(&settled, "creationDateTime"),
            member(&started, "creationDateTime"),
            "case {case:?}: a read reports the instant the analysis was initiated at, got \
             {settled:?}"
        );
        // The locale holds one intent a user can reach that answers when it is done, so there
        // is nothing for the analysis to recommend.
        assert!(
            findings(case, &settled, locale_id).is_empty(),
            "case {case:?}: a locale with nothing wrong is analysed into no recommendations, got \
             {settled:?}"
        );

        // A second analysis of the same locale is a second record: the id it is minted under is
        // its own, and both are readable.
        let second_id = started_id(&router, case, &bot_id, locale_id).await;
        assert_ne!(
            second_id, request_id,
            "case {case:?}: each analysis is minted its own id"
        );
        describe_analysis(&router, case, &bot_id, &request_id, json!({})).await;
        describe_analysis(&router, case, &bot_id, &second_id, json!({})).await;
        issued.push(request_id);
        issued.push(second_id);
    }

    issued.sort();
    let distinct = issued.len();
    issued.dedup();
    assert_eq!(
        issued.len(),
        distinct,
        "every analysis is minted a distinct id, got {issued:?}"
    );
}

/// RULE: what an analysis reports is examined off the STORED configuration of the locale it was
/// asked for — one recommendation per configuration fault the control plane can see, located at
/// the locale and at the intent and the slot the fault is in, and none at all for a locale
/// nothing is wrong with.
///
/// Each row is one locale of one bot, configured differently, with the findings its
/// configuration has to produce.
#[tokio::test]
async fn what_an_analysis_finds_is_examined_off_the_locales_configuration() {
    let router = emulator();
    let bot_id = host_bot(&router, "AnalyzerFindingsBot").await;

    let mut rows: Vec<(&str, &str, Vec<Finding>)> = Vec::new();

    // Only the fallback intent Amazon Lex creates a locale with: nothing a user says can be
    // recognised, which is a finding about the LOCALE and carries no intent or slot.
    add_locale(&router, &bot_id, "en_US").await;
    rows.push((
        "a locale holding only the intent Amazon Lex created it with",
        "en_US",
        vec![(
            state::PRIORITY_HIGH.to_string(),
            String::new(),
            String::new(),
        )],
    ));

    // A custom intent with no utterance and no way of answering: two findings about it, each
    // located at the intent.
    add_locale(&router, &bot_id, "en_GB").await;
    let unreachable =
        create_intent(&router, &bot_id, "en_GB", &intent_body("OrderPizza", json!({}))).await;
    rows.push((
        "a custom intent with neither an utterance nor a response",
        "en_GB",
        vec![
            (
                state::PRIORITY_HIGH.to_string(),
                unreachable.clone(),
                String::new(),
            ),
            (state::PRIORITY_LOW.to_string(), unreachable, String::new()),
        ],
    ));

    // An intent a user can reach that answers when it is done.
    add_locale(&router, &bot_id, "en_AU").await;
    create_intent(&router, &bot_id, "en_AU", &sound_intent("OrderPizza")).await;
    rows.push((
        "a custom intent a user can reach that answers when it is done",
        "en_AU",
        Vec::new(),
    ));

    // A slot that has to be filled, with nothing to ask the user with and no place in the
    // elicitation order: two findings, each located at that slot.
    add_locale(&router, &bot_id, "en_IN").await;
    let unprompted_intent =
        create_intent(&router, &bot_id, "en_IN", &sound_intent("OrderPizza")).await;
    let unprompted_slot = create_slot(
        &router,
        &bot_id,
        "en_IN",
        &unprompted_intent,
        "PizzaSize",
        json!({ "slotConstraint": "Required" }),
    )
    .await;
    rows.push((
        "a required slot with no prompt that no priority orders",
        "en_IN",
        vec![
            (
                state::PRIORITY_HIGH.to_string(),
                unprompted_intent.clone(),
                unprompted_slot.clone(),
            ),
            (
                state::PRIORITY_MEDIUM.to_string(),
                unprompted_intent,
                unprompted_slot,
            ),
        ],
    ));

    // The same slot with a prompt and a priority: nothing to recommend.
    add_locale(&router, &bot_id, "en_NZ").await;
    let ordered_intent =
        create_intent(&router, &bot_id, "en_NZ", &sound_intent("OrderPizza")).await;
    let ordered_slot = create_slot(
        &router,
        &bot_id,
        "en_NZ",
        &ordered_intent,
        "PizzaSize",
        json!({
            "slotConstraint": "Required",
            "promptSpecification": {
                "messageGroups": [{
                    "message": { "plainTextMessage": { "value": "Which size?" } },
                }],
                "maxRetries": 2,
            },
        }),
    )
    .await;
    order_slots(
        &router,
        &bot_id,
        "en_NZ",
        &ordered_intent,
        "OrderPizza",
        &[ordered_slot],
    )
    .await;
    rows.push((
        "a required slot carrying a prompt that its intent orders",
        "en_NZ",
        Vec::new(),
    ));

    for (case, locale_id, expected) in rows {
        let request_id = started_id(&router, case, &bot_id, locale_id).await;
        // Ask for every finding in one page, so what is compared is the whole analysis.
        let settled = settled_analysis(
            &router,
            case,
            &bot_id,
            &request_id,
            state::BOT_ANALYZER_STATUS_PROCESSING,
            json!({ "maxResults": state::MAX_LIST_PAGE }),
        )
        .await;
        let found = findings(case, &settled, locale_id);
        assert_eq!(
            found, expected,
            "case {case:?}: expected the findings {expected:?}, got {found:?} from {settled:?}"
        );
    }
}

/// RULE: the findings of an analysis are served in the order they were examined, in pages of at
/// most the size the request asks for — the documented default when it asks for none — and the
/// remainder is reachable through the opaque token the response hands back.
#[tokio::test]
async fn the_findings_of_an_analysis_are_paged_in_the_order_they_were_examined() {
    let router = emulator();
    let locale_id = "en_US";
    let bot_id = host_locale(&router, "AnalyzerPagingBot", locale_id).await;
    // Four intents that can neither be reached nor answer: two findings each, so the analysis
    // holds more findings than one default page carries.
    for name in ["OrderPizza", "CancelOrder", "TrackOrder", "RateOrder"] {
        create_intent(&router, &bot_id, locale_id, &intent_body(name, json!({}))).await;
    }

    let case = "the paged analysis";
    let request_id = started_id(&router, case, &bot_id, locale_id).await;
    let whole = settled_analysis(
        &router,
        case,
        &bot_id,
        &request_id,
        state::BOT_ANALYZER_STATUS_PROCESSING,
        json!({ "maxResults": state::MAX_LIST_PAGE }),
    )
    .await;
    let all = findings(case, &whole, locale_id);
    assert_eq!(
        all.len(),
        8,
        "two findings per unreachable intent, got {whole:?}"
    );
    assert!(
        member(&whole, "nextToken").is_null(),
        "a page holding every finding opens no further page, got {whole:?}"
    );

    // Each row is one page size, with the size the first page must carry: a request naming
    // none is served the documented default.
    let rows: Vec<(&str, Value, usize)> = vec![
        ("one finding per page", json!({ "maxResults": 1 }), 1),
        ("three findings per page", json!({ "maxResults": 3 }), 3),
        (
            "the page size left to its default",
            json!({}),
            state::DEFAULT_BOT_ANALYZER_PAGE,
        ),
        (
            "a page size larger than the findings",
            json!({ "maxResults": 100 }),
            all.len(),
        ),
    ];

    for (case, body, first_page) in rows {
        let mut walked: Vec<Finding> = Vec::new();
        let mut request = body.clone();
        let mut pages = 0;
        loop {
            let page =
                describe_analysis(&router, case, &bot_id, &request_id, request.clone()).await;
            let served = findings(case, &page, locale_id);
            if pages == 0 {
                assert_eq!(
                    served.len(),
                    first_page,
                    "case {case:?}: expected {first_page} findings on the first page, got \
                     {page:?}"
                );
            }
            assert!(
                served.len() <= first_page,
                "case {case:?}: no page carries more than the page size, got {page:?}"
            );
            walked.extend(served);
            pages += 1;
            let next = member(&page, "nextToken");
            let Some(token) = next.as_str() else {
                break;
            };
            request = body.clone();
            request
                .as_object_mut()
                .expect("the body is a JSON object")
                .insert("nextToken".to_string(), json!(token));
            assert!(
                pages <= all.len(),
                "case {case:?}: paging must terminate, walked {walked:?}"
            );
        }
        assert_eq!(
            walked, all,
            "case {case:?}: the pages together are the findings the analysis holds, got {walked:?}"
        );
    }
}

/// RULE: an analysis is recorded only for a locale of a bot this control plane holds that the
/// analyzer analyses. A locale outside the locales Amazon Lex V2 supports, and one it supports
/// that the analyzer does not analyse, are refused with the modelled `ValidationException`; a
/// bot or a locale this control plane does not hold with the modelled
/// `ResourceNotFoundException` naming the identifier that failed to resolve; and a read of an
/// analysis it does not hold with the sentence every read of this service answers a missing
/// resource with.
#[tokio::test]
async fn the_analyzer_refuses_what_it_cannot_analyse() {
    let router = emulator();
    let hosted = "en_US";
    let bot_id = host_locale(&router, "AnalyzerRefusalBot", hosted).await;
    create_intent(&router, &bot_id, hosted, &sound_intent("OrderPizza")).await;

    // A locale the analyzer analyses that this bot does not hold: the request is well formed
    // and the resource is what is missing.
    let absent_locale = "en_ZA";
    let (status, refused) = call(
        &router,
        "POST",
        &analyzer_uri(&bot_id),
        Some(start_body(absent_locale, json!({}))),
    )
    .await;
    assert_eq!(
        status, 404,
        "a locale the bot does not hold is refused as a missing resource, got {refused:?}"
    );
    assert_eq!(
        error_code(&refused),
        "ResourceNotFoundException",
        "expected ResourceNotFoundException, got {refused:?}"
    );
    assert_eq!(
        text(&refused, "message"),
        format!(
            "Failed to retrieve resource with name Locale ID {absent_locale} since it does not \
             exist"
        ),
        "the refusal names the locale id that failed to resolve, got {refused:?}"
    );

    // The same sentence names the BOT when it is the bot that failed to resolve.
    let absent_bot = "ABCDEFGHIJ";
    for uri in [analyzer_uri(absent_bot), history_uri(absent_bot)] {
        let (status, refused) = call(
            &router,
            "POST",
            &uri,
            Some(start_body(hosted, json!({}))),
        )
        .await;
        assert_eq!(
            status, 404,
            "a bot the store does not hold is refused as a missing resource, got {refused:?}"
        );
        assert_eq!(
            text(&refused, "message"),
            format!(
                "Failed to retrieve resource with name Bot ID {absent_bot} since it does not \
                 exist"
            ),
            "the refusal names the bot id that failed to resolve, got {refused:?}"
        );
    }

    // Each row is one request the operation refuses with the modelled `ValidationException`,
    // and a fragment the refusal has to state so the caller can tell what to fix.
    let rows: Vec<(&str, &str, String, Value, String)> = vec![
        (
            "a locale Amazon Lex V2 supports no bot in",
            "POST",
            analyzer_uri(&bot_id),
            start_body("xx_XX", json!({})),
            "xx_XX".to_string(),
        ),
        (
            "a locale Amazon Lex V2 supports that the analyzer does not analyse",
            "POST",
            analyzer_uri(&bot_id),
            start_body("fr_FR", json!({})),
            "fr_FR".to_string(),
        ),
        (
            "an analysis scope outside the modelled enum",
            "POST",
            analyzer_uri(&bot_id),
            json!({ "analysisScope": "Bot", "localeId": hosted }),
            state::ANALYSIS_SCOPE_BOT_LOCALE.to_string(),
        ),
        (
            "a request that names no locale to analyse",
            "POST",
            analyzer_uri(&bot_id),
            json!({ "analysisScope": state::ANALYSIS_SCOPE_BOT_LOCALE }),
            "localeId".to_string(),
        ),
        (
            "a page size below the modelled range",
            "POST",
            describe_uri(&bot_id, UNISSUED_REQUEST_ID),
            json!({ "maxResults": 0 }),
            "maxResults".to_string(),
        ),
        (
            "a page size above the modelled range",
            "POST",
            describe_uri(&bot_id, UNISSUED_REQUEST_ID),
            json!({ "maxResults": state::MAX_LIST_PAGE + 1 }),
            "maxResults".to_string(),
        ),
        (
            "a next token the recommendations were never paged with",
            "POST",
            describe_uri(&bot_id, UNISSUED_REQUEST_ID),
            json!({ "nextToken": "not-a-token-this-service-minted" }),
            state::INVALID_NEXT_TOKEN_MESSAGE.to_string(),
        ),
        (
            "a next token the history was never paged with",
            "POST",
            history_uri(&bot_id),
            json!({ "nextToken": "not-a-token-this-service-minted" }),
            state::INVALID_NEXT_TOKEN_MESSAGE.to_string(),
        ),
    ];

    for (case, method, uri, body, fragment) in rows {
        let (status, refused) = call(&router, method, &uri, Some(body.clone())).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400 refusal of {body:?}, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {refused:?}"
        );
        let message = text(&refused, "message");
        assert!(
            message.contains(&fragment),
            "case {case:?}: expected the refusal to state {fragment:?}, got {message:?}"
        );
    }

    // The locale the analyzer does not analyse is named in the refusal, so the caller reads
    // back which locale it has to replace.
    let (_, refused) = call(
        &router,
        "POST",
        &analyzer_uri(&bot_id),
        Some(start_body("fr_FR", json!({}))),
    )
    .await;
    assert!(
        text(&refused, "message").contains("fr_FR") && !text(&refused, "message").contains(&bot_id),
        "the refusal of a locale the analyzer does not analyse names that locale and no other \
         identifier, got {refused:?}"
    );

    // Nothing the refusals named was recorded, and the bot's history stays empty.
    assert!(
        history(&router, "the refused requests", &bot_id, json!({}))
            .await
            .is_empty(),
        "a refused analysis records nothing"
    );

    // A read of an analysis under an id nothing was issued under answers the sentence this
    // service states for a read of a resource it does not hold; a cancel and a delete of one
    // name that id as the resource that failed to resolve.
    let (status, missing) = call(
        &router,
        "POST",
        &describe_uri(&bot_id, UNISSUED_REQUEST_ID),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 404,
        "a read of an analysis nothing issued answers 404, got {status} {missing:?}"
    );
    assert_eq!(
        error_code(&missing),
        "ResourceNotFoundException",
        "expected ResourceNotFoundException, got {missing:?}"
    );
    assert_eq!(
        text(&missing, "message"),
        state::RESOURCE_NOT_FOUND_MESSAGE,
        "a read states the service's one sentence for a resource it does not hold, got \
         {missing:?}"
    );

    let reads: Vec<(&str, &str, String)> = vec![
        (
            "a cancel of an analysis nothing issued",
            "PUT",
            stop_uri(&bot_id, UNISSUED_REQUEST_ID),
        ),
        (
            "a delete of an analysis nothing issued",
            "DELETE",
            recommendation_uri(&bot_id, UNISSUED_REQUEST_ID),
        ),
    ];
    for (case, method, uri) in reads {
        let (status, missing) = call(&router, method, &uri, Some(json!({}))).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404, got {status} {missing:?}"
        );
        assert_eq!(
            error_code(&missing),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {missing:?}"
        );
        let message = text(&missing, "message");
        assert!(
            message.contains(UNISSUED_REQUEST_ID) && message.contains("does not exist"),
            "case {case:?}: the refusal names the request id that failed to resolve, got \
             {message:?}"
        );
    }
}

/// RULE: a cancel stops an ONGOING analysis — it reports `Stopping` from the call that cancels
/// it, settles `Stopped` once the clock owes that, and generates no recommendations at all —
/// and a cancel of an analysis that is not ongoing is refused with the modelled
/// `ValidationException` naming the status it is in.
#[tokio::test]
async fn a_cancelled_analysis_settles_stopped_and_reports_no_recommendations() {
    let router = emulator();
    let locale_id = "en_US";
    let bot_id = host_locale(&router, "AnalyzerCancelBot", locale_id).await;
    // A locale with faults to find, so a cancelled analysis reporting none is the cancel's
    // doing and not an empty analysis.
    create_intent(
        &router,
        &bot_id,
        locale_id,
        &intent_body("OrderPizza", json!({})),
    )
    .await;

    let case = "a cancelled analysis";
    let request_id = started_id(&router, case, &bot_id, locale_id).await;
    let (status, stopped) = call(
        &router,
        "PUT",
        &stop_uri(&bot_id, &request_id),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected StopBotAnalyzer to answer 200, got {status} {stopped:?}"
    );
    assert_eq!(
        text(&stopped, "botAnalyzerStatus"),
        state::BOT_ANALYZER_STATUS_STOPPING,
        "a cancelled analysis reports the transient status, got {stopped:?}"
    );
    for (named, expected) in [
        ("botId", bot_id.as_str()),
        ("botVersion", "DRAFT"),
        ("localeId", locale_id),
        ("botAnalyzerRequestId", request_id.as_str()),
    ] {
        assert_eq!(
            text(&stopped, named),
            expected,
            "a cancel reports the record's {named} {expected:?}, got {stopped:?}"
        );
    }

    let settled = settled_analysis(
        &router,
        case,
        &bot_id,
        &request_id,
        state::BOT_ANALYZER_STATUS_STOPPING,
        json!({}),
    )
    .await;
    assert_eq!(
        text(&settled, "botAnalyzerStatus"),
        state::BOT_ANALYZER_STATUS_STOPPED,
        "a cancelled analysis settles stopped, got {settled:?}"
    );
    assert!(
        findings(case, &settled, locale_id).is_empty(),
        "a cancelled analysis generates no recommendations, got {settled:?}"
    );

    // An analysis that reached a terminal status has nothing left to cancel. The rows are the
    // two terminal statuses an analysis of this service reaches, plus the transient status a
    // cancel itself puts it in.
    let finished = started_id(&router, "a finished analysis", &bot_id, locale_id).await;
    settled_analysis(
        &router,
        "a finished analysis",
        &bot_id,
        &finished,
        state::BOT_ANALYZER_STATUS_PROCESSING,
        json!({}),
    )
    .await;
    let stopping = started_id(&router, "an analysis already stopping", &bot_id, locale_id).await;
    let (status, accepted) = call(
        &router,
        "PUT",
        &stop_uri(&bot_id, &stopping),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the first cancel to be accepted, got {status} {accepted:?}"
    );

    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "an analysis whose results are there",
            &finished,
            state::BOT_ANALYZER_STATUS_AVAILABLE,
        ),
        (
            "an analysis already stopped",
            &request_id,
            state::BOT_ANALYZER_STATUS_STOPPED,
        ),
        (
            "an analysis already being cancelled",
            &stopping,
            state::BOT_ANALYZER_STATUS_STOPPING,
        ),
    ];
    for (case, id, status_in) in rows {
        let (status, refused) =
            call(&router, "PUT", &stop_uri(&bot_id, id), Some(json!({}))).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400 refusal, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {refused:?}"
        );
        let message = text(&refused, "message");
        assert!(
            message.contains(id) && message.contains(status_in),
            "case {case:?}: the refusal names the analysis and the status it is in, got \
             {message:?}"
        );
    }
}

/// RULE: deleting an analysis forgets ONLY that analysis — it leaves the bot's history, a read
/// of its recommendations answers the resource the service no longer holds, and every other
/// analysis still reports what it found.
///
/// The history itself lists the analyses of the bot newest first, narrowed to the locale the
/// request names.
#[tokio::test]
async fn deleting_one_analysis_forgets_only_that_run() {
    let router = emulator();
    let locale_id = "en_US";
    let other_locale = "en_GB";
    let bot_id = host_locale(&router, "AnalyzerDeleteBot", locale_id).await;
    add_locale(&router, &bot_id, other_locale).await;
    for locale in [locale_id, other_locale] {
        create_intent(
            &router,
            &bot_id,
            locale,
            &intent_body("OrderPizza", json!({})),
        )
        .await;
    }

    let case = "the deleted analysis";
    let first = started_id(&router, case, &bot_id, locale_id).await;
    let second = started_id(&router, case, &bot_id, locale_id).await;
    let elsewhere = started_id(&router, case, &bot_id, other_locale).await;
    for id in [&first, &second, &elsewhere] {
        settled_analysis(
            &router,
            case,
            &bot_id,
            id,
            state::BOT_ANALYZER_STATUS_PROCESSING,
            json!({}),
        )
        .await;
    }
    let kept = findings(
        case,
        &describe_analysis(&router, case, &bot_id, &second, json!({})).await,
        locale_id,
    );
    assert!(
        !kept.is_empty(),
        "the analysis that is kept found something to recommend"
    );

    let (status, deleted) = call(
        &router,
        "DELETE",
        &recommendation_uri(&bot_id, &first),
        None,
    )
    .await;
    assert_eq!(
        status, 204,
        "expected DeleteBotAnalyzerRecommendation to answer 204, got {status} {deleted:?}"
    );

    // "Permanently deletes the recommendations and analysis results for a specific bot
    // analysis request [...] and cannot be undone": what the analysis held is gone, so a read
    // of its recommendations answers the resource the service no longer holds.
    let (status, missing) = call(
        &router,
        "POST",
        &describe_uri(&bot_id, &first),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 404,
        "a read of a deleted analysis answers 404, got {status} {missing:?}"
    );
    assert_eq!(
        error_code(&missing),
        "ResourceNotFoundException",
        "expected ResourceNotFoundException, got {missing:?}"
    );
    // A second delete finds nothing left to delete.
    let (status, again) = call(
        &router,
        "DELETE",
        &recommendation_uri(&bot_id, &first),
        None,
    )
    .await;
    assert_eq!(
        status, 404,
        "deleting an analysis that is already forgotten answers 404, got {status} {again:?}"
    );

    // Only that run was forgotten: every other analysis still reports what it found.
    let still_there = findings(
        case,
        &describe_analysis(&router, case, &bot_id, &second, json!({})).await,
        locale_id,
    );
    assert_eq!(
        still_there, kept,
        "the analysis that was not deleted reports what it found, got {still_there:?}"
    );
    describe_analysis(&router, case, &bot_id, &elsewhere, json!({})).await;

    // The history lists every analysis the bot still holds, newest first — "ordered by
    // creation date with the most recent first" — and the deleted one is no longer among them,
    // while the others are; narrowing it to one locale lists that locale's analyses.
    let listed = history(&router, case, &bot_id, json!({})).await;
    let ids: Vec<String> = listed.iter().map(|(id, _)| id.clone()).collect();
    assert_eq!(
        ids,
        vec![elsewhere.clone(), second.clone()],
        "the history lists the analyses the bot still holds, newest first, got {listed:?}"
    );
    assert!(
        !ids.contains(&first),
        "the deleted analysis leaves the history, got {listed:?}"
    );
    for (id, status_of) in &listed {
        assert_eq!(
            status_of,
            state::BOT_ANALYZER_STATUS_AVAILABLE,
            "the history reports the status each analysis carries, got {id:?} {status_of:?}"
        );
    }
    let narrowed = history(&router, case, &bot_id, json!({ "localeId": other_locale })).await;
    assert_eq!(
        narrowed
            .iter()
            .map(|(id, _)| id.clone())
            .collect::<Vec<String>>(),
        vec![elsewhere],
        "the history narrowed to one locale lists that locale's analyses, got {narrowed:?}"
    );

    // Each row is one page size the history is walked at, and the ids it has to serve in that
    // order.
    let rows: Vec<(&str, Value, usize)> = vec![
        ("one entry per page", json!({ "maxResults": 1 }), 1),
        ("the page size left to its default", json!({}), ids.len()),
    ];
    for (case, body, first_page) in rows {
        let mut walked: Vec<String> = Vec::new();
        let mut request = body.clone();
        loop {
            let (status, page) =
                call(&router, "POST", &history_uri(&bot_id), Some(request.clone())).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected ListBotAnalyzerHistory to answer 200, got {page:?}"
            );
            let served: Vec<String> = member(&page, "botAnalyzerHistoryList")
                .as_array()
                .map(|entries| {
                    entries
                        .iter()
                        .map(|entry| text(entry, "botAnalyzerRequestId"))
                        .collect()
                })
                .unwrap_or_default();
            assert!(
                served.len() <= first_page,
                "case {case:?}: no page carries more than the page size, got {page:?}"
            );
            walked.extend(served);
            let next = member(&page, "nextToken");
            let Some(token) = next.as_str() else {
                break;
            };
            request = body.clone();
            request
                .as_object_mut()
                .expect("the body is a JSON object")
                .insert("nextToken".to_string(), json!(token));
            assert!(
                walked.len() <= ids.len(),
                "case {case:?}: paging must terminate, walked {walked:?}"
            );
        }
        assert_eq!(
            walked, ids,
            "case {case:?}: the pages together are the bot's analyses, got {walked:?}"
        );
    }
}
