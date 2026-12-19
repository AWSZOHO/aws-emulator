// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `AuthConfig` rules both application write paths apply
//! (`CreateApplication` and `UpdateApplication`), read back through `GetApplication`
//! and `ListApplications`.
//!
//! Every assertion goes over the wire through the same [`MultiServiceRouter`] the
//! production emulator mounts (see `harness.rs`), and only the HTTP status, the
//! `x-amzn-errortype` header and the JSON body are inspected. Nothing reaches into the
//! service's state struct, so a response that is not computed from persisted state
//! cannot pass.
//!
//! The suites are tables. The rule under test is that `AuthType` selects which other
//! members an authentication setting may carry, so the rows differ along what that
//! generalises over: which of the two authentication types is named (or none), which of
//! the other two members travel with it, and — for the audience the service reserves —
//! where in the value the reserved host appears. The combination the issue recorded is
//! one row of many, and each illegal row is sent to BOTH write paths, because one shared
//! rule governs both.

use serde_json::{json, Value};

use super::harness::{encode_label, Emulator, Reply, REGION};

/// A `CredentialProviderIdentifier` is an `Arn` (`len 1..2048`, pattern
/// `^arn:aws:[A-Za-z0-9][A-Za-z0-9_/.-]{0,62}:...`), so a row that means to carry one
/// carries a value the boundary admits.
const SECRET_ARN: &str = "arn:aws:secretsmanager:us-east-1:123456789012:secret:app-key";
const OTHER_SECRET_ARN: &str = "arn:aws:secretsmanager:us-west-2:123456789012:secret:other-key";

/// `AudienceOverride` is an `Identifier` (`len 1..255`, pattern `\S`).
const AUDIENCE_MAX: usize = 255;

/// `POST /applications` with `body`.
async fn create(emulator: &Emulator, body: Value) -> Reply {
    emulator
        .send("POST", "/applications", REGION, Some(body))
        .await
}

/// `GET /applications/{Arn}`: the identifier travels in a `@httpLabel`, so its `:` and
/// `/` are percent-encoded.
async fn get(emulator: &Emulator, identifier: &str) -> Reply {
    emulator
        .send(
            "GET",
            &format!("/applications/{}", encode_label(identifier)),
            REGION,
            None,
        )
        .await
}

/// `PATCH /applications/{Arn}` with `body`.
async fn update(emulator: &Emulator, identifier: &str, body: Value) -> Reply {
    emulator
        .send(
            "PATCH",
            &format!("/applications/{}", encode_label(identifier)),
            REGION,
            Some(body),
        )
        .await
}

/// How many applications the store holds, read through `ListApplications`.
async fn stored_count(emulator: &Emulator) -> usize {
    let reply = emulator.send("GET", "/applications", REGION, None).await;
    assert_eq!(
        reply.status, 200,
        "ListApplications must answer so a case can count what is stored, got {} with {}",
        reply.status, reply.body
    );
    reply
        .field("Applications")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or_default()
}

/// A `CreateApplication` body carrying `auth_config`, under the name `name`.
fn application_body(name: &str, auth_config: Option<Value>) -> Value {
    let mut body = json!({
        "Name": name,
        "Namespace": "auth-config-namespace",
        "ApplicationSourceConfig": {
            "ExternalUrlConfig": { "AccessUrl": "https://example.com/app" }
        },
    });
    if let Some(auth_config) = auth_config {
        body["AuthConfig"] = auth_config;
    }
    body
}

/// Every `AuthConfig` the model forbids, with the member and the constraint the refusal
/// has to name. Rows differ in the authentication type named (both enum values and none
/// at all), in which other members travel with it, and in where the reserved audience
/// host sits inside the value.
fn illegal_auth_configs() -> Vec<(&'static str, Value, String)> {
    let credential_not_with_jwt =
        "AuthConfig.CredentialProviderIdentifier must not be specified when AuthType is \
         CONNECT_JWT."
            .to_string();
    let credential_required =
        "AuthConfig.CredentialProviderIdentifier must be specified when AuthType is API_KEY."
            .to_string();
    let audience_only_with_jwt =
        "AuthConfig.AudienceOverride can be specified only when AuthType is CONNECT_JWT."
            .to_string();
    let audience_reserved =
        "AuthConfig.AudienceOverride must not contain connect.amazonaws.com.".to_string();
    vec![
        (
            "issue's recorded case: CONNECT_JWT with a credential provider",
            json!({ "AuthType": "CONNECT_JWT", "CredentialProviderIdentifier": SECRET_ARN }),
            credential_not_with_jwt.clone(),
        ),
        (
            "CONNECT_JWT with a credential provider and a legal audience",
            json!({
                "AuthType": "CONNECT_JWT",
                "CredentialProviderIdentifier": SECRET_ARN,
                "AudienceOverride": "https://audience.example.com",
            }),
            credential_not_with_jwt,
        ),
        (
            "API_KEY without the credential provider it authenticates with",
            json!({ "AuthType": "API_KEY" }),
            credential_required.clone(),
        ),
        (
            "API_KEY with an audience but no credential provider",
            json!({ "AuthType": "API_KEY", "AudienceOverride": "https://audience.example.com" }),
            credential_required,
        ),
        (
            "API_KEY with a credential provider and an audience",
            json!({
                "AuthType": "API_KEY",
                "CredentialProviderIdentifier": SECRET_ARN,
                "AudienceOverride": "https://audience.example.com",
            }),
            audience_only_with_jwt.clone(),
        ),
        (
            "an audience with no authentication type at all",
            json!({ "AudienceOverride": "https://audience.example.com" }),
            audience_only_with_jwt,
        ),
        (
            "CONNECT_JWT with the reserved host as the audience's own host",
            json!({ "AuthType": "CONNECT_JWT", "AudienceOverride": "https://connect.amazonaws.com/x" }),
            audience_reserved.clone(),
        ),
        (
            "CONNECT_JWT with the reserved host as a subdomain of the audience",
            json!({
                "AuthType": "CONNECT_JWT",
                "AudienceOverride": "https://eu.connect.amazonaws.com",
            }),
            audience_reserved.clone(),
        ),
        (
            "CONNECT_JWT with the reserved host buried inside the audience",
            json!({ "AuthType": "CONNECT_JWT", "AudienceOverride": "aud-connect.amazonaws.com-test" }),
            audience_reserved,
        ),
    ]
}

/// Every `AuthConfig` the model allows: both authentication types with exactly the
/// members their documentation gives them, the audience at its published maximum length,
/// and a setting that names no type at all, which the two type-keyed rules do not reach.
fn legal_auth_configs() -> Vec<(&'static str, Value)> {
    vec![
        (
            "CONNECT_JWT alone, the audience defaulting to the AccessUrl",
            json!({ "AuthType": "CONNECT_JWT" }),
        ),
        (
            "CONNECT_JWT with an audience of its own",
            json!({ "AuthType": "CONNECT_JWT", "AudienceOverride": "https://audience.example.com" }),
        ),
        (
            "CONNECT_JWT with an audience at the published maximum length",
            json!({
                "AuthType": "CONNECT_JWT",
                "AudienceOverride": format!("https://{}", "a".repeat(AUDIENCE_MAX - "https://".len())),
            }),
        ),
        (
            "API_KEY with the credential provider it authenticates with",
            json!({ "AuthType": "API_KEY", "CredentialProviderIdentifier": SECRET_ARN }),
        ),
        (
            // `AuthType` is optional in the model (it is required only for an
            // `A2A_SERVER` application), and the two rules keyed to a type name none
            // when the request names no type.
            "a credential provider with no authentication type",
            json!({ "CredentialProviderIdentifier": OTHER_SECRET_ARN }),
        ),
    ]
}

/// RULE: `AuthType` selects which other members an `AuthConfig` may carry, so a create
/// whose members do not travel together as the model documents is refused as an invalid
/// request and PERSISTS NOTHING — no application is minted and the store does not grow.
#[tokio::test]
async fn a_create_whose_auth_config_breaks_the_model_is_refused_and_persists_nothing() {
    let emulator = Emulator::new();
    for (index, (case, auth_config, expected_message)) in
        illegal_auth_configs().into_iter().enumerate()
    {
        let before = stored_count(&emulator).await;
        let name = format!("illegal-{index}");
        let reply = create(&emulator, application_body(&name, Some(auth_config))).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_type, "InvalidRequestException",
            "case {case:?}: expected the modelled InvalidRequestException, got {:?}",
            reply.error_type
        );
        assert_eq!(
            reply.message(),
            Some(expected_message.clone()),
            "case {case:?}: expected the refusal to name the member and the constraint it \
             broke ({expected_message:?}), got {:?}",
            reply.message()
        );
        assert!(
            reply.field("Id").is_none() && reply.field("Arn").is_none(),
            "case {case:?}: expected no identity to be minted, got {}",
            reply.body
        );
        assert_eq!(
            stored_count(&emulator).await,
            before,
            "case {case:?}: expected the store to hold the {before} applications it held \
             before the refused create"
        );
    }
}

/// RULE: the request is judged before the state it would collide with, so a CREATE that
/// is invalid in itself is refused as an invalid request whatever else is stored — here a
/// POST that both reuses a (`Namespace`, `Name`) pair another application holds and
/// carries a forbidden `AuthConfig`. One row per forbidden combination, since the rule is
/// about the ORDER of the two checks rather than about one of them.
#[tokio::test]
async fn a_create_invalid_in_itself_is_refused_before_the_state_it_collides_with() {
    let emulator = Emulator::new();
    let legal = json!({ "AuthType": "CONNECT_JWT" });
    for (index, (case, auth_config, expected_message)) in
        illegal_auth_configs().into_iter().enumerate()
    {
        // The pair the second create reuses is taken by an application that is already
        // stored, so the create breaks the request rule AND collides with stored state.
        let name = format!("taken-{index}");
        let taken = create(&emulator, application_body(&name, Some(legal.clone()))).await;
        assert_eq!(
            taken.status, 200,
            "case {case:?}: the application holding the name must exist, got {} with {}",
            taken.status, taken.body
        );
        let before = stored_count(&emulator).await;

        let refused = create(&emulator, application_body(&name, Some(auth_config))).await;
        assert_eq!(
            (refused.status, refused.error_type.as_str()),
            (400, "InvalidRequestException"),
            "case {case:?}: expected HTTP 400 InvalidRequestException, got {} / {:?} with \
             body {}",
            refused.status,
            refused.error_type,
            refused.body
        );
        assert_eq!(
            refused.message(),
            Some(expected_message.clone()),
            "case {case:?}: expected the invalid AuthConfig to be reported ({expected_message:?}) \
             rather than the name clash, got {:?}",
            refused.message()
        );
        assert_eq!(
            stored_count(&emulator).await,
            before,
            "case {case:?}: expected the refused create to persist nothing, so the store still \
             holds the {before} applications it held before it"
        );
    }
}

/// RULE: the request is judged before the state it would collide with, so an update
/// that is invalid in itself is refused as an invalid request whatever else is stored —
/// here a PATCH that both renames onto a name another application already holds and
/// carries a forbidden `AuthConfig`.
#[tokio::test]
async fn an_update_invalid_in_itself_is_refused_before_the_state_it_collides_with() {
    let emulator = Emulator::new();
    let legal = json!({ "AuthType": "CONNECT_JWT" });
    let taken = create(&emulator, application_body("taken-name", Some(legal.clone()))).await;
    assert_eq!(
        taken.status, 200,
        "the application holding the name must exist, got {} with {}",
        taken.status, taken.body
    );
    let created = create(&emulator, application_body("renamed", Some(legal))).await;
    let arn = created
        .string("Arn")
        .expect("the create reports the new application's ARN");

    let refused = update(
        &emulator,
        &arn,
        json!({
            "Name": "taken-name",
            "AuthConfig": { "AuthType": "CONNECT_JWT", "CredentialProviderIdentifier": SECRET_ARN },
        }),
    )
    .await;
    assert_eq!(
        (refused.status, refused.error_type.as_str()),
        (400, "InvalidRequestException"),
        "expected the invalid AuthConfig to be reported rather than the name clash, got {} / {:?} \
         with body {}",
        refused.status,
        refused.error_type,
        refused.body
    );
    let read = get(&emulator, &arn).await;
    assert_eq!(
        read.string("Name").as_deref(),
        Some("renamed"),
        "expected the refused update to leave the name alone, got {:?}",
        read.string("Name")
    );
}

/// RULE: the same rule governs the update, so a PATCH carrying a forbidden combination
/// is refused and leaves the stored authentication setting — and the record's clock —
/// exactly as it was.
#[tokio::test]
async fn an_update_whose_auth_config_breaks_the_model_is_refused_and_changes_nothing() {
    let emulator = Emulator::new();
    let stored = json!({ "AuthType": "CONNECT_JWT", "AudienceOverride": "https://kept.example.com" });
    for (index, (case, auth_config, expected_message)) in
        illegal_auth_configs().into_iter().enumerate()
    {
        let name = format!("patched-{index}");
        let created = create(
            &emulator,
            application_body(&name, Some(stored.clone())),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the legal create must succeed, got {} with {}",
            created.status, created.body
        );
        let arn = created
            .string("Arn")
            .expect("the create reports the new application's ARN");
        let before = get(&emulator, &arn).await;

        let refused = update(&emulator, &arn, json!({ "AuthConfig": auth_config })).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400 from the update, got {} with body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type, "InvalidRequestException",
            "case {case:?}: expected the modelled InvalidRequestException, got {:?}",
            refused.error_type
        );
        assert_eq!(
            refused.message(),
            Some(expected_message.clone()),
            "case {case:?}: expected the update's refusal to name the member and the \
             constraint it broke ({expected_message:?}), got {:?}",
            refused.message()
        );

        let after = get(&emulator, &arn).await;
        assert_eq!(
            after.field("AuthConfig"),
            Some(&stored),
            "case {case:?}: expected the stored AuthConfig to be untouched, got {:?}",
            after.field("AuthConfig")
        );
        assert_eq!(
            after.field("LastModifiedTime"),
            before.field("LastModifiedTime"),
            "case {case:?}: expected a refused update to leave the resource's clock alone, \
             got {:?}",
            after.field("LastModifiedTime")
        );
    }
}

/// RULE: only the forbidden combinations are refused — every `AuthConfig` whose members
/// travel together as the model documents is accepted by both write paths and read back
/// whole, so the check declines nothing the service must serve.
#[tokio::test]
async fn an_auth_config_the_model_allows_round_trips_through_both_write_paths() {
    let emulator = Emulator::new();
    for (index, (case, auth_config)) in legal_auth_configs().into_iter().enumerate() {
        let name = format!("legal-{index}");
        let created = create(&emulator, application_body(&name, Some(auth_config.clone()))).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 from the create, got {} with body {}",
            created.status, created.body
        );
        let arn = created
            .string("Arn")
            .expect("the create reports the new application's ARN");
        let read = get(&emulator, &arn).await;
        assert_eq!(
            read.field("AuthConfig"),
            Some(&auth_config),
            "case {case:?}: expected the created AuthConfig to read back whole, got {:?}",
            read.field("AuthConfig")
        );

        // The same value through the other write path: an application created with a
        // different setting is patched onto this one and reports it.
        let target = create(
            &emulator,
            application_body(
                &format!("legal-target-{index}"),
                Some(json!({ "AuthType": "CONNECT_JWT" })),
            ),
        )
        .await;
        assert_eq!(
            target.status, 200,
            "case {case:?}: the application the update patches must exist, got {} with {}",
            target.status, target.body
        );
        let target_arn = target
            .string("Arn")
            .expect("the create reports the new application's ARN");
        let updated = update(
            &emulator,
            &target_arn,
            json!({ "AuthConfig": auth_config.clone() }),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected HTTP 200 from the update, got {} with body {}",
            updated.status, updated.body
        );
        let read_back = get(&emulator, &target_arn).await;
        assert_eq!(
            read_back.field("AuthConfig"),
            Some(&auth_config),
            "case {case:?}: expected the updated AuthConfig to read back whole, got {:?}",
            read_back.field("AuthConfig")
        );
    }
}
