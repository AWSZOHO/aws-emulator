// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `SaveBrowserSessionProfile`.
//!
//! The rule under test: saving a browser session's state into a browser profile records,
//! ON THAT PROFILE, which session of which browser was saved into it and the instant of
//! the save — the instant the save reports as the profile's `lastUpdatedAt` — and that
//! record is what the component owning browser profiles reports from its own read of the
//! profile; a save is served only while the session is still active, so a session a stop
//! has terminated or whose time-to-live has run out is refused with the modelled 400 and
//! leaves the profile exactly as it was; and a profile, browser or session this
//! emulator does not hold is the modelled 404.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with — both AgentCore planes mounted on one engine, because the profile a save writes
//! is the CONTROL plane's resource and the session it reads is this plane's — so the wire
//! shape (routes, status codes, `restJson1` bodies, modelled error codes) is exercised,
//! not just the handler functions.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;
use std::time::Duration;

use aws_smithy_types::date_time::{DateTime, Format};
use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcorecontrol;

use super::harness::{age_browser_session, label};

/// The browser tool the service itself provides, held by every account without anything
/// creating it: the control plane's `BrowserId` pattern reserves this id as its first
/// alternative (source: smithy_query query="shape" shape="BrowserId" on the control
/// plane's model).
const SYSTEM_BROWSER: &str = "aws.browser.v1";

/// A `browserId`-shaped identifier nothing ever created, which therefore names no browser.
const MISSING_BROWSER: &str = "demo_missing_browser-0a1b2c3d4e";

/// A `BrowserProfileId`-shaped identifier nothing ever created, which therefore names no
/// browser profile. `BrowserProfileId`'s pattern is `^[a-zA-Z][a-zA-Z0-9_]{0,47}-[a-zA-Z0-9]{10}$`
/// (source: smithy_query query="operation" operation="SaveBrowserSessionProfile").
const MISSING_PROFILE: &str = "missing_profile-0a1b2c3d4e";

/// A `BrowserSessionId`-shaped identifier no start ever minted (`^[0-9a-zA-Z]{1,40}$`).
const MISSING_SESSION: &str = "0a1b2c3d4e5f60718293a4b5c6d7e8f9";

/// A `clientToken` of the modelled form: `ClientToken` is length 33..256, pattern
/// `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,256}$` (same source).
const TOKEN: &str = "saveBrowserSessionProfileToken0001";

/// A second one, for the case that retries a refused call under a FRESH token.
const OTHER_TOKEN: &str = "saveBrowserSessionProfileToken0002";

/// The emulator, with request authentication off so a test signs nothing, plus the shared
/// engine so a case can age a stored session's clock without sleeping.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcorecontrol::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Send one request and return its status and parsed JSON body (`Value::Null` for an empty
/// body). The SigV4 credential scope is what routes the request to these services.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(bytes::Bytes::new, |v| bytes::Bytes::from(v.to_string()));
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://bedrock-agentcore.us-east-1.amazonaws.com{path}"))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json")
        .body(payload)
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Create one browser profile through the control plane that owns profiles and return the
/// `profileId` it minted. `CreateBrowserProfile` is `PUT /browser-profiles`, answering 200
/// (source: smithy_query query="operation" operation="CreateBrowserProfile" on the control
/// plane's model).
async fn create_profile(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = send(router, "PUT", "/browser-profiles", Some(json!({"name": name}))).await;
    assert_eq!(
        status, 200,
        "the fixture profile must be created, got {status} with {created:?}"
    );
    created["profileId"].as_str().unwrap_or_default().to_string()
}

/// Create one custom browser through the control plane and return the `browserId` it
/// minted. `CreateBrowser` is `PUT /browsers`, answering 202.
async fn create_browser(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = send(
        router,
        "PUT",
        "/browsers",
        Some(json!({"name": name, "networkConfiguration": {"networkMode": "PUBLIC"}})),
    )
    .await;
    assert_eq!(
        status, 202,
        "the fixture browser must be created, got {status} with {created:?}"
    );
    created["browserId"].as_str().unwrap_or_default().to_string()
}

/// `StartBrowserSession`: `PUT /browsers/{browserIdentifier}/sessions/start`. Returns the
/// `sessionId` it minted.
async fn start_session(router: &MultiServiceRouter, browser: &str, body: Value) -> String {
    let (status, started) = send(
        router,
        "PUT",
        &format!("/browsers/{}/sessions/start", label(browser)),
        Some(body),
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture session must start, got {status} with {started:?}"
    );
    started["sessionId"].as_str().unwrap_or_default().to_string()
}

/// `StopBrowserSession`: `PUT /browsers/{browserIdentifier}/sessions/stop?sessionId=…`,
/// whose `sessionId` is an `@httpQuery` member.
async fn stop_session(router: &MultiServiceRouter, browser: &str, session_id: &str) {
    let (status, stopped) = send(
        router,
        "PUT",
        &format!(
            "/browsers/{}/sessions/stop?sessionId={}",
            label(browser),
            label(session_id)
        ),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture session must stop, got {status} with {stopped:?}"
    );
}

/// `SaveBrowserSessionProfile`: `PUT /browser-profiles/{profileIdentifier}/save`.
async fn save_profile(
    router: &MultiServiceRouter,
    profile: &str,
    browser: &str,
    session_id: &str,
    client_token: Option<&str>,
) -> (u16, Value) {
    let mut body = json!({"browserIdentifier": browser, "sessionId": session_id});
    if let Some(token) = client_token {
        body["clientToken"] = json!(token);
    }
    send(
        router,
        "PUT",
        &format!("/browser-profiles/{}/save", label(profile)),
        Some(body),
    )
    .await
}

/// `GetBrowserProfile`: `GET /browser-profiles/{profileId}`, the control plane's own read
/// of the profile a save writes.
async fn get_profile(router: &MultiServiceRouter, profile: &str) -> Value {
    let (status, read) = send(
        router,
        "GET",
        &format!("/browser-profiles/{}", label(profile)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "the profile must be readable, got {status} with {read:?}"
    );
    read
}

fn error_code(body: &Value) -> &str {
    body.get("__type").and_then(Value::as_str).unwrap_or("")
}

fn message(body: &Value) -> &str {
    body.get("message").and_then(Value::as_str).unwrap_or("")
}

fn text<'a>(body: &'a Value, name: &str) -> &'a str {
    body.get(name).and_then(Value::as_str).unwrap_or("")
}

/// A `DateTimestamp` member carries `@timestampFormat("date-time")`, so on this wire it is
/// an RFC 3339 string rather than an epoch number.
fn assert_date_time(case: &str, member_name: &str, value: &Value) {
    let rendered = value.as_str().unwrap_or_else(|| {
        panic!("case {case:?}: expected {member_name} as a date-time string, got {value:?}")
    });
    assert!(
        DateTime::from_str(rendered, Format::DateTime).is_ok(),
        "case {case:?}: expected {member_name} to parse as RFC 3339, got {rendered:?}"
    );
}

/// What the save of an ACTIVE session answers and what the profile then holds, for rows
/// differing along the browser the session runs on, the session's own time-to-live and
/// name, and whether the request carried a `clientToken`.
#[tokio::test]
async fn a_save_records_the_session_it_came_from_on_the_profile_it_names() {
    let (router, _engine) = emulator();
    let custom = create_browser(&router, "demo_browser").await;

    let cases: Vec<(&str, String, Value, Option<&str>)> = vec![
        (
            "the-service-provided-browser-with-no-optional-members",
            SYSTEM_BROWSER.to_string(),
            json!({}),
            None,
        ),
        (
            "a-custom-browser-at-the-lowest-timeout",
            custom.clone(),
            json!({"name": "a", "sessionTimeoutSeconds": 1}),
            None,
        ),
        (
            "a-custom-browser-at-the-highest-timeout-under-a-client-token",
            custom.clone(),
            json!({"name": "n".repeat(100), "sessionTimeoutSeconds": 28_800}),
            Some(TOKEN),
        ),
        (
            "a-session-started-under-the-profile-it-saves-into",
            SYSTEM_BROWSER.to_string(),
            json!({
                "sessionTimeoutSeconds": 1_800,
                "profileConfiguration": {"profileIdentifier": "shopping_profile-0a1b2c3d4e"},
            }),
            Some(OTHER_TOKEN),
        ),
    ];

    for (index, (case, browser, start_body, client_token)) in cases.into_iter().enumerate() {
        let profile = create_profile(&router, &format!("saved_profile_{index}")).await;
        let before = get_profile(&router, &profile).await;
        assert!(
            before.get("lastSavedAt").is_none_or(Value::is_null),
            "case {case:?}: a profile nothing has saved into holds no save, got {before:?}"
        );

        let session_id = start_session(&router, &browser, start_body).await;
        let (status, saved) =
            save_profile(&router, &profile, &browser, &session_id, client_token).await;

        assert_eq!(
            status, 200,
            "case {case:?}: expected the save to be served, got {status} with {saved:?}"
        );
        assert_eq!(
            text(&saved, "profileIdentifier"),
            profile,
            "case {case:?}: expected the profile the request addressed, got {saved:?}"
        );
        assert_eq!(
            text(&saved, "browserIdentifier"),
            browser,
            "case {case:?}: expected the browser the session runs on, got {saved:?}"
        );
        assert_eq!(
            text(&saved, "sessionId"),
            session_id,
            "case {case:?}: expected the session the profile was saved from, got {saved:?}"
        );
        assert_date_time(case, "lastUpdatedAt", &saved["lastUpdatedAt"]);

        // The profile the control plane OWNS is what holds the save: the session, the
        // browser and the instant the save answered with.
        let after = get_profile(&router, &profile).await;
        assert_eq!(
            text(&after, "lastSavedBrowserSessionId"),
            session_id,
            "case {case:?}: expected the profile to record the session saved into it, got {after:?}"
        );
        assert_eq!(
            text(&after, "lastSavedBrowserId"),
            browser,
            "case {case:?}: expected the profile to record that session's browser, got {after:?}"
        );
        assert_eq!(
            text(&after, "lastSavedAt"),
            text(&saved, "lastUpdatedAt"),
            "case {case:?}: expected the profile's save instant to be the one the save \
             reported, got {after:?}"
        );
        assert_eq!(
            text(&after, "lastUpdatedAt"),
            text(&saved, "lastUpdatedAt"),
            "case {case:?}: the save changed the profile, so it is the profile's last \
             update, got {after:?}"
        );
        // `BrowserProfileStatus` is READY | SAVING | DELETING | DELETED (source:
        // smithy_query query="shape" shape="BrowserProfileStatus" on the control plane's
        // model); a profile a save has completed into is usable again.
        assert_eq!(
            text(&after, "status"),
            "READY",
            "case {case:?}: expected a profile a save completed into to be usable, got {after:?}"
        );
        // A save reads the session and writes the profile: the session it came from is
        // still the session it was, status included.
        let (read_status, read_session) = send(
            &router,
            "GET",
            &format!(
                "/browsers/{}/sessions/get?sessionId={}",
                label(&browser),
                label(&session_id)
            ),
            None,
        )
        .await;
        assert_eq!(
            (read_status, text(&read_session, "status")),
            (200, "READY"),
            "case {case:?}: expected the saved session to still be running, got \
             {read_status} with {read_session:?}"
        );
    }
}

/// A profile holds the LAST save made into it, and each profile holds its own: the record
/// is per profile and is replaced by the next session that saves into it.
#[tokio::test]
async fn a_profile_holds_the_last_session_that_saved_into_it() {
    let (router, _engine) = emulator();
    let custom = create_browser(&router, "demo_second_browser").await;
    let first_profile = create_profile(&router, "first_profile").await;
    let second_profile = create_profile(&router, "second_profile").await;

    let system_session = start_session(&router, SYSTEM_BROWSER, json!({})).await;
    let custom_session = start_session(&router, &custom, json!({})).await;

    // Rows: the two sessions save into the FIRST profile in turn, and the second session
    // also saves into a profile of its own.
    let rows: Vec<(&str, &str, String, String)> = vec![
        (
            "the-first-session-into-the-first-profile",
            first_profile.as_str(),
            SYSTEM_BROWSER.to_string(),
            system_session.clone(),
        ),
        (
            "the-second-session-replaces-it-on-that-profile",
            first_profile.as_str(),
            custom.clone(),
            custom_session.clone(),
        ),
        (
            "and-records-itself-on-a-profile-of-its-own",
            second_profile.as_str(),
            custom.clone(),
            custom_session.clone(),
        ),
    ];

    for (case, profile, browser, session_id) in rows {
        let (status, saved) = save_profile(&router, profile, &browser, &session_id, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the save to be served, got {status} with {saved:?}"
        );
        let read = get_profile(&router, profile).await;
        assert_eq!(
            (
                text(&read, "lastSavedBrowserSessionId"),
                text(&read, "lastSavedBrowserId")
            ),
            (session_id.as_str(), browser.as_str()),
            "case {case:?}: expected the profile to hold the session that saved into it \
             last, got {read:?}"
        );
    }

    // The first profile holds the second session, and nothing of the save made into the
    // second profile leaked back into it.
    let first = get_profile(&router, &first_profile).await;
    assert_eq!(
        text(&first, "lastSavedBrowserSessionId"),
        custom_session,
        "each profile holds its own last save, got {first:?}"
    );
}

/// A save from a session that is no longer active is refused with the modelled 400, and
/// the profile is left exactly as it was — for rows differing along HOW the session stopped
/// being active.
#[tokio::test]
async fn a_save_from_a_session_that_is_not_active_is_refused_and_writes_nothing() {
    let (router, engine) = emulator();

    // Rows: a session a stop terminated, and a session whose time-to-live has run out
    // (reached by moving the stored session's clock back, never by sleeping).
    let rows: [(&str, bool); 2] = [
        ("stopped-by-stop-browser-session", true),
        ("past-its-time-to-live", false),
    ];

    for (case, stop_it) in rows {
        let profile = create_profile(&router, &format!("unsaved_profile_{}", case.len())).await;
        let session_id = start_session(
            &router,
            SYSTEM_BROWSER,
            json!({"sessionTimeoutSeconds": 60}),
        )
        .await;
        if stop_it {
            stop_session(&router, SYSTEM_BROWSER, &session_id).await;
        } else {
            age_browser_session(&engine, SYSTEM_BROWSER, &session_id, Duration::from_secs(120));
        }

        let (status, refused) =
            save_profile(&router, &profile, SYSTEM_BROWSER, &session_id, None).await;
        assert_eq!(
            (status, error_code(&refused)),
            (400, "ValidationException"),
            "case {case:?}: expected the modelled refusal for a session that is not \
             active, got {status} with {refused:?}"
        );
        assert_eq!(
            message(&refused),
            format!("Browser session {session_id} is not active"),
            "case {case:?}: expected the sentence this surface words a session that is no \
             longer running with, got {refused:?}"
        );

        let read = get_profile(&router, &profile).await;
        assert!(
            read.get("lastSavedAt").is_none_or(Value::is_null)
                && read.get("lastSavedBrowserSessionId").is_none_or(Value::is_null),
            "case {case:?}: a refused save writes nothing, got {read:?}"
        );
    }
}

/// Every resource a save addresses has to exist: the profile the URI names, the browser
/// the body names and that browser's session, each refused with the modelled 404 worded
/// after the resource that did not resolve.
#[tokio::test]
async fn a_save_naming_a_resource_this_emulator_does_not_hold_is_not_found() {
    let (router, _engine) = emulator();
    let profile = create_profile(&router, "resolvable_profile").await;
    let session_id = start_session(&router, SYSTEM_BROWSER, json!({})).await;

    let rows: Vec<(&str, String, String, String, String)> = vec![
        (
            "a-profile-nothing-created",
            MISSING_PROFILE.to_string(),
            SYSTEM_BROWSER.to_string(),
            session_id.clone(),
            format!("Browser profile not found: {MISSING_PROFILE}"),
        ),
        (
            "a-browser-nothing-created",
            profile.clone(),
            MISSING_BROWSER.to_string(),
            session_id.clone(),
            format!("Browser not found: {MISSING_BROWSER}"),
        ),
        (
            "a-session-no-start-minted",
            profile.clone(),
            SYSTEM_BROWSER.to_string(),
            MISSING_SESSION.to_string(),
            format!("Session not found: {MISSING_SESSION}"),
        ),
    ];

    for (case, addressed_profile, browser, session, expected) in rows {
        let (status, refused) =
            save_profile(&router, &addressed_profile, &browser, &session, None).await;
        assert_eq!(
            (status, error_code(&refused)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected the modelled 404, got {status} with {refused:?}"
        );
        assert_eq!(
            message(&refused),
            expected,
            "case {case:?}: expected the sentence naming the resource that did not \
             resolve, got {refused:?}"
        );
    }

    // The profile that does resolve was not written by any of those refusals.
    let read = get_profile(&router, &profile).await;
    assert!(
        read.get("lastSavedAt").is_none_or(Value::is_null),
        "a refused save writes nothing, got {read:?}"
    );
}

/// `clientToken` is an `@idempotencyToken` on an `@idempotent` operation: a token matching
/// an earlier save answers with that save instead of performing a second one — even once
/// the session it came from has terminated — while a FRESH token on a terminated session is
/// resolved on its own merits.
#[tokio::test]
async fn a_replayed_client_token_answers_with_the_save_it_already_performed() {
    let (router, _engine) = emulator();
    let profile = create_profile(&router, "replayed_profile").await;
    let session_id = start_session(&router, SYSTEM_BROWSER, json!({})).await;

    let (status, first) =
        save_profile(&router, &profile, SYSTEM_BROWSER, &session_id, Some(TOKEN)).await;
    assert_eq!(
        status, 200,
        "the first save must be served, got {status} with {first:?}"
    );
    let saved_at = get_profile(&router, &profile).await;

    stop_session(&router, SYSTEM_BROWSER, &session_id).await;

    let (replay_status, replayed) =
        save_profile(&router, &profile, SYSTEM_BROWSER, &session_id, Some(TOKEN)).await;
    assert_eq!(
        (replay_status, text(&replayed, "lastUpdatedAt")),
        (200, text(&first, "lastUpdatedAt")),
        "case \"replayed-token\": expected the save that token already performed, got \
         {replay_status} with {replayed:?}"
    );
    let after_replay = get_profile(&router, &profile).await;
    assert_eq!(
        (
            text(&after_replay, "lastUpdatedAt"),
            text(&after_replay, "lastSavedAt")
        ),
        (text(&saved_at, "lastUpdatedAt"), text(&saved_at, "lastSavedAt")),
        "case \"replayed-token\": a replay performs no second save, got {after_replay:?}"
    );

    let (fresh_status, fresh) = save_profile(
        &router,
        &profile,
        SYSTEM_BROWSER,
        &session_id,
        Some(OTHER_TOKEN),
    )
    .await;
    assert_eq!(
        (fresh_status, error_code(&fresh)),
        (400, "ValidationException"),
        "case \"fresh-token-on-a-terminated-session\": expected the modelled refusal, got \
         {fresh_status} with {fresh:?}"
    );
}
