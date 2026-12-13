// SPDX-License-Identifier: CC0-1.0

//! Which lookup an operation addressed by the PAIR `UserPoolId` + `ClientId` reports when
//! neither half resolves, driven through the router exactly as an SDK drives it (`POST /`
//! with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! One rule: the `UserPoolId` is resolved FIRST, so a value Amazon Cognito could have
//! ISSUED as a pool id — a Region label, an `_` and a nine-character suffix, inside the form
//! `UserPoolIdType` declares (`^[\w-]+_[0-9a-zA-Z]+$`, length 1..55, from
//! `smithy_query(query="shape",shape="UserPoolIdType")`) — that names no stored pool is the
//! missing resource the request failed on — reported as that absent pool, with the pool id
//! the REQUEST carried, whichever `ClientId` it was paired with and whether that id names a
//! live app client of another pool or none at all. Only inside a pool this emulator DOES
//! hold is the app client the resource reported: an id that names an app client of another
//! pool with both ids the request carried, and an id that names no app client at all with
//! the sentence the asking operation words for that case.
//!
//! The rows differ along what the rule generalises over: the OPERATION asking (an app
//! client's read, update and delete, its three secret operations, the branding create and
//! read and the two UI-customization operations), the FORM of the absent pool id (three
//! Regions, a lower-case suffix, a numeric one, an upper-case one and the shortest Region
//! label the expression admits), and whether the `ClientId` beside it names a live app
//! client of another pool or nothing at all.
//!
//! The boundary — a value the model admits that is NO issued pool id, which names no pool to
//! report at all — is `issued_user_pool_id_is_the_pool_a_pair_reports.rs`, beside
//! `identifier_resolved_rather_than_refused.rs` for a pool id outside the declared form.
//!
//! The harness is the one `error_wire.rs` builds for this service, reached through the test
//! crate root rather than copied.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::error_wire::{call, error_code, ok, router, REFUSED};

/// The class a lookup that resolved nothing is refused with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// A `ClientId` inside `ClientIdType`'s `@length` 1..128 and its `^[\w+]+$`
/// (`smithy_query(query="shape",shape="ClientIdType")`) that no create minted.
const UNMINTED_CLIENT: &str = "1h57kf5cpq17m0eml12EXAMPLE";

/// A `ClientSecretId` inside `ClientSecretIdType`'s `@length` 1..128, which declares no
/// expression (`smithy_query(query="shape",shape="ClientSecretIdType")`), that no create
/// minted.
const UNMINTED_SECRET: &str = "notastoredclientsecretid";

/// A stylesheet the UI-customization write carries, so its request is decided by the
/// identifiers rather than by an absent body member.
const STYLESHEET: &str = ".label { color: #111111; }";

/// `UserPoolId` values of the form Amazon Cognito ISSUES that no create minted: three
/// Regions, a lower-case suffix, a numeric one, an upper-case one and the shortest Region
/// label the expression admits — each carrying the nine-character suffix every issued pool
/// id has.
fn absent_pool_ids() -> Vec<String> {
    vec![
        "us-east-1_absent001".to_string(),
        "eu-west-2_000000000".to_string(),
        "us-west-2_ZZZZZZZZZ".to_string(),
        "a_bcdefghij".to_string(),
        "ap-southeast-4_9aAbB8xYz".to_string(),
    ]
}

/// Every operation addressed by the pair `UserPoolId` + `ClientId`, each with the members
/// its request carries BESIDE the pair so the pair is what the request is decided by.
fn pair_addressed_operations() -> Vec<(&'static str, Value)> {
    vec![
        ("AddUserPoolClientSecret", json!({})),
        ("CreateManagedLoginBranding", json!({})),
        ("DeleteUserPoolClient", json!({})),
        (
            "DeleteUserPoolClientSecret",
            json!({ "ClientSecretId": UNMINTED_SECRET }),
        ),
        ("DescribeManagedLoginBrandingByClient", json!({})),
        ("DescribeUserPoolClient", json!({})),
        ("GetUICustomization", json!({})),
        ("ListUserPoolClientSecrets", json!({})),
        ("SetUICustomization", json!({ "CSS": STYLESHEET })),
        ("UpdateUserPoolClient", json!({})),
    ]
}

/// A request body: the pair, then the members `beside` carries.
fn body(user_pool_id: &str, client_id: &str, beside: &Value) -> Value {
    let mut members = Map::new();
    members.insert("UserPoolId".to_string(), json!(user_pool_id));
    members.insert("ClientId".to_string(), json!(client_id));
    for (name, value) in beside.as_object().expect("the members are an object") {
        members.insert(name.clone(), value.clone());
    }
    Value::Object(members)
}

/// The `message` of an error body, under either casing the protocol admits.
fn message(payload: &Value) -> &str {
    payload
        .get("message")
        .or_else(|| payload.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// Call `operation` and assert the refusal it answered: the status, the body's class and the
/// sentence.
async fn assert_refusal(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
    expected: &str,
) {
    let answered = call(router, operation, request).await;
    assert_eq!(
        (
            answered.status,
            error_code(&answered.payload),
            message(&answered.payload)
        ),
        (REFUSED, NOT_FOUND, expected),
        "case {case:?}: expected HTTP {REFUSED} {NOT_FOUND} {expected:?}, got {} with {}",
        answered.status,
        answered.payload
    );
}

/// A pool named `pool_name`, and its minted id.
async fn pool(router: &MultiServiceRouter, pool_name: &str) -> String {
    let created = ok(router, "CreateUserPool", &json!({ "PoolName": pool_name })).await;
    created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id, got {created}"))
        .to_string()
}

/// An app client of `user_pool_id` named `client_name`, and its minted id.
async fn client(router: &MultiServiceRouter, user_pool_id: &str, client_name: &str) -> String {
    let created = ok(
        router,
        "CreateUserPoolClient",
        &json!({ "UserPoolId": user_pool_id, "ClientName": client_name }),
    )
    .await;
    created["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted client id, got {created}"))
        .to_string()
}

#[tokio::test]
async fn a_pool_no_create_minted_is_reported_as_the_absent_pool_whichever_client_id_it_carries() {
    let router = router();
    // One pool that DOES exist, holding one app client, so a refusal below cannot be the
    // store being empty and the `ClientId` beside the absent pool can name a live app
    // client of another pool.
    let live_pool = pool(&router, "absent-pool-rule-live").await;
    let live_client = client(&router, &live_pool, "absent-pool-rule-client").await;

    for asked_pool in absent_pool_ids() {
        for (named, asked_client) in [
            ("a live app client of another pool", live_client.as_str()),
            ("an app client no create minted", UNMINTED_CLIENT),
        ] {
            // The pool is what the request failed to resolve, so the sentence is the one
            // the absent pool owes and carries the pool id the REQUEST named.
            let expected = format!("User pool {asked_pool} does not exist.");
            for (operation, beside) in pair_addressed_operations() {
                let case = format!("{operation} on the absent pool {asked_pool:?} with {named}");
                assert_refusal(
                    &router,
                    &case,
                    operation,
                    &body(&asked_pool, asked_client, &beside),
                    &expected,
                )
                .await;
            }
        }
    }

    // Every one of those was a refusal that stored nothing: the live app client still reads
    // back under the name its create stored.
    let read = ok(
        &router,
        "DescribeUserPoolClient",
        &json!({ "UserPoolId": &live_pool, "ClientId": &live_client }),
    )
    .await;
    assert_eq!(
        read["UserPoolClient"]["ClientName"],
        json!("absent-pool-rule-client"),
        "the refused calls must leave the stored app client as it was, got {read}"
    );
}

#[tokio::test]
async fn inside_a_stored_pool_the_app_client_is_the_resource_reported() {
    let router = router();
    let user_pool_id = pool(&router, "stored-pool-rule-pool").await;
    let other_pool = pool(&router, "stored-pool-rule-other-pool").await;
    let elsewhere = client(&router, &other_pool, "stored-pool-rule-elsewhere").await;

    // The pool resolves, so the app client is the resource that did not: an id that names
    // one of ANOTHER pool is reported with both ids the request carried.
    let expected = format!("User pool client {elsewhere} does not exist in user pool {user_pool_id}.");
    for (operation, beside) in pair_addressed_operations() {
        let case = format!("{operation} on an app client of another pool");
        assert_refusal(
            &router,
            &case,
            operation,
            &body(&user_pool_id, &elsewhere, &beside),
            &expected,
        )
        .await;
    }

    // Neither sentence can be read as the other: a stored pool is never reported absent,
    // and the app client of another pool is never reported as the pool.
    assert!(
        !expected.contains(&format!("User pool {user_pool_id} does not exist.")),
        "the two sentences must stay distinct, got {expected:?}"
    );

    // The app client the refused calls named is still where its create left it, in the pool
    // that holds it.
    let read = ok(
        &router,
        "DescribeUserPoolClient",
        &json!({ "UserPoolId": &other_pool, "ClientId": &elsewhere }),
    )
    .await;
    assert_eq!(
        read["UserPoolClient"]["ClientName"],
        json!("stored-pool-rule-elsewhere"),
        "the refused calls must leave the stored app client as it was, got {read}"
    );
}
