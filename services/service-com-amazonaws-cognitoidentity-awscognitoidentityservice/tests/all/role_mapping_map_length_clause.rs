// SPDX-License-Identifier: CC0-1.0

//! What the constraint clause refusing an over-long `RoleMappings` map STATES: the map the
//! request carried.
//!
//! RULE: a clause refusing a map member for the `@length` its shape declares names the value
//! that was rejected, and the value of a map member is the map — its entries as
//! `<key>=<value>`, comma separated, in braces — whatever KIND of value its entries carry. A
//! map whose values are modelled STRUCTURES is no exception: the keys are the caller's own,
//! and each stands against the form the validation layer in front of the service prints such
//! a value in, which is that value's class and the identity of the object holding it and
//! carries nothing of the mapping's own content. So the clause states which entries were
//! refused, and never the framework's `<n> entries` summary, which no caller sent.
//!
//! The rows span what the rule generalises over: how far over the modelled maximum the map
//! is (one entry, several), the FORM of the keys (an Amazon Cognito user pool named with the
//! app client the role-mapping spelling appends, a public provider's host, the two mixed),
//! and whether the pool is configured with the providers the keys name at all — the bound is
//! the MODEL's, so it is decided ahead of every rule a handler of this service applies.
//!
//! The suite also pins the two side conditions of such a refusal: it is HTTP 400
//! `ValidationException`, the protocol's own refusal rather than one of this operation's
//! modelled errors, and it stores nothing — a pool already carrying the greatest number of
//! mappings the model admits still reports exactly those through `GetIdentityPoolRoles`.
//!
//! The harness is `identity_pool_flow`'s: one shared engine behind the same
//! `MultiServiceRouter` the production router builds.

use serde_json::{json, Map, Value};
use service_common::submitted_collections::hashed_entry_order;

use crate::identity_pool_flow::{error_code, Emulator};
use crate::identity_pool_roles::role_arn;

/// The error code the constraint layer ahead of every handler refuses with — the protocol's
/// own, which no operation of this service declares.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The modelled maximum of `SetIdentityPoolRoles$RoleMappings`
/// (`smithy_query(query="shape",shape="RoleMappingMap")`: `length 0..10`).
const ROLE_MAPPINGS_MAX: usize = 10;

/// The shape one `RoleMappings` value is
/// (`smithy_query(query="shape",shape="RoleMappingMap")`: value `RoleMapping`), printed
/// inside the clause as the class of that shape under the package the validation layer in
/// front of this service holds such a value in.
const PRINTED_VALUE_CLASS: &str = "com.amazonaws.cognito.identity.model.RoleMapping";

/// The Amazon Cognito user pool the fixture pool is fronted by, named the way
/// `SetIdentityPoolRolesInput$RoleMappings` documents one
/// (`cognito-idp.<region>.amazonaws.com/<UserPoolId>`).
const USER_POOL_PROVIDER: &str = "cognito-idp.us-east-1.amazonaws.com/us-east-1_mapclause1";

/// A public login provider the fixture pool declares, identified by its name alone.
const PUBLIC_PROVIDER: &str = "graph.facebook.com";

/// The role-mapping key of the fixture user pool's app client `index`: the provider name with
/// the app client the role-mapping spelling appends to it.
fn user_pool_key(index: usize) -> String {
    format!("{USER_POOL_PROVIDER}:mapclauseclient{index:02}")
}

/// A complete `Token` mapping: the type that reads the token's own role claims, with the
/// `AmbiguousRoleResolution` the model requires for it — so a refused row is refused for the
/// map's LENGTH and never for what one of its mappings is missing.
fn mapping() -> Value {
    json!({"Type": "Token", "AmbiguousRoleResolution": "AuthenticatedRole"})
}

/// The `RoleMappings` map keyed by `keys`, every entry carrying the same complete mapping.
fn role_mappings(keys: &[String]) -> Value {
    Value::Object(
        keys.iter()
            .map(|key| (key.clone(), mapping()))
            .collect::<Map<String, Value>>(),
    )
}

/// The `Roles` map every call below carries: one role of this account, so nothing in a row
/// is refused for its roles.
fn roles() -> Value {
    json!({"authenticated": role_arn("Cognito_mapClauseAuth_Role")})
}

/// The message an error response carries.
fn message(case: &str, body: &Value) -> String {
    body["message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: an error response carries a message: {body}"))
        .to_string()
}

/// A pool fronted by the fixture user pool with `clients` app clients, plus the public
/// provider — so every key the rows below send names a provider the pool is configured with.
async fn pool(emulator: &Emulator, name: &str, clients: usize) -> String {
    let providers: Vec<Value> = (0..clients)
        .map(|index| {
            json!({
                "ProviderName": USER_POOL_PROVIDER,
                "ClientId": format!("mapclauseclient{index:02}"),
            })
        })
        .collect();
    emulator
        .ok(
            "CreateIdentityPool",
            &json!({
                "IdentityPoolName": name,
                "AllowUnauthenticatedIdentities": false,
                "SupportedLoginProviders": {PUBLIC_PROVIDER: "declared-app-id"},
                "CognitoIdentityProviders": providers,
            }),
        )
        .await["IdentityPoolId"]
        .as_str()
        .expect("CreateIdentityPool answers an IdentityPoolId")
        .to_string()
}

/// The keys `GetIdentityPoolRoles` reports `pool_id`'s `RoleMappings` under, sorted.
async fn stored_keys(emulator: &Emulator, pool_id: &str) -> Vec<String> {
    let read = emulator
        .ok("GetIdentityPoolRoles", &json!({"IdentityPoolId": pool_id}))
        .await;
    let mut keys: Vec<String> = read["RoleMappings"]
        .as_object()
        .map(|mappings| mappings.keys().cloned().collect())
        .unwrap_or_default();
    keys.sort();
    keys
}

/// The entries the clause in `message` quotes, as `(key, printed value)` pairs in the order
/// it states them — read out of the one `Value '<…>'` slot the envelope carries.
fn quoted_entries(case: &str, message: &str) -> Vec<(String, String)> {
    let opening = "1 validation error detected: Value '{";
    let closing = format!(
        "}}' at 'roleMappings' failed to satisfy constraint: Member must have length less than \
         or equal to {ROLE_MAPPINGS_MAX}"
    );
    let inner = message
        .strip_prefix(opening)
        .and_then(|rest| rest.strip_suffix(&closing))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the envelope {opening}<entries>{closing}, got \
                 {message:?}"
            )
        });
    inner
        .split(", ")
        .map(|entry| {
            let (key, printed) = entry.split_once('=').unwrap_or_else(|| {
                panic!("case {case:?}: expected an entry of the form key=value, got {entry:?}")
            });
            (key.to_string(), printed.to_string())
        })
        .collect()
}

/// RULE: a `RoleMappings` map past its modelled maximum is refused with the clause quoting
/// that map — one entry per key the request sent, each against the printed value — and the
/// refused call stores nothing.
#[tokio::test]
async fn a_role_mappings_length_refusal_quotes_the_map_the_request_sent() {
    let emulator = Emulator::new();
    // One app client per key any row below sends, so a key never fails for naming a provider
    // the pool does not carry.
    let pool_id = pool(&emulator, "map-clause-quoting", ROLE_MAPPINGS_MAX + 5).await;

    // The greatest number of mappings the model admits IS storable, so the refusals below are
    // about the entry past that maximum and not about the mappings themselves.
    let stored: Vec<String> = (0..ROLE_MAPPINGS_MAX).map(user_pool_key).collect();
    let accepted = emulator
        .ok(
            "SetIdentityPoolRoles",
            &json!({
                "IdentityPoolId": &pool_id,
                "Roles": roles(),
                "RoleMappings": role_mappings(&stored),
            }),
        )
        .await;
    assert_eq!(
        accepted,
        json!({}),
        "the maximum the model admits must be stored, got {accepted}"
    );
    let mut expected_stored = stored.clone();
    expected_stored.sort();
    assert_eq!(
        stored_keys(&emulator, &pool_id).await,
        expected_stored,
        "the ten stored mappings must be reported back"
    );

    // (case, the keys the request sends)
    let one_over: Vec<String> = (0..=ROLE_MAPPINGS_MAX).map(user_pool_key).collect();
    let far_over: Vec<String> = (0..ROLE_MAPPINGS_MAX + 5).map(user_pool_key).collect();
    let mixed: Vec<String> = (0..ROLE_MAPPINGS_MAX)
        .map(user_pool_key)
        .chain(std::iter::once(PUBLIC_PROVIDER.to_string()))
        .collect();
    let undeclared: Vec<String> = (0..=ROLE_MAPPINGS_MAX)
        .map(|index| format!("provider-{index}.example.com"))
        .collect();
    let rows: Vec<(&str, &Vec<String>)> = vec![
        ("one entry past the modelled maximum", &one_over),
        ("five entries past it", &far_over),
        ("a map mixing a user pool key with a host", &mixed),
        ("keys naming providers the pool does not carry", &undeclared),
    ];

    for (case, keys) in rows {
        assert!(
            keys.len() > ROLE_MAPPINGS_MAX,
            "case {case:?}: this row needs a map past the modelled maximum, got {}",
            keys.len()
        );
        let (status, body) = emulator
            .call(
                "SetIdentityPoolRoles",
                &json!({
                    "IdentityPoolId": &pool_id,
                    "Roles": roles(),
                    "RoleMappings": role_mappings(keys),
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {body}"
        );
        let stated = message(case, &body);
        let entries = quoted_entries(case, &stated);

        // Every key the request sent is quoted, exactly once, in the order this service
        // states a map's entries in.
        let held: Vec<(&str, &str)> = keys.iter().map(|key| (key.as_str(), "")).collect();
        let order: Vec<&str> = hashed_entry_order(&held)
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        let quoted: Vec<&str> = entries.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(
            quoted, order,
            "case {case:?}: expected every submitted key once, in the order this service \
             states them, got {stated:?}"
        );

        // Each value is the printed class of the shape a `RoleMappings` value is, against an
        // object identity — and carries nothing of the mapping the request sent.
        for (key, printed) in &entries {
            let identity = printed.strip_prefix(&format!("{PRINTED_VALUE_CLASS}@"));
            assert!(
                identity.is_some_and(|identity| {
                    !identity.is_empty() && identity.chars().all(|held| held.is_ascii_hexdigit())
                }),
                "case {case:?}: entry {key:?} expected {PRINTED_VALUE_CLASS}@<identity>, got \
                 {printed:?}"
            );
            assert!(
                !printed.contains("Token") && !printed.contains("AuthenticatedRole"),
                "case {case:?}: entry {key:?} must carry nothing of the mapping, got {printed:?}"
            );
        }

        // The refused call stored nothing: the ten mappings the pool already carried stand.
        assert_eq!(
            stored_keys(&emulator, &pool_id).await,
            expected_stored,
            "case {case:?}: a refused update must leave the stored mappings untouched"
        );
    }
}
