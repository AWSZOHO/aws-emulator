// SPDX-License-Identifier: CC0-1.0

//! Which lookup an operation addressed by the PAIR `UserPoolId` + `ClientId` reports once the
//! POOL has been deleted, driven through the router exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! One rule: the `UserPoolId` is resolved FIRST, so a pool id that names no pool — including
//! one a `DeleteUserPool` took away, whose app clients went with it — is the missing resource
//! the request failed on and is reported as that absent pool, with the pool id the REQUEST
//! carried and no app client id in the sentence, whichever `ClientId` it was paired with and
//! whether that id was once minted in the deleted pool, names a live app client of another
//! pool or names none at all. Only inside a pool this emulator still holds is the app client
//! the resource reported: an id that names an app client of another pool with both ids the
//! request carried, and an id that names no app client at all with the fixed sentence the
//! asking operation words for that case.
//!
//! The rows differ along what the rule generalises over: the OPERATION asking (an app
//! client's read, update and delete, its secret listing and its UI customization), how many
//! app clients the pool held when it was deleted (none, one, three), whether the app client
//! the request names was removed with the pool or by its own `DeleteUserPoolClient` first, and
//! whether the `ClientId` beside the deleted pool was minted in it, names a live app client of
//! a surviving pool or names nothing at all.
//!
//! A pool id no create ever minted is the sibling class in
//! `absent_user_pool_before_the_app_client.rs`; a value the model admits that is no issued
//! pool id at all is `issued_user_pool_id_is_the_pool_a_pair_reports.rs`.
//!
//! The harness is the one `error_wire.rs` builds for this service, reached through the test
//! crate root rather than copied.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::error_wire::{call, error_code, ok, router, REFUSED, UNMINTED_CLIENT};

/// The class a lookup that resolved nothing is refused with
/// (`smithy_query(query="operation",operation="DescribeUserPoolClient")` models
/// `ResourceNotFoundException` for it).
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The sentence an app-client lookup inside a pool that IS stored answers when the `ClientId`
/// names no app client at all: fixed text in full, with neither id interpolated.
const APP_CLIENT_NOT_FOUND: &str = "User pool client does not exist.";

/// A stylesheet the UI-customization write carries, so its request is decided by the
/// identifiers rather than by an absent body member.
const STYLESHEET: &str = ".label { color: #222222; }";

/// Every operation this rule is asked of, each with the members its request carries BESIDE the
/// pair so the pair is what the request is decided by.
fn pair_addressed_operations() -> Vec<(&'static str, Value)> {
    vec![
        ("DescribeUserPoolClient", json!({})),
        ("UpdateUserPoolClient", json!({})),
        ("DeleteUserPoolClient", json!({})),
        ("ListUserPoolClientSecrets", json!({})),
        ("GetUICustomization", json!({})),
        ("SetUICustomization", json!({ "CSS": STYLESHEET })),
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

/// One pool this test deletes, and the app client ids that were minted in it.
struct Deleted {
    /// What the case is, for the assertion messages.
    held: &'static str,
    /// The id the pool answered to while it existed.
    user_pool_id: String,
    /// App client ids the pool held, each paired with how it stopped resolving.
    clients: Vec<(&'static str, String)>,
}

/// Create a pool holding `client_names` app clients, optionally delete the FIRST of them on
/// its own, then delete the pool.
async fn deleted_pool(
    router: &MultiServiceRouter,
    held: &'static str,
    pool_name: &str,
    client_names: &[&str],
    delete_first_client: bool,
) -> Deleted {
    let user_pool_id = pool(router, pool_name).await;
    let mut clients = Vec::new();
    for client_name in client_names {
        clients.push((
            "an app client the deleted pool held",
            client(router, &user_pool_id, client_name).await,
        ));
    }
    if delete_first_client {
        let (named, client_id) = clients
            .first_mut()
            .expect("a pool to delete an app client of");
        *named = "an app client its own delete removed before the pool went";
        ok(
            router,
            "DeleteUserPoolClient",
            &json!({ "UserPoolId": &user_pool_id, "ClientId": client_id }),
        )
        .await;
    }
    ok(
        router,
        "DeleteUserPool",
        &json!({ "UserPoolId": &user_pool_id }),
    )
    .await;
    Deleted {
        held,
        user_pool_id,
        clients,
    }
}

#[tokio::test]
async fn a_deleted_pool_is_reported_as_the_absent_pool_whichever_client_id_it_carries() {
    let router = router();
    // One pool that survives, holding one app client, so a refusal below cannot be the store
    // being empty and the `ClientId` beside a deleted pool can name a live app client of
    // another pool.
    let live_pool = pool(&router, "deleted-pool-rule-live").await;
    let live_client = client(&router, &live_pool, "deleted-pool-rule-live-client").await;

    let deleted = vec![
        deleted_pool(&router, "no app client", "deleted-pool-rule-empty", &[], false).await,
        deleted_pool(
            &router,
            "one app client",
            "deleted-pool-rule-one",
            &["deleted-pool-rule-one-client"],
            false,
        )
        .await,
        deleted_pool(
            &router,
            "three app clients",
            "deleted-pool-rule-three",
            &[
                "deleted-pool-rule-three-a",
                "deleted-pool-rule-three-b",
                "deleted-pool-rule-three-c",
            ],
            false,
        )
        .await,
        deleted_pool(
            &router,
            "one app client its own delete removed first",
            "deleted-pool-rule-client-first",
            &["deleted-pool-rule-client-first-client"],
            true,
        )
        .await,
    ];

    for gone in &deleted {
        // The pool is what the request failed to resolve, so the sentence is the one the
        // absent pool owes and carries the pool id the REQUEST named.
        let expected = format!("User pool {} does not exist.", gone.user_pool_id);
        let mut asked_clients: Vec<(&str, &str)> = vec![
            ("a live app client of the surviving pool", &live_client),
            ("an app client no create minted", UNMINTED_CLIENT),
        ];
        for (named, client_id) in &gone.clients {
            asked_clients.push((named, client_id));
        }
        for (named, asked_client) in asked_clients {
            for (operation, beside) in pair_addressed_operations() {
                let case = format!(
                    "{operation} on the deleted pool {:?} (it held {}) with {named}",
                    gone.user_pool_id, gone.held
                );
                assert_refusal(
                    &router,
                    &case,
                    operation,
                    &body(&gone.user_pool_id, asked_client, &beside),
                    &expected,
                )
                .await;
            }
            // `ClientIdType` is `@sensitive`, and the pool the request named holds no app
            // client to report: no app client id belongs in the sentence.
            assert!(
                !expected.contains(asked_client),
                "case {:?} with {named}: the sentence must name no app client id, got {expected:?}",
                gone.user_pool_id
            );
        }
    }

    // Every one of those was a refusal that stored nothing: the surviving pool's app client
    // still reads back under the name its create stored.
    let read = ok(
        &router,
        "DescribeUserPoolClient",
        &json!({ "UserPoolId": &live_pool, "ClientId": &live_client }),
    )
    .await;
    assert_eq!(
        read["UserPoolClient"]["ClientName"],
        json!("deleted-pool-rule-live-client"),
        "the refused calls must leave the stored app client as it was, got {read}"
    );
}

#[tokio::test]
async fn deleting_the_pool_moves_the_reported_resource_from_the_app_client_to_the_pool() {
    let router = router();
    let user_pool_id = pool(&router, "deleted-pool-rule-subject").await;
    let client_id = client(&router, &user_pool_id, "deleted-pool-rule-subject-client").await;
    let other_pool = pool(&router, "deleted-pool-rule-other").await;
    let elsewhere = client(&router, &other_pool, "deleted-pool-rule-elsewhere").await;

    // While the pool is stored, the app client is the resource a lookup reports: an id that
    // names none at all with the fixed sentence, and one that names an app client of ANOTHER
    // pool with both ids the request carried.
    let in_pool = format!("User pool client {elsewhere} does not exist in user pool {user_pool_id}.");
    for (named, asked_client, expected) in [
        (
            "an app client no create minted",
            UNMINTED_CLIENT,
            APP_CLIENT_NOT_FOUND,
        ),
        (
            "an app client of another pool",
            elsewhere.as_str(),
            in_pool.as_str(),
        ),
    ] {
        assert_refusal(
            &router,
            &format!("DescribeUserPoolClient in the stored pool with {named}"),
            "DescribeUserPoolClient",
            &body(&user_pool_id, asked_client, &json!({})),
            expected,
        )
        .await;
    }

    // Its own app client reads back while the pool stands: the positive control the delete
    // below is measured against.
    let read = ok(
        &router,
        "DescribeUserPoolClient",
        &json!({ "UserPoolId": &user_pool_id, "ClientId": &client_id }),
    )
    .await;
    assert_eq!(
        read["UserPoolClient"]["ClientName"],
        json!("deleted-pool-rule-subject-client"),
        "the stored app client must read back before the pool is deleted, got {read}"
    );

    ok(
        &router,
        "DeleteUserPool",
        &json!({ "UserPoolId": &user_pool_id }),
    )
    .await;

    // The SAME three requests now fail on the pool, which no longer resolves, so all three
    // carry the one sentence the absent pool owes — the app client is never the reported
    // resource of a pool that is gone.
    let absent_pool = format!("User pool {user_pool_id} does not exist.");
    for (named, asked_client) in [
        ("its own former app client", client_id.as_str()),
        ("an app client no create minted", UNMINTED_CLIENT),
        ("an app client of another pool", elsewhere.as_str()),
    ] {
        assert_refusal(
            &router,
            &format!("DescribeUserPoolClient after the pool was deleted with {named}"),
            "DescribeUserPoolClient",
            &body(&user_pool_id, asked_client, &json!({})),
            &absent_pool,
        )
        .await;
    }

    // The three sentences stay distinct: a stored pool is never reported absent, and an app
    // client of another pool is never reported as the pool.
    assert!(
        absent_pool != APP_CLIENT_NOT_FOUND && !in_pool.contains(&absent_pool),
        "the sentences must stay distinct, got {absent_pool:?}, {APP_CLIENT_NOT_FOUND:?} and {in_pool:?}"
    );

    // The pool that was NOT deleted still holds its app client, so the delete took away one
    // pool's app clients and nothing else.
    let other_read = ok(
        &router,
        "DescribeUserPoolClient",
        &json!({ "UserPoolId": &other_pool, "ClientId": &elsewhere }),
    )
    .await;
    assert_eq!(
        other_read["UserPoolClient"]["ClientName"],
        json!("deleted-pool-rule-elsewhere"),
        "the other pool's app client must be untouched, got {other_read}"
    );
}
