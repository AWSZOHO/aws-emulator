// SPDX-License-Identifier: CC0-1.0

//! The ONE Lex V2 setup call every runtime suite of this directory drives, carrying no test
//! of its own.
//!
//! Each suite in the `lexv2_runtime_*` family authors its bot through the Lex Models V2
//! control plane before it can take a turn, and every one of those calls is the same check:
//! dispatch it through the assembled router and fail the SETUP, naming the case, unless the
//! status is the one that call answers. Held here once rather than copied per suite, the way
//! [`crate::query_wire`] holds the wire helpers every query-protocol suite needs: the
//! assembled router's dispatch future carries every service's handler state inline, so one
//! copy of this function is one copy of that future rather than one per suite.

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::lex_signing_name_routing::{dispatch, Answer};

/// One Lex call that must be served, with the body it answered.
pub(crate) async fn lex_ok(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    path: &str,
    body: &str,
    expected: u16,
) -> Value {
    let answer: Answer = dispatch(router, method, path, body).await;
    assert_eq!(
        answer.status, expected,
        "setup {case}: expected HTTP {expected}, got {} {:?}: {}",
        answer.status, answer.error_code, answer.raw_body
    );
    answer.body
}

/// [`lex_ok`] for a suite that holds its request bodies as JSON documents.
pub(crate) async fn lex_ok_json(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    path: &str,
    body: &Value,
    expected: u16,
) -> Value {
    lex_ok(router, case, method, path, &body.to_string(), expected).await
}

/// How long a setup waits for a submitted build to reach a terminal status.
///
/// Generous: the control plane owes the transition on its own clock, and nothing here is
/// timing what that clock takes — the wait is on the CONDITION and this only bounds how long
/// a locale that will never build may hold a suite up.
const BUILD_BUDGET: ::std::time::Duration = ::std::time::Duration::from_secs(60);

/// How often that wait looks again.
const LOOK_AGAIN: ::std::time::Duration = ::std::time::Duration::from_millis(50);

/// Build the locale `locale_id` of the version `locales_uri` addresses and answer the locale
/// as it reads once the build has settled, failing the setup unless it settled `Built`.
///
/// The build's outcome is owed by the control plane's clock, so this LOOKS until the locale
/// reports a status a turn can be served against rather than sleeping a span on that
/// service's behalf. Both outcomes of a build are terminal, so the look stops at either
/// rather than waiting out the budget on a locale that will not build.
///
/// Held here because every suite of this family builds its fixture's locale exactly this way:
/// one copy of the loop rather than one per suite.
pub(crate) async fn built_locale(
    router: &MultiServiceRouter,
    locales_uri: &str,
    locale_id: &str,
) -> Value {
    let locale_uri = format!("{locales_uri}/{locale_id}");
    lex_ok(router, "BuildBotLocale", "POST", &locale_uri, "", 202).await;
    let deadline = ::std::time::Instant::now() + BUILD_BUDGET;
    let described = loop {
        let answer = lex_ok(router, "DescribeBotLocale", "GET", &locale_uri, "", 200).await;
        let status = answer["botLocaleStatus"].as_str().unwrap_or_default();
        if status == "Built" || status == "Failed" || ::std::time::Instant::now() >= deadline {
            break answer;
        }
        ::tokio::time::sleep(LOOK_AGAIN).await;
    };
    assert_eq!(
        described["botLocaleStatus"].as_str(),
        Some("Built"),
        "setup: the locale must reach Built before a turn can be served, last saw {described}"
    );
    described
}
