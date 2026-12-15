// SPDX-License-Identifier: CC0-1.0

//! WHICH of the two resources an operation addressed by the PAIR `UserPoolId` + `ClientId`
//! reports when the pool half resolves nothing, driven through the router exactly as an SDK
//! drives it (`POST /` with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! One rule: such an operation reports the absent POOL — `User pool <UserPoolId> does not
//! exist.` — only for a `UserPoolId` Amazon Cognito could have ISSUED, which is a Region
//! label, an `_` and a suffix of [`ISSUED_SUFFIX_LENGTH`] characters, the form of every id
//! `CreateUserPool` answers with. `UserPoolIdType`'s own expression is far wider
//! (`^[\w-]+_[0-9a-zA-Z]+$`, `@length` 1..55, from
//! `smithy_query(query="shape",shape="UserPoolIdType")`), so a request can carry a legal
//! `UserPoolId` that is no pool id at all: that value names no pool to report, and the
//! lookup the request failed is then the APP CLIENT's, asked for in a pool that is not one
//! holding it — `User pool client <ClientId> does not exist in user pool <UserPoolId>.`
//!
//! The rows differ along what the rule generalises over: the LENGTH of the suffix (one
//! character, one short of an issued id's, an issued id's own, one past it, and far past it
//! up to the declared 55-character maximum), its CHARACTER CLASS (lower-case, upper-case,
//! digits, mixed), the Region label ahead of it (several Regions, the shortest label the
//! expression admits, and one carrying underscores of its own), the `ClientId` beside it (a
//! live app client of another pool, and one no create minted), and the OPERATION asking —
//! every operation this API addresses by that pair. The id of the recorded case is one row
//! of the suffix-length column.
//!
//! Each refusal is a refusal that stored nothing, which the read at the end proves, and no
//! sentence can be read as the other, which the last assertion of each table proves. A pool
//! this emulator MINTED and then deleted is a row of its own: its id is of the issued form,
//! so what the pair reports after the delete is the pool that is gone.
//!
//! Siblings: `absent_user_pool_before_the_app_client.rs` drives the issued-form half over
//! the same operations, and `identifier_resolved_rather_than_refused.rs` the values outside
//! the declared form, which are refused by the same reading.
//!
//! The harness is the one `error_wire.rs` builds for this service, reached through the test
//! crate root rather than copied.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::error_wire::{call, error_code, ok, router, REFUSED};

/// The class a lookup that resolved nothing is refused with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// How many characters follow the `_` in a `UserPoolId` Amazon Cognito ISSUES — the length
/// of the suffix of every id `CreateUserPool` hands out (`us-west-2_EXAMPLE12`), which
/// `a_minted_pool_id_carries_the_issued_form` reads off a minted id rather than trusting
/// this constant.
const ISSUED_SUFFIX_LENGTH: usize = 9;

/// The declared maximum length of a `UserPoolId`
/// (`smithy_query(query="shape",shape="UserPoolIdType")`, `@length` 1..55).
const MAX_USER_POOL_ID_LENGTH: usize = 55;

/// A `ClientId` inside `ClientIdType`'s `@length` 1..128 and its `^[\w+]+$`
/// (`smithy_query(query="shape",shape="ClientIdType")`) that no create minted.
const UNMINTED_CLIENT: &str = "1h57kf5cpq17m0eml12EXAMPLE";

/// A `ClientSecretId` inside `ClientSecretIdType`'s `@length` 1..128 that no create minted.
const UNMINTED_SECRET: &str = "notastoredclientsecretid";

/// A stylesheet the UI-customization write carries, so its request is decided by the
/// identifiers rather than by an absent body member.
const STYLESHEET: &str = ".label { color: #111111; }";

/// One `UserPoolId` a row asks for: what makes it the value it is, and whether it is one
/// Amazon Cognito could have ISSUED.
struct PoolId {
    /// What this row varies, for the case label.
    way: &'static str,
    /// The value the request carries.
    value: String,
    /// Whether the value is of the issued form, which decides which resource is reported.
    issued: bool,
}

/// `UserPoolId` values inside the form `UserPoolIdType` declares that no create minted,
/// spanning the suffix lengths around an issued id's, the character classes a suffix may be
/// written in, and the Region labels the expression admits.
fn pool_ids() -> Vec<PoolId> {
    let issued = |way: &'static str, value: &str| PoolId {
        way,
        value: value.to_string(),
        issued: true,
    };
    let not_issued = |way: &'static str, value: String| PoolId {
        way,
        value,
        issued: false,
    };
    // `us-west-2_` is ten characters, so the rest reaches the declared maximum.
    let longest = format!(
        "us-west-2_{}",
        "a".repeat(MAX_USER_POOL_ID_LENGTH - "us-west-2_".len())
    );
    vec![
        issued("an issued id, mixed-case suffix", "us-west-2_a1B2c3D4e"),
        issued("an issued id, all digits", "eu-central-1_000000000"),
        issued("an issued id, upper-case suffix", "ap-southeast-4_ZZZZZZZZZ"),
        issued("an issued id, the shortest Region label", "a_bcdefghij"),
        not_issued(
            "a one-character suffix",
            "us-west-2_x".to_string(),
        ),
        not_issued(
            "a suffix one character short of an issued id's",
            format!("us-west-2_{}", "a".repeat(ISSUED_SUFFIX_LENGTH - 1)),
        ),
        not_issued(
            "a suffix one character past an issued id's",
            format!("us-west-2_{}", "a".repeat(ISSUED_SUFFIX_LENGTH + 1)),
        ),
        not_issued(
            "a suffix two characters past an issued id's",
            "us-west-2_NOTAPOOLID".to_string(),
        ),
        not_issued("an underscored Region label", "my_own_pool_Abc123".to_string()),
        not_issued("an id at the declared maximum length", longest),
    ]
}

/// Every operation this API addresses by the pair `UserPoolId` + `ClientId`, each with the
/// members its request carries BESIDE the pair so the pair is what the request is decided
/// by.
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
async fn a_minted_pool_id_carries_the_issued_form() {
    let router = router();
    // The form is read off what the service HANDS OUT rather than asserted from the
    // constant alone, so the rule below cannot drift from the ids a create answers with.
    for pool_name in ["issued-form-one", "issued-form-two", "issued-form-three"] {
        let minted = pool(&router, pool_name).await;
        let (region, suffix) = minted
            .rsplit_once('_')
            .unwrap_or_else(|| panic!("case {pool_name:?}: a minted id carries a `_`, got {minted}"));
        assert_eq!(
            suffix.len(),
            ISSUED_SUFFIX_LENGTH,
            "case {pool_name:?}: a minted id's suffix is {ISSUED_SUFFIX_LENGTH} characters, \
             got {suffix:?} of {minted:?}"
        );
        assert!(
            !region.is_empty() && suffix.bytes().all(|b| b.is_ascii_alphanumeric()),
            "case {pool_name:?}: a minted id is a Region label and an alphanumeric suffix, \
             got {minted:?}"
        );
    }
}

#[tokio::test]
async fn only_a_pool_id_cognito_could_have_issued_is_reported_as_the_absent_pool() {
    let router = router();
    // One pool that DOES exist, holding one app client, so a refusal below cannot be the
    // store being empty and the `ClientId` beside the absent pool can name a live app
    // client of another pool.
    let live_pool = pool(&router, "issued-pool-rule-live").await;
    let live_client = client(&router, &live_pool, "issued-pool-rule-client").await;
    // A pool's UI customization is the branding of the pages its hosted domain
    // serves, so the live pool holds a domain before the read below
    // (`ui_customization.rs` is the rule itself).
    ok(
        &router,
        "CreateUserPoolDomain",
        &json!({ "UserPoolId": &live_pool, "Domain": "issued-pool-rule-live" }),
    )
    .await;

    for asked_pool in pool_ids() {
        for (named, asked_client) in [
            ("a live app client of another pool", live_client.as_str()),
            ("an app client no create minted", UNMINTED_CLIENT),
        ] {
            // An id Amazon Cognito could have issued names a pool that is simply absent; an
            // id it could never have issued names no pool at all, so the app client asked
            // for in it is what the request failed to resolve.
            let expected = if asked_pool.issued {
                format!("User pool {} does not exist.", asked_pool.value)
            } else {
                format!(
                    "User pool client {asked_client} does not exist in user pool {}.",
                    asked_pool.value
                )
            };
            for (operation, beside) in pair_addressed_operations() {
                let case = format!(
                    "{operation} on {} ({}) with {named}",
                    asked_pool.value, asked_pool.way
                );
                assert_refusal(
                    &router,
                    &case,
                    operation,
                    &body(&asked_pool.value, asked_client, &beside),
                    &expected,
                )
                .await;
            }
            // Neither sentence can be read as the other: the one naming the app client
            // never states the pool as absent.
            assert_eq!(
                expected.contains(&format!("User pool {} does not exist.", asked_pool.value)),
                asked_pool.issued,
                "case {:?}: the two sentences must stay distinct, got {expected:?}",
                asked_pool.value
            );
        }
    }

    // Every one of those was a refusal that stored nothing: the live app client still reads
    // back under the name its create stored, with no UI customization of its own.
    let read = ok(
        &router,
        "DescribeUserPoolClient",
        &json!({ "UserPoolId": &live_pool, "ClientId": &live_client }),
    )
    .await;
    assert_eq!(
        read["UserPoolClient"]["ClientName"],
        json!("issued-pool-rule-client"),
        "the refused calls must leave the stored app client as it was, got {read}"
    );
    let customization = ok(
        &router,
        "GetUICustomization",
        &json!({ "UserPoolId": &live_pool, "ClientId": &live_client }),
    )
    .await;
    assert_eq!(
        customization["UICustomization"]["CSS"],
        Value::Null,
        "the refused calls must customize nothing, got {customization}"
    );
}

#[tokio::test]
async fn a_pool_this_emulator_minted_and_then_deleted_is_reported_as_the_absent_pool() {
    let router = router();
    let user_pool_id = pool(&router, "issued-pool-rule-deleted").await;
    let client_id = client(&router, &user_pool_id, "issued-pool-rule-deleted-client").await;

    ok(
        &router,
        "DeleteUserPool",
        &json!({ "UserPoolId": &user_pool_id }),
    )
    .await;

    // The id a create handed out IS of the issued form, so once the pool is gone every
    // operation addressed by the pair reports the pool that no longer exists rather than
    // the app client that went with it.
    let expected = format!("User pool {user_pool_id} does not exist.");
    for (operation, beside) in pair_addressed_operations() {
        let case = format!("{operation} after the pool it names was deleted");
        assert_refusal(
            &router,
            &case,
            operation,
            &body(&user_pool_id, &client_id, &beside),
            &expected,
        )
        .await;
    }
}

#[tokio::test]
async fn a_pool_id_that_is_no_issued_id_still_resolves_the_app_client_of_a_stored_pool() {
    let router = router();
    let live_pool = pool(&router, "issued-pool-rule-stored").await;
    let live_client = client(&router, &live_pool, "issued-pool-rule-stored-client").await;

    // The reading of the pool id decides only which resource an UNRESOLVED pool half
    // reports: a pool this emulator HOLDS is resolved whatever its id looks like, which is
    // the id its own create handed out.
    let read = ok(
        &router,
        "DescribeUserPoolClient",
        &json!({ "UserPoolId": &live_pool, "ClientId": &live_client }),
    )
    .await;
    assert_eq!(
        read["UserPoolClient"]["ClientId"],
        json!(live_client),
        "the stored pair must resolve, got {read}"
    );

    // Inside that stored pool an app client no create minted is the resource reported, with
    // the sentence the asking operation words for an id that names no app client at all.
    assert_refusal(
        &router,
        "DescribeUserPoolClient inside a stored pool",
        "DescribeUserPoolClient",
        &body(&live_pool, UNMINTED_CLIENT, &json!({})),
        "User pool client does not exist.",
    )
    .await;
}
