// SPDX-License-Identifier: CC0-1.0

//! The administrator account's phone number settings, end to end over the wire: the default
//! outbound calling name `UpdatePhoneNumberSettings` writes and `GetPhoneNumberSettings`
//! reports (`PUT` and `GET /settings/phone-number`).
//!
//! One rule: the read reports the name the last write SET and the instant of that write, and
//! reports both as ABSENT — an empty document under the modelled 200 — until a write has set
//! one; the operation models no not-found error for an account that has none.
//!
//! The rows differ along the dimensions the rule generalises over: the FORM of the name (both
//! published bounds of `CallingName`'s pattern, the empty name it admits, digits, letters and
//! the inner spaces it allows), how many writes precede the read, and whether the write was
//! admitted at all.
//!
//! The harness is the sibling suite's (`crate::account_user_lifecycle`): one router over one
//! fresh shared engine, dispatching real HTTP, so routing, deserialization, the modelled
//! constraints, the handler and the response envelope are all exercised.
//!
//! This service also serves these routes for a request that names no Amazon Chime endpoint
//! host at all, which is what a client of the Chime SDK Voice endpoint reaches when it
//! addresses the emulator directly. That the two endpoints answer from ONE account setting is
//! pinned by the router suite `chime_account_calling_name_is_one_setting`, which needs both
//! services.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::account_user_lifecycle::{call, router};

/// The error class a request the modelled constraints refuse is answered under: the validation
/// layer in FRONT of this service checks the contract the API publishes for the request and
/// answers under its own shape, which is every pre-handler refusal but the one a narrower
/// declaration of this service's own earns (`src/service/published_contract.rs`).
const MODELLED_RULE_CLASS: &str = "ValidationException";

/// Read the setting, asserting the modelled 200, and hand back the body.
async fn read_settings(router: &MultiServiceRouter, case: &str) -> Value {
    let (status, body) = call(router, "GET", "/settings/phone-number", None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    body
}

/// Write `calling_name`, asserting the modelled 204 with no body at all.
async fn write_setting(router: &MultiServiceRouter, case: &str, calling_name: &str) {
    let (status, body) = call(
        router,
        "PUT",
        "/settings/phone-number",
        Some(json!({ "CallingName": calling_name })),
    )
    .await;
    assert_eq!(
        status, 204,
        "case {case:?}: expected HTTP 204, got {status} with body {body}"
    );
    assert_eq!(
        body,
        Value::Null,
        "case {case:?}: expected an empty 204 body, got {body}"
    );
}

/// Names the modelled pattern `^$|^[a-zA-Z0-9 ]{2,15}$` admits.
/// Source: `smithy_query(query="shape", shape="CallingName")`.
fn admitted_calling_names() -> Vec<(&'static str, String)> {
    vec![
        ("the minimum length 2", "Ab".to_string()),
        ("the maximum length 15", "a".repeat(15)),
        ("the empty name the pattern admits", String::new()),
        ("digits only", "0123456789".to_string()),
        ("letters either case", "AcmeSupport".to_string()),
        ("inner spaces", "Acme Support 1".to_string()),
    ]
}

/// RULE: an account that has never had a calling name set is answered the modelled 200 with
/// both optional members absent, however often it is read.
#[tokio::test]
async fn an_untouched_account_is_answered_an_empty_document() {
    let router = router();

    for case in ["clean account", "clean account read again"] {
        let body = read_settings(&router, case).await;
        assert_eq!(
            body,
            json!({}),
            "case {case:?}: expected an empty document, got {body}"
        );
    }
}

/// One ISO-8601 instant written at a FIXED fractional resolution, so two stamps a renderer
/// wrote at different resolutions — one whose sub-second part carries its trailing zeros and
/// one whose does not — are ordered as the instants they are rather than as text.
///
/// Nine digits is the finest sub-second part such a stamp carries, so padding to it changes no
/// instant and makes the comparison below exact at every resolution.
fn at_one_resolution(stamp: &str) -> String {
    let (seconds, fraction) = match stamp.split_once('.') {
        Some((seconds, rest)) => (seconds, rest.trim_end_matches('Z')),
        None => (stamp.trim_end_matches('Z'), ""),
    };
    format!("{seconds}.{fraction:0<9}Z")
}

/// RULE: the read reports the name the last write set, with the instant of that write, and
/// keeps reporting it until another write replaces it.
#[tokio::test]
async fn the_written_calling_name_is_what_every_later_read_reports() {
    let router = router();
    let mut previous: Option<String> = None;

    for (case, name) in admitted_calling_names() {
        write_setting(&router, case, &name).await;

        let body = read_settings(&router, case).await;
        assert_eq!(
            body["CallingName"],
            json!(name),
            "case {case:?}: expected the submitted CallingName {name:?}, got {}",
            body["CallingName"]
        );
        let stamped = body["CallingNameUpdatedTimestamp"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected an ISO-8601 CallingNameUpdatedTimestamp, got {}",
                    body["CallingNameUpdatedTimestamp"]
                )
            })
            .to_string();

        // A second read answers the very same document: the read writes nothing, so neither
        // the name nor the instant moves because it was read.
        let again = read_settings(&router, case).await;
        assert_eq!(
            again, body,
            "case {case:?}: expected the second read to report {body}, got {again}"
        );

        // Each write is reported under its OWN instant, so the value belongs to the write
        // rather than to the read: a later write's stamp is at or after the earlier one's,
        // compared at one resolution ([`at_one_resolution`]) so the order is the instants'.
        if let Some(earlier) = previous {
            assert!(
                at_one_resolution(&stamped) >= at_one_resolution(&earlier),
                "case {case:?}: expected an update instant at or after the previous write's \
                 ({earlier}), got {stamped}"
            );
        }
        previous = Some(stamped);
    }
}

/// RULE: a name the modelled pattern does NOT admit never becomes the account's setting — it
/// is refused before the handler runs, and the read still reports the last admitted write.
#[tokio::test]
async fn a_name_outside_the_published_pattern_is_refused_and_changes_nothing() {
    let router = router();
    let kept = "Acme Support";
    write_setting(&router, "the admitted write", kept).await;

    // Rows: one character outside each published bound of `^$|^[a-zA-Z0-9 ]{2,15}$`, a
    // character outside its class, and the member left out altogether (it is `@required`).
    let refused: [(&str, Option<String>); 4] = [
        (
            "one character below the minimum length 2",
            Some("A".to_string()),
        ),
        (
            "one character past the maximum length 15",
            Some("a".repeat(16)),
        ),
        (
            "a character outside the class",
            Some("Acme-Support".to_string()),
        ),
        ("the required member absent", None),
    ];
    for (case, name) in refused {
        let request = match &name {
            Some(name) => json!({ "CallingName": name }),
            None => json!({}),
        };
        let (status, answered) = call(&router, "PUT", "/settings/phone-number", Some(request)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {answered}"
        );
        let code = answered["__type"].as_str().unwrap_or_default();
        assert!(
            code.ends_with(MODELLED_RULE_CLASS),
            "case {case:?}: expected the refusal class {MODELLED_RULE_CLASS}, got {answered}"
        );

        let read = read_settings(&router, case).await;
        assert_eq!(
            read["CallingName"],
            json!(kept),
            "case {case:?}: expected the refused write to leave {kept:?} in place, got {}",
            read["CallingName"]
        );
    }
}
