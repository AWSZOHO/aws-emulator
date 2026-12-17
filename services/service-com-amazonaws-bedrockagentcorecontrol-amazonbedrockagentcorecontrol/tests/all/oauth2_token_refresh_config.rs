// SPDX-License-Identifier: CC0-1.0

//! The access-token refresh configuration of an OAuth2 credential provider, end to end over
//! HTTP.
//!
//! RULE: a member the model declares on a provider configuration INPUT and on the
//! configuration OUTPUT the same provider's reads report is stored by the write that carried
//! it and reported, with the value the request supplied, by the create, by the update and by
//! every later read — and reported as absent when the request supplied none, rather than as a
//! value this service invented. A value outside the member's own modelled `@range` is refused
//! HTTP 400 `ValidationException` and leaves the provider as it was.
//!
//! `tokenRefreshConfig` is that member here: `CustomOauth2ProviderConfigInput` and
//! `CustomOauth2ProviderConfigOutput` both declare it, targeting `TokenRefreshConfigType`,
//! whose required `refreshBeforeExpirySeconds` carries `@range(min: 0, max: 3600)`
//! (`smithy_query(query="shape",shape="TokenRefreshConfigType,CustomOauth2ProviderConfigOutput",
//! model_path="services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json")`).
//! The rows differ along the value (each published bound, one inside the range and one past
//! each bound), along whether the request supplied the member at all, and along which write
//! supplied it — the create or the update.
//!
//! Secrets Manager is mounted beside this service on ONE engine, the shape
//! `core/router/src/lib.rs` mounts them in, because a provider's client secret is stored in a
//! real secret there.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region every request in this suite signs for.
const REGION: &str = "eu-west-1";

/// The authorization server every provider below is configured with: the OpenID Connect
/// discovery document, which `Oauth2Discovery$discoveryUrl`'s pattern admits.
const DISCOVERY_URL: &str = "https://accounts.example.com/.well-known/openid-configuration";

/// The bounds `@range` puts on `RefreshBeforeExpirySeconds`, the target of
/// `TokenRefreshConfigType$refreshBeforeExpirySeconds` (`smithy_query(query="shape",
/// shape="TokenRefreshConfigType")`).
const REFRESH_SECONDS_MIN: i64 = 0;
const REFRESH_SECONDS_MAX: i64 = 3600;

struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        Self { router }
    }

    /// POST one `restJson1` operation of this service, signed for [`REGION`].
    async fn post(&self, uri: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri(uri)
            .header("content-type", "application/json")
            .header("host", "bedrock-agentcore-control.amazonaws.com")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/aws4_request, SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body is serializable"),
            ))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    async fn create(&self, name: &str, configuration: &Value) -> (u16, Value) {
        self.post(
            "/identities/CreateOauth2CredentialProvider",
            &json!({
                "name": name,
                "credentialProviderVendor": "CustomOauth2",
                "oauth2ProviderConfigInput": configuration,
            }),
        )
        .await
    }

    async fn update(&self, name: &str, configuration: &Value) -> (u16, Value) {
        self.post(
            "/identities/UpdateOauth2CredentialProvider",
            &json!({
                "name": name,
                "credentialProviderVendor": "CustomOauth2",
                "oauth2ProviderConfigInput": configuration,
            }),
        )
        .await
    }

    async fn get(&self, name: &str) -> (u16, Value) {
        self.post(
            "/identities/GetOauth2CredentialProvider",
            &json!({"name": name}),
        )
        .await
    }
}

/// The error code `restJson1` puts in `__type` / `x-amzn-errortype`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// A custom provider's configuration, carrying `tokenRefreshConfig` when `refresh_seconds`
/// names one and omitting the member entirely when it does not.
fn custom_config(refresh_seconds: Option<i64>) -> Value {
    let mut configuration = json!({
        "oauthDiscovery": {"discoveryUrl": DISCOVERY_URL},
        "clientId": "a-client",
        "clientSecret": "a-secret",
    });
    if let Some(seconds) = refresh_seconds {
        configuration["tokenRefreshConfig"] = json!({"refreshBeforeExpirySeconds": seconds});
    }
    json!({ "customOauth2ProviderConfig": configuration })
}

/// What a response reports as the refresh configuration of a custom provider, `Value::Null`
/// when it reports none.
fn reported_refresh_config(body: &Value) -> Value {
    body["oauth2ProviderConfigOutput"]["customOauth2ProviderConfig"]["tokenRefreshConfig"].clone()
}

/// What the request asked the configuration to be reported as: the member it carried, or
/// absent when it carried none.
fn expected_refresh_config(refresh_seconds: Option<i64>) -> Value {
    refresh_seconds.map_or(Value::Null, |seconds| {
        json!({"refreshBeforeExpirySeconds": seconds})
    })
}

/// RULE: the refresh configuration the create carried is reported by the create and by every
/// later read of that provider, and a create that carried none reports none.
#[tokio::test]
async fn the_refresh_configuration_a_create_carried_round_trips_through_the_read() {
    let emulator = Emulator::new();

    // (case, provider name, the seconds the create carries — `None` omits the member)
    let rows: [(&str, &str, Option<i64>); 4] = [
        (
            "the lower bound of the modelled range",
            "refresh-at-the-minimum",
            Some(REFRESH_SECONDS_MIN),
        ),
        (
            "a value inside the range",
            "refresh-inside-the-range",
            Some(300),
        ),
        (
            "the upper bound of the modelled range",
            "refresh-at-the-maximum",
            Some(REFRESH_SECONDS_MAX),
        ),
        (
            "no refresh configuration at all",
            "refresh-unconfigured",
            None,
        ),
    ];

    for (case, provider, refresh_seconds) in rows {
        let expected = expected_refresh_config(refresh_seconds);
        let (status, created) = emulator
            .create(provider, &custom_config(refresh_seconds))
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected HTTP 201 from the create, got {status} ({created})"
        );
        assert_eq!(
            reported_refresh_config(&created),
            expected,
            "case {case:?}: expected the create to report {expected}, got {created}"
        );

        let (status, fetched) = emulator.get(provider).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from the read, got {status} ({fetched})"
        );
        assert_eq!(
            reported_refresh_config(&fetched),
            expected,
            "case {case:?}: expected the read to report {expected}, got {fetched}"
        );
    }
}

/// RULE: an update reports and stores the refresh configuration IT carried — a new value
/// replaces the stored one, and an update carrying none leaves the provider reporting none.
#[tokio::test]
async fn an_update_reports_the_refresh_configuration_it_carried() {
    let emulator = Emulator::new();

    // (case, provider name, the seconds the create carries, the seconds the update carries)
    let rows: [(&str, &str, Option<i64>, Option<i64>); 4] = [
        (
            "a configured provider given a new value",
            "refresh-replaced",
            Some(120),
            Some(REFRESH_SECONDS_MAX),
        ),
        (
            "an unconfigured provider given one",
            "refresh-added",
            None,
            Some(REFRESH_SECONDS_MIN),
        ),
        (
            "a configured provider given none",
            "refresh-dropped",
            Some(600),
            None,
        ),
        (
            "an unconfigured provider left alone",
            "refresh-still-absent",
            None,
            None,
        ),
    ];

    for (case, provider, created_seconds, updated_seconds) in rows {
        let (status, created) = emulator
            .create(provider, &custom_config(created_seconds))
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected HTTP 201 from the create, got {status} ({created})"
        );

        let expected = expected_refresh_config(updated_seconds);
        let (status, updated) = emulator
            .update(provider, &custom_config(updated_seconds))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from the update, got {status} ({updated})"
        );
        assert_eq!(
            reported_refresh_config(&updated),
            expected,
            "case {case:?}: expected the update to report {expected}, got {updated}"
        );

        let (status, fetched) = emulator.get(provider).await;
        assert_eq!(
            (status, reported_refresh_config(&fetched)),
            (200, expected.clone()),
            "case {case:?}: expected the read after the update to report {expected}, got \
             {status} ({fetched})"
        );
    }
}

/// RULE: a refresh interval outside the member's modelled range is refused HTTP 400
/// `ValidationException`, and the provider it was sent for is left as it was.
///
/// The rows drive one step past each published bound, on the create (where the refusal must
/// leave no provider behind) and on the update (where it must leave the stored configuration
/// untouched).
#[tokio::test]
async fn a_refresh_interval_outside_the_modelled_range_is_refused() {
    let emulator = Emulator::new();

    // The provider the update rows are sent against, created with a value inside the range.
    let held = "refresh-held";
    let held_seconds = Some(900);
    let (status, created) = emulator.create(held, &custom_config(held_seconds)).await;
    assert_eq!(
        status, 201,
        "the provider the update rows address is created, got {status} ({created})"
    );

    // (case, the seconds the request carries)
    let rows: [(&str, i64); 2] = [
        ("one second below the lower bound", REFRESH_SECONDS_MIN - 1),
        ("one second above the upper bound", REFRESH_SECONDS_MAX + 1),
    ];

    for (case, seconds) in rows {
        let configuration = custom_config(Some(seconds));

        let name = format!("refresh-refused-{}", seconds.unsigned_abs());
        let (status, refused) = emulator.create(&name, &configuration).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected HTTP 400 ValidationException from the create, got {status} \
             ({refused})"
        );
        let (status, fetched) = emulator.get(&name).await;
        assert_eq!(
            (status, error_code(&fetched).as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: the refused create left no provider behind, got {status} ({fetched})"
        );

        let (status, refused) = emulator.update(held, &configuration).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected HTTP 400 ValidationException from the update, got {status} \
             ({refused})"
        );
        let (status, fetched) = emulator.get(held).await;
        assert_eq!(
            (status, reported_refresh_config(&fetched)),
            (200, expected_refresh_config(held_seconds)),
            "case {case:?}: the refused update left the stored configuration as it was, got \
             {status} ({fetched})"
        );
    }
}
