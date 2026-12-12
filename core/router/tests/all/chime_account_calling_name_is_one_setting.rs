// SPDX-License-Identifier: CC0-1.0

//! The account's default outbound calling name is ONE setting, whichever Amazon Chime
//! endpoint a client reaches it through.
//!
//! `GetPhoneNumberSettings` and `UpdatePhoneNumberSettings` are bound identically
//! (`GET` and `PUT /settings/phone-number`) by the legacy Amazon Chime model and by the Chime
//! SDK Voice model, which was carved out of it keeping its telephony URIs. Nothing in such a
//! request's path says which of the two it is about, so the family's claim rule decides by the
//! ENDPOINT it addresses (`all/chime_family_signing_name_routing.rs` pins that table): a
//! request that names no family endpoint host is the legacy endpoint's, and one addressed to
//! `voice-chime` is the Voice endpoint's.
//!
//! The setting itself is the ACCOUNT's, not either endpoint's. So this suite pins the rule
//! that follows: a calling name written through either endpoint is the name BOTH report, with
//! the instant of that write, and an account no write has touched is answered the modelled 200
//! with both optional members absent — an empty document — at both. Two services are needed to
//! state it, which is why it is a router suite: one service alone cannot show that the two
//! endpoints answer from one record.

use std::sync::Arc;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header whose credential scope names the signing name all six
/// Chime services share. The signature is never checked: the router below runs with request
/// authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTCHIME/20260101/us-east-1/chime/aws4_request, \
     SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000";

/// A bare emulator host, which names no family endpoint: such a request is the LEGACY Amazon
/// Chime endpoint's.
const NO_ENDPOINT_NAMED: &str = "localhost:9297";

/// The host that addresses the Chime SDK Voice endpoint (`aws.api#service$endpointPrefix`
/// `voice-chime`).
const VOICE_ENDPOINT: &str = "voice-chime.us-east-1.amazonaws.com";

/// The legacy Amazon Chime service and the Chime SDK Voice service, mounted on ONE shared
/// engine exactly as the router mounts them.
fn router_with_both_chime_telephony_endpoints() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_chime_ucbuzzconsoleservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_chimesdkvoice_chimesdktelephonyservice::EmulatedService::new(engine),
    );
    router
}

/// One answer from the router: the status and the body, kept as raw bytes so a 204's empty
/// body is assertable too.
struct Answer {
    status: u16,
    body: Bytes,
}

impl Answer {
    fn json(&self, case: &str) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: expected a JSON body, got {:?} ({error})",
                String::from_utf8_lossy(&self.body)
            )
        })
    }
}

/// Dispatch one `chime`-signed request, addressed to `host`.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    host: &str,
    path: &str,
    body: Option<Value>,
) -> Answer {
    let payload = match body {
        Some(value) => Bytes::from(serde_json::to_vec(&value).expect("a JSON value serializes")),
        None => Bytes::new(),
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("content-type", "application/json")
        .header("authorization", AUTHORIZATION)
        .body(payload)
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        body: response.into_body(),
    }
}

/// Read the setting at `host` and hand back the body, asserting the modelled 200.
async fn read_settings(router: &MultiServiceRouter, case: &str, host: &str) -> Value {
    let reply = call(router, "GET", host, "/settings/phone-number", None).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected HTTP 200 from {host}, got {} with body {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    reply.json(case)
}

/// Write `calling_name` at `host`, asserting the modelled 204 with no body.
async fn write_setting(router: &MultiServiceRouter, case: &str, host: &str, calling_name: &str) {
    let reply = call(
        router,
        "PUT",
        host,
        "/settings/phone-number",
        Some(json!({ "CallingName": calling_name })),
    )
    .await;
    assert_eq!(
        reply.status, 204,
        "case {case:?}: expected HTTP 204 from {host}, got {} with body {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    assert!(
        reply.body.is_empty(),
        "case {case:?}: expected an empty 204 body from {host}, got {:?}",
        String::from_utf8_lossy(&reply.body)
    );
}

/// RULE: an account no write has touched is answered the modelled 200 with both optional
/// members absent, at BOTH endpoints that bind the route.
#[tokio::test]
async fn an_untouched_account_reports_no_calling_name_at_either_endpoint() {
    let router = router_with_both_chime_telephony_endpoints();

    for (case, host) in [
        ("no endpoint named", NO_ENDPOINT_NAMED),
        ("the voice endpoint", VOICE_ENDPOINT),
    ] {
        let body = read_settings(&router, case, host).await;
        assert_eq!(
            body,
            json!({}),
            "case {case:?}: expected an empty document, got {body}"
        );
    }
}

/// RULE: the calling name a write set is the name BOTH endpoints report, with the instant of
/// that write — so the two endpoints read and write one account setting.
///
/// Rows differ along which endpoint the write was addressed to and along the FORM of the name
/// (both published bounds of `CallingName`'s pattern `^$|^[a-zA-Z0-9 ]{2,15}$`, the empty name
/// it admits, digits, and the inner spaces it allows).
/// Source: `smithy_query(query="shape", shape="CallingName")`.
#[tokio::test]
async fn a_calling_name_written_at_either_endpoint_is_reported_by_both() {
    let router = router_with_both_chime_telephony_endpoints();

    let rows: [(&str, &str, String); 6] = [
        (
            "written with no endpoint named, minimum length 2",
            NO_ENDPOINT_NAMED,
            "Ab".to_string(),
        ),
        (
            "written at the voice endpoint, maximum length 15",
            VOICE_ENDPOINT,
            "a".repeat(15),
        ),
        (
            "written with no endpoint named, the empty name",
            NO_ENDPOINT_NAMED,
            String::new(),
        ),
        (
            "written at the voice endpoint, digits only",
            VOICE_ENDPOINT,
            "0123456789".to_string(),
        ),
        (
            "written with no endpoint named, inner spaces",
            NO_ENDPOINT_NAMED,
            "Acme Support 1".to_string(),
        ),
        (
            "written at the voice endpoint, letters either case",
            VOICE_ENDPOINT,
            "AcmeSupport".to_string(),
        ),
    ];

    for (case, written_at, name) in rows {
        write_setting(&router, case, written_at, &name).await;

        for host in [NO_ENDPOINT_NAMED, VOICE_ENDPOINT] {
            let body = read_settings(&router, case, host).await;
            assert_eq!(
                body["CallingName"],
                json!(name),
                "case {case:?}: expected {host} to report CallingName {name:?}, got {}",
                body["CallingName"]
            );
            let carried = body["CallingNameUpdatedTimestamp"].clone();
            let text = carried.as_str().unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected {host} to report an ISO-8601 \
                     CallingNameUpdatedTimestamp, got {carried}"
                )
            });
            assert!(
                DateTime::from_str(text, Format::DateTime).is_ok(),
                "case {case:?}: expected {host} to report an ISO-8601 instant, got {text:?}"
            );
        }
    }
}

/// RULE: reading the setting writes nothing, so a read through either endpoint leaves the
/// value — and the instant — exactly as the last write left them.
#[tokio::test]
async fn reading_the_setting_through_either_endpoint_changes_nothing() {
    let router = router_with_both_chime_telephony_endpoints();
    let case = "read repeatedly at both endpoints";
    write_setting(&router, case, VOICE_ENDPOINT, "Acme Support").await;

    let first = read_settings(&router, case, NO_ENDPOINT_NAMED).await;
    for host in [
        NO_ENDPOINT_NAMED,
        VOICE_ENDPOINT,
        NO_ENDPOINT_NAMED,
        VOICE_ENDPOINT,
    ] {
        let again = read_settings(&router, case, host).await;
        assert_eq!(
            again, first,
            "case {case:?}: expected {host} to report {first} unchanged, got {again}"
        );
    }
}
