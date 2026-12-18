// SPDX-License-Identifier: CC0-1.0

//! The preference keys an AgentSpace accepts, against the model that declares them.
//!
//! The rule under test: the keys of `preferences` this service recognises are the value set
//! of the model's `AgentSpacePreferenceKey` enum — every key the model declares is stored and
//! reported, and a key it does not declare is refused with the modelled `ValidationException`
//! naming it. `AgentSpacePreferences` is a MAP, and the framework's constraint walk does not
//! validate map keys, so this is the one value set the handlers enforce themselves rather than
//! the modelled-constraint boundary.
//!
//! The rows are read out of the model snapshot here instead of being transcribed, and the set
//! the handlers enforce is the generated rendering of that same enum, so a refresh of the
//! snapshot that adds or renames a key is judged against the wire rather than against a copy
//! of the old value set: a key the refreshed model declares and the service refuses fails this
//! suite.
//!
//! Every case drives the service through the same router the emulator serves, so the routes,
//! status codes, protocol envelope and state are all exercised.

use std::collections::BTreeSet;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_devopsagent_devopsagent::state::AGENT_SPACE_PREFERENCE_KEYS;

/// A SigV4 credential scope naming this service's signing name (`aidevops`), which is how the
/// router resolves which service claims a request. Signature verification is switched off for
/// these tests, so the signature is a placeholder.
const AUTHORIZATION: &str = concat!(
    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-west-2/aidevops/aws4_request, ",
    "SignedHeaders=host, Signature=0123456789abcdef"
);

/// This crate's Smithy model, the one source of which keys a preference map may carry.
const MODEL: &str = include_str!("../../smithy-model/com-amazonaws-devopsagent-devopsagent.json");

/// The enum whose value set the keys of `AgentSpacePreferences` are drawn from — the map
/// declares it as its key shape.
const PREFERENCE_KEY_SHAPE: &str = "com.amazonaws.devopsagent#AgentSpacePreferenceKey";

/// The values the model's preference-key enum declares, derived from the model file.
///
/// A member's value is the one its `@enumValue` trait names, or, when it names none, the
/// member's own name — which is how Smithy defines an enum's value set.
fn modelled_preference_keys() -> BTreeSet<String> {
    let model: Value = serde_json::from_str(MODEL).expect("the crate's Smithy model parses");
    let shape = &model["shapes"][PREFERENCE_KEY_SHAPE];
    assert_eq!(
        shape["type"],
        json!("enum"),
        "the model must declare {PREFERENCE_KEY_SHAPE} as an enum, declares {:?}",
        shape["type"]
    );
    let members = shape["members"]
        .as_object()
        .unwrap_or_else(|| panic!("{PREFERENCE_KEY_SHAPE} declares no members: {shape}"));
    let keys: BTreeSet<String> = members
        .iter()
        .map(|(member, definition)| {
            definition
                .get("traits")
                .and_then(|traits| traits.get("smithy.api#enumValue"))
                .and_then(Value::as_str)
                .unwrap_or(member)
                .to_string()
        })
        .collect();
    assert!(
        !keys.is_empty(),
        "{PREFERENCE_KEY_SHAPE} declares no value for its members: {shape}"
    );
    keys
}

/// Keys the model does NOT declare, derived from the ones it does: a key with a character
/// appended, the same key upper-cased, and the empty key. Derived rather than listed, so the
/// refusal is exercised against the value set of whatever the model declares.
fn unmodelled_preference_keys(modelled: &BTreeSet<String>) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = Vec::new();
    for key in modelled {
        for (form, candidate) in [
            ("a declared key with a character appended", format!("{key}X")),
            ("a declared key upper-cased", key.to_uppercase()),
        ] {
            if !modelled.contains(&candidate) {
                rows.push((format!("{form} ({candidate})"), candidate));
            }
        }
    }
    rows.push(("the empty key".to_string(), String::new()));
    rows
}

/// A `preferences` map carrying exactly the entries named, built without naming any key
/// literally: every key under test is derived from the model.
fn preferences(entries: &[(&str, bool)]) -> Value {
    Value::Object(
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), json!(value)))
            .collect(),
    )
}

/// One emulator: a single shared engine behind the production router.
fn new_router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_devopsagent_devopsagent::EmulatedService::new(Arc::new(
            engine::InMemoryEngine::new(),
        )),
    );
    router
}

/// Send one request and return its status and parsed body (`Value::Null` for an empty body).
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .as_ref()
        .map(|b| Bytes::from(serde_json::to_vec(b).expect("serialize request body")))
        .unwrap_or_default();
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "aidevops.us-west-2.amazonaws.com")
        .header("authorization", AUTHORIZATION);
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("build request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            panic!(
                "response body is not JSON ({e}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// The wire error code (`__type`) of an error response.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `path` of every entry of a `ValidationException`'s `fieldList`.
fn field_paths(body: &Value) -> Vec<String> {
    body.get("fieldList")
        .and_then(Value::as_array)
        .map(|fields| {
            fields
                .iter()
                .map(|field| field["path"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Create an agent space carrying `preferences` and return its id and the response body.
async fn create_space(
    router: &MultiServiceRouter,
    case: &str,
    preferences: Value,
) -> (String, Value) {
    let (status, body) = call(
        router,
        "POST",
        "/v1/agentspaces",
        Some(json!({"name": "preference-keys", "preferences": preferences})),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateAgentSpace, got {status}: {body}"
    );
    let id = body["agentSpace"]["agentSpaceId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no agentSpace.agentSpaceId in {body}"))
        .to_string();
    (id, body)
}

/// Read an agent space back and return the `preferences` it reports.
async fn read_preferences(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, body) = call(router, "GET", &format!("/v1/agentspaces/{id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetAgentSpace, got {status}: {body}"
    );
    body["agentSpace"]["preferences"].clone()
}

/// RULE: the set the handlers hold a preference map to is the value set the model declares for
/// the map's key shape — not a transcription of it that a refresh of the model leaves behind.
#[test]
fn the_recognised_preference_keys_are_the_ones_the_model_declares() {
    let modelled = modelled_preference_keys();
    let recognised: BTreeSet<String> = AGENT_SPACE_PREFERENCE_KEYS
        .iter()
        .map(|key| (*key).to_string())
        .collect();
    assert_eq!(
        recognised, modelled,
        "the service recognises the preference keys {recognised:?}, the model declares \
         {modelled:?}"
    );
}

/// RULE, on the wire: every key the model declares is stored by a create and by an update and
/// reported by a read, for either value a preference takes.
///
/// The rows are every modelled key against both of a boolean's values, plus the whole declared
/// set carried at once, so a key the model declares that no operation stores fails here.
#[tokio::test]
async fn every_modelled_preference_key_is_stored_and_reported() {
    let router = new_router();
    let modelled = modelled_preference_keys();

    for key in &modelled {
        for value in [true, false] {
            let case = format!("create with {key}={value}");
            let (id, created) =
                create_space(&router, &case, preferences(&[(key.as_str(), value)])).await;
            assert_eq!(
                created["agentSpace"]["preferences"][key.as_str()],
                json!(value),
                "case {case:?}: the create reported {:?}",
                created["agentSpace"]["preferences"]
            );
            assert_eq!(
                read_preferences(&router, &case, &id).await[key.as_str()],
                json!(value),
                "case {case:?}: the read reported a different value"
            );

            // The update replaces the configured set, so the same key set the other way round
            // is stored and reported too.
            let case = format!("update {key} to {}", !value);
            let (status, updated) = call(
                &router,
                "PATCH",
                &format!("/v1/agentspaces/{id}"),
                Some(json!({"preferences": preferences(&[(key.as_str(), !value)])})),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from UpdateAgentSpace, got {status}: {updated}"
            );
            assert_eq!(
                updated["agentSpace"]["preferences"][key.as_str()],
                json!(!value),
                "case {case:?}: the update reported {:?}",
                updated["agentSpace"]["preferences"]
            );
            assert_eq!(
                read_preferences(&router, &case, &id).await[key.as_str()],
                json!(!value),
                "case {case:?}: the read reported a different value"
            );
        }
    }

    // The whole declared set at once, so no key is recognised only on its own.
    let case = "every declared key at once";
    let whole_set: Vec<(&str, bool)> = modelled.iter().map(|key| (key.as_str(), true)).collect();
    let (id, _) = create_space(&router, case, preferences(&whole_set)).await;
    let reported = read_preferences(&router, case, &id).await;
    for key in &modelled {
        assert_eq!(
            reported[key.as_str()],
            json!(true),
            "case {case:?}: {key} reads back as {:?} in {reported}",
            reported[key.as_str()]
        );
    }
}

/// RULE, on the wire: a key the model does not declare is refused with the modelled
/// `ValidationException` (HTTP 400) naming it, by the create and by the update alike, and the
/// refused call stores nothing.
///
/// The rows are derived from the declared value set, so they are keys this model does not
/// declare whatever it declares.
#[tokio::test]
async fn a_key_the_model_does_not_declare_is_refused() {
    let router = new_router();
    let modelled = modelled_preference_keys();
    let declared_key = modelled
        .iter()
        .next()
        .expect("the model declares at least one preference key")
        .clone();

    for (case, key) in unmodelled_preference_keys(&modelled) {
        // A map carrying only the unrecognised key, and one carrying it beside a declared one:
        // a map is refused for the key it carries, not for the ones it does not.
        for (shape, map) in [
            ("alone", preferences(&[(key.as_str(), true)])),
            (
                "beside a declared key",
                preferences(&[(key.as_str(), true), (declared_key.as_str(), true)]),
            ),
        ] {
            let case = format!("create, {case}, {shape}");
            let (status, body) = call(
                &router,
                "POST",
                "/v1/agentspaces",
                Some(json!({"name": "preference-keys", "preferences": map})),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400 for a key the model does not declare, got \
                 {status}: {body}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {body}"
            );
            assert!(
                field_paths(&body).contains(&format!("preferences.{key}")),
                "case {case:?}: the refusal must name the key it refused, reports {:?}",
                field_paths(&body)
            );
        }
    }

    // The update refuses the same keys, and leaves the configured set as the create stored it.
    let stored = preferences(&[(declared_key.as_str(), true)]);
    let (id, _) = create_space(&router, "update subject", stored.clone()).await;
    for (case, key) in unmodelled_preference_keys(&modelled) {
        let case = format!("update, {case}");
        let (status, body) = call(
            &router,
            "PATCH",
            &format!("/v1/agentspaces/{id}"),
            Some(json!({"preferences": preferences(&[(key.as_str(), true)])})),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 for a key the model does not declare, got {status}: \
             {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body}"
        );
        assert!(
            field_paths(&body).contains(&format!("preferences.{key}")),
            "case {case:?}: the refusal must name the key it refused, reports {:?}",
            field_paths(&body)
        );
        assert_eq!(
            read_preferences(&router, &case, &id).await,
            stored,
            "case {case:?}: the refused update changed the configured preferences"
        );
    }
}
