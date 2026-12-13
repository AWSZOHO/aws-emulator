// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListBotLocales`.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves
//! on its socket, so the restJson1 routing, the modelled constraints and the error
//! envelopes are exercised exactly as a client sees them. The harness and the bot/locale
//! setup are the other suites', reused rather than copied.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one case:
//!
//! * the listing is built from the locales stored under the bot and bot version the URI
//!   names — and from no others — and each entry reports the stored record, which is what
//!   `DescribeBotLocale` reads back for the same locale, including the status the clock
//!   owes it and the instant its last build was submitted;
//! * the listing is ordered by the locale name, in the order the request asks for, and
//!   paged: a page holds no more than `maxResults` entries and `nextToken` resumes the
//!   same total order without losing or repeating an entry;
//! * a filter keeps the entries whose name satisfies it, for every modelled filter
//!   operator;
//! * a sort attribute, sort order, filter name, filter operator, page size or token the
//!   model or this operation does not accept is refused.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{call, emulator, error_code, member, seconds, text};
use crate::bot_locale::{host_bot, locale_body, locale_uri, locales_uri};
use crate::intents_and_builds::build_uri;

/// How long a poll for a status the clock owes may run before the test gives up. Generous
/// on purpose: the test waits for the CONDITION, never for a fixed time.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between looks.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The locales every listing assertion is run over. Their ids sort in a DIFFERENT order
/// from the names the service reports for them, which is what makes the order this
/// listing returns observable; the names come from the supported-locales table this
/// service answers `localeName` from (`state::SUPPORTED_LOCALES`), including entries the
/// recorded case did not carry.
const LISTED_LOCALES: [&str; 5] = ["ar_AE", "de_DE", "en_GB", "en_US", "fr_FR"];

/// The name the service reports for a locale id, read off the same table the handlers
/// answer from.
fn locale_name(locale_id: &str) -> String {
    state::locale_name(locale_id)
        .unwrap_or_else(|| panic!("locale {locale_id} must be one the service supports"))
        .to_string()
}

/// `ListBotLocales` is a POST on `CreateBotLocale`'s URI; `body` carries the sort, filter
/// and paging members.
async fn list(
    router: &MultiServiceRouter,
    bot_id: &str,
    bot_version: &str,
    body: Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &locales_uri(bot_id, bot_version),
        Some(body),
    )
    .await
}

/// The summaries of a listing, in the order the response put them.
fn summaries(response: &Value) -> Vec<Value> {
    member(response, "botLocaleSummaries")
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The `localeId`s of a listing, in the order the response put them.
fn listed_ids(response: &Value) -> Vec<String> {
    summaries(response)
        .iter()
        .map(|entry| text(entry, "localeId"))
        .collect()
}

/// One summary of a listing, by locale id.
fn summary_of(response: &Value, locale_id: &str) -> Value {
    summaries(response)
        .into_iter()
        .find(|entry| text(entry, "localeId") == locale_id)
        .unwrap_or(Value::Null)
}

/// Create a bot holding [`LISTED_LOCALES`] on its `DRAFT` version, each with a
/// description of its own, and answer the minted bot id.
async fn stocked_bot(router: &MultiServiceRouter, bot_name: &str) -> String {
    let bot_id = host_bot(router, bot_name).await;
    for locale_id in LISTED_LOCALES {
        let body = locale_body(
            locale_id,
            0.4,
            json!({ "description": format!("the {locale_id} locale") }),
        );
        let (status, created) = call(
            router,
            "PUT",
            &locales_uri(&bot_id, "DRAFT"),
            Some(body.clone()),
        )
        .await;
        assert_eq!(
            status, 202,
            "setup {locale_id}: expected CreateBotLocale to answer 202, got {status} \
             {created:?}"
        );
    }
    bot_id
}

/// The locale ids of [`LISTED_LOCALES`] in the order the listing returns them: by the
/// name the service reports, with the id as the tiebreak.
fn by_name() -> Vec<String> {
    let mut expected: Vec<String> = LISTED_LOCALES.iter().map(|id| (*id).to_string()).collect();
    expected.sort_by_key(|id| (locale_name(id), id.clone()));
    expected
}

/// Poll the listing until every entry reports the status the clock owes a locale that was
/// saved and not built, and answer the settled listing. Waits for the CONDITION, with a
/// deadline far longer than the transition needs.
async fn settled_listing(router: &MultiServiceRouter, bot_id: &str, case: &str) -> Value {
    let started = Instant::now();
    loop {
        let (status, response) = list(router, bot_id, "DRAFT", json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListBotLocales to answer 200, got {status} {response:?}"
        );
        let entries = summaries(&response);
        let settled = entries.len() == LISTED_LOCALES.len()
            && entries.iter().all(|entry| {
                text(entry, "botLocaleStatus") == state::BOT_LOCALE_STATUS_NOT_BUILT
            });
        if settled {
            return response;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: every locale must reach {} once the clock owes it, got {response:?}",
            state::BOT_LOCALE_STATUS_NOT_BUILT
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn a_listing_reports_the_locales_stored_under_the_bot_version_the_uri_names() {
    let router = emulator();
    let bot_id = stocked_bot(&router, "LocaleListingBot").await;

    let response = settled_listing(&router, &bot_id, "the stocked bot").await;
    assert_eq!(
        text(&response, "botId"),
        bot_id,
        "the listing must echo the bot it was scoped to, got {response:?}"
    );
    assert_eq!(
        text(&response, "botVersion"),
        "DRAFT",
        "the listing must echo the bot version it was scoped to, got {response:?}"
    );
    assert_eq!(
        listed_ids(&response).into_iter().collect::<BTreeSet<_>>(),
        LISTED_LOCALES
            .iter()
            .map(|id| (*id).to_string())
            .collect::<BTreeSet<_>>(),
        "the listing must report every stored locale of the version, got {response:?}"
    );
    assert_eq!(
        member(&response, "nextToken"),
        Value::Null,
        "a listing that fits one page carries no token, got {response:?}"
    );

    // Every entry is the stored record, which is what a read of the same locale reports.
    for locale_id in LISTED_LOCALES {
        let entry = summary_of(&response, locale_id);
        let (status, described) =
            call(&router, "GET", &locale_uri(&bot_id, "DRAFT", locale_id), None).await;
        assert_eq!(
            status, 200,
            "case {locale_id:?}: a listed locale must read back, got {status} {described:?}"
        );
        for reported in ["localeId", "localeName", "description", "botLocaleStatus"] {
            assert_eq!(
                member(&entry, reported),
                member(&described, reported),
                "case {locale_id:?}: the summary's {reported} must be the stored one, got \
                 {entry:?} against {described:?}"
            );
        }
        assert_eq!(
            text(&entry, "localeName"),
            locale_name(locale_id),
            "case {locale_id:?}: the summary must name the locale the way the service does, \
             got {entry:?}"
        );
        assert_eq!(
            seconds(&entry, "lastUpdatedDateTime"),
            seconds(&described, "lastUpdatedDateTime"),
            "case {locale_id:?}: the summary must report when the stored locale was last \
             updated, got {entry:?} against {described:?}"
        );
        assert_eq!(
            member(&entry, "lastBuildSubmittedDateTime"),
            Value::Null,
            "case {locale_id:?}: a locale no build was submitted for reports no build \
             instant, got {entry:?}"
        );
    }
}

#[tokio::test]
async fn a_listing_reports_the_build_a_locale_has_had_submitted() {
    let router = emulator();
    let bot_id = stocked_bot(&router, "BuiltLocaleListingBot").await;

    let built = "en_US";
    let (status, submitted) = call(
        &router,
        "POST",
        &build_uri(&bot_id, "DRAFT", built),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 202,
        "expected BuildBotLocale to answer 202, got {status} {submitted:?}"
    );

    let (status, response) = list(&router, &bot_id, "DRAFT", json!({})).await;
    assert_eq!(
        status, 200,
        "expected ListBotLocales to answer 200, got {status} {response:?}"
    );
    let (status, described) =
        call(&router, "GET", &locale_uri(&bot_id, "DRAFT", built), None).await;
    assert_eq!(
        status, 200,
        "expected DescribeBotLocale to answer 200, got {status} {described:?}"
    );

    // The build instant is the one the stored record carries, so the listing and the read
    // of that locale report the same one; every other locale of the bot has none.
    let entry = summary_of(&response, built);
    assert_eq!(
        seconds(&entry, "lastBuildSubmittedDateTime"),
        seconds(&described, "lastBuildSubmittedDateTime"),
        "case {built:?}: the summary must report when the build was submitted, got {entry:?} \
         against {described:?}"
    );
    for locale_id in LISTED_LOCALES.iter().filter(|id| **id != built) {
        let entry = summary_of(&response, locale_id);
        assert_eq!(
            member(&entry, "lastBuildSubmittedDateTime"),
            Value::Null,
            "case {locale_id:?}: a locale no build was submitted for reports no build \
             instant, got {entry:?}"
        );
    }
}

#[tokio::test]
async fn a_listing_holds_no_locale_of_another_bot_or_another_bot_version() {
    let router = emulator();
    let bot_id = stocked_bot(&router, "ScopedLocaleListingBot").await;
    let other_bot = host_bot(&router, "OtherLocaleListingBot").await;
    let (status, created) = call(
        &router,
        "PUT",
        &locales_uri(&other_bot, "DRAFT"),
        Some(locale_body("ja_JP", 0.4, json!({}))),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: expected CreateBotLocale to answer 202, got {status} {created:?}"
    );

    // (case, the bot the listing is scoped to, the version, the ids it must report)
    let rows: Vec<(&str, &str, &str, Vec<String>)> = vec![
        ("the stocked bot's draft", bot_id.as_str(), "DRAFT", by_name()),
        (
            "another bot's draft, holding a locale of its own",
            other_bot.as_str(),
            "DRAFT",
            vec!["ja_JP".to_string()],
        ),
        (
            "a numbered version nothing was created under",
            bot_id.as_str(),
            "1",
            Vec::new(),
        ),
        (
            "a bot id nothing backs",
            "ABCDEFGHIJ",
            "DRAFT",
            Vec::new(),
        ),
    ];

    for (case, bot, version, expected) in &rows {
        let (status, response) = list(
            &router,
            bot,
            version,
            json!({ "sortBy": { "attribute": "BotLocaleName", "order": "Ascending" } }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} {response:?}"
        );
        assert_eq!(
            &listed_ids(&response),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            listed_ids(&response)
        );
    }
}

#[tokio::test]
async fn a_listing_is_ordered_by_the_locale_name_in_the_order_the_request_asks_for() {
    let router = emulator();
    let bot_id = stocked_bot(&router, "SortedLocaleListingBot").await;

    let ascending = by_name();
    let descending: Vec<String> = ascending.iter().rev().cloned().collect();
    // The name order is NOT the id order for this table, so a listing that happened to be
    // ordered by id would fail every row.
    let mut by_id: Vec<String> = LISTED_LOCALES.iter().map(|id| (*id).to_string()).collect();
    by_id.sort();
    assert_ne!(
        ascending, by_id,
        "the locales under test must distinguish the name order from the id order"
    );

    // (case, sortBy, the ids the listing must report, in order)
    let rows: Vec<(&str, Value, Vec<String>)> = vec![
        ("no sort at all", json!(null), ascending.clone()),
        (
            "by locale name, ascending",
            json!({ "attribute": "BotLocaleName", "order": "Ascending" }),
            ascending.clone(),
        ),
        (
            "by locale name, descending",
            json!({ "attribute": "BotLocaleName", "order": "Descending" }),
            descending.clone(),
        ),
    ];

    for (case, sort_by, expected) in &rows {
        let body = match sort_by {
            Value::Null => json!({}),
            named => json!({ "sortBy": named.clone() }),
        };
        let (status, response) = list(&router, &bot_id, "DRAFT", body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} {response:?}"
        );
        assert_eq!(
            &listed_ids(&response),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            listed_ids(&response)
        );
    }
}

#[tokio::test]
async fn a_listing_is_paged_by_the_page_size_the_request_asks_for() {
    let router = emulator();
    let bot_id = stocked_bot(&router, "PagedLocaleListingBot").await;
    let expected = by_name();

    // Rows differ in the page size, including one page per entry, exactly the listing and
    // a size larger than it, and both ends of the order.
    for descending in [false, true] {
        for page_size in [1_usize, 2, 3, expected.len(), expected.len() + 5] {
            let order = if descending { "Descending" } else { "Ascending" };
            let case = format!("maxResults {page_size}, {order}");
            let mut walked: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            let mut pages = 0;
            loop {
                let mut body = json!({
                    "maxResults": page_size,
                    "sortBy": { "attribute": "BotLocaleName", "order": order },
                });
                if let Some(token) = &token {
                    body["nextToken"] = json!(token);
                }
                let (status, response) = list(&router, &bot_id, "DRAFT", body).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected 200, got {status} {response:?}"
                );
                let ids = listed_ids(&response);
                assert!(
                    ids.len() <= page_size,
                    "case {case:?}: a page must hold at most {page_size} entries, got {ids:?}"
                );
                walked.extend(ids);
                pages += 1;
                assert!(
                    pages <= expected.len() + 1,
                    "case {case:?}: paging must terminate, walked {walked:?}"
                );
                match member(&response, "nextToken").as_str() {
                    Some(next) => token = Some(next.to_string()),
                    None => break,
                }
            }
            let mut wanted = expected.clone();
            if descending {
                wanted.reverse();
            }
            assert_eq!(
                walked, wanted,
                "case {case:?}: paging must walk the listing once, in order, got {walked:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_filter_keeps_the_locales_whose_name_satisfies_it() {
    let router = emulator();
    let bot_id = stocked_bot(&router, "FilteredLocaleListingBot").await;

    // (case, filter, the ids the listing must report, in name order)
    let rows: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "a name equal to the name of one stored locale",
            json!({
                "name": "BotLocaleName",
                "values": [locale_name("de_DE")],
                "operator": "EQ",
            }),
            vec!["de_DE"],
        ),
        (
            "a name no locale of the bot carries",
            json!({
                "name": "BotLocaleName",
                "values": [locale_name("ja_JP")],
                "operator": "EQ",
            }),
            vec![],
        ),
        (
            "a fragment several names contain",
            json!({ "name": "BotLocaleName", "values": ["English"], "operator": "CO" }),
            vec!["en_GB", "en_US"],
        ),
        (
            "a fragment one name contains",
            json!({ "name": "BotLocaleName", "values": ["Gulf"], "operator": "CO" }),
            vec!["ar_AE"],
        ),
        (
            "a locale id rather than a locale name",
            json!({ "name": "BotLocaleName", "values": ["de_DE"], "operator": "EQ" }),
            vec![],
        ),
    ];

    for (case, filter, expected) in &rows {
        let (status, response) = list(
            &router,
            &bot_id,
            "DRAFT",
            json!({
                "filters": [filter.clone()],
                "sortBy": { "attribute": "BotLocaleName", "order": "Ascending" },
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} {response:?}"
        );
        let expected: Vec<String> = expected.iter().map(|id| (*id).to_string()).collect();
        assert_eq!(
            listed_ids(&response),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            listed_ids(&response)
        );
    }
}

#[tokio::test]
async fn a_listing_request_outside_what_the_model_accepts_is_refused() {
    let router = emulator();
    let bot_id = stocked_bot(&router, "RefusedLocaleListingBot").await;

    // Rows differ in which member is outside what the model or this operation accepts:
    // the sort attribute, the sort order, the filter name, the filter operator (`NE` is a
    // BOT filter operator, not a locale one), the page size at each side of the published
    // range, and a token this operation never issued.
    let rows: Vec<(&str, Value)> = vec![
        (
            "a sort attribute outside the enum",
            json!({ "sortBy": { "attribute": "BotLocaleId", "order": "Ascending" } }),
        ),
        (
            "a sort order outside the enum",
            json!({ "sortBy": { "attribute": "BotLocaleName", "order": "Sideways" } }),
        ),
        (
            "a filter name outside the enum",
            json!({
                "filters": [{ "name": "BotName", "values": ["English (US)"], "operator": "EQ" }],
            }),
        ),
        (
            "a filter operator the locale filter does not model",
            json!({
                "filters": [{
                    "name": "BotLocaleName",
                    "values": ["English (US)"],
                    "operator": "NE",
                }],
            }),
        ),
        (
            "a page size below the published minimum",
            json!({ "maxResults": 0 }),
        ),
        (
            "a page size above the published maximum",
            json!({ "maxResults": 1_001 }),
        ),
        (
            "a token this operation never issued",
            json!({ "nextToken": "not-a-token" }),
        ),
    ];

    for (case, body) in &rows {
        let (status, response) = list(&router, &bot_id, "DRAFT", body.clone()).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the request must be refused with 400, got {status} {response:?}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {response:?}"
        );
    }

    // Nothing the refusals touched changed what the listing reports.
    let (status, response) = list(&router, &bot_id, "DRAFT", json!({})).await;
    assert_eq!(
        status, 200,
        "expected ListBotLocales to answer 200, got {status} {response:?}"
    );
    assert_eq!(
        listed_ids(&response).into_iter().collect::<BTreeSet<_>>(),
        LISTED_LOCALES
            .iter()
            .map(|id| (*id).to_string())
            .collect::<BTreeSet<_>>(),
        "a refused listing must leave the stored locales alone, got {response:?}"
    );
}
