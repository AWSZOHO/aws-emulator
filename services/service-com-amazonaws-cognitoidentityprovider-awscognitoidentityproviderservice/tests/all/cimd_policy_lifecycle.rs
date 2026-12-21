// SPDX-License-Identifier: CC0-1.0

//! The Client ID Metadata Document (CIMD) policies of a user pool, over the wire, driven
//! exactly as an SDK drives them (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rules these rows assert, one level above the recorded cases (a policy naming another
//! pool's app client, several simultaneous creates, and a pool's discovery document):
//!
//! > A CIMD policy is a resource of the user pool the request names, associated with an app
//! > client OF THAT POOL: a create stores it under a minted `CIMDPolicyId` and every later
//! > read renders the STORED record, a write that names a `ClientId` the pool does not hold
//! > (one minted in another pool, or one minted nowhere) stores nothing and is refused as the
//! > missing resource it is, and a pool's OpenID Connect discovery document advertises
//! > support for client ID metadata documents exactly while the pool holds at least one
//! > policy — the patterns such a document URL is matched against.
//!
//! The rows span what the rules generalise over: the number of URL patterns a policy carries
//! (both published bounds of `URLPatternListType`, 1..5), whether it configures a cache
//! duration and where in `CacheDurationType`'s published range (86400..31556952) that value
//! sits, the characters and length of its `PolicyName`, how many policies the pool and the
//! app client already hold, and which half of an unresolved app-client lookup failed.

use std::collections::BTreeSet;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// A request's SigV4 credential scope is what routes it to this service. The signature is
/// never checked here: the suite turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// The endpoint every request of this suite addresses.
const AUTHORITY: &str = "cognito-idp.us-east-1.amazonaws.com";

/// Where a provider publishes its OpenID Connect discovery document under its issuer
/// (RFC 8414 §3), which for a user pool is the pool's own base on this emulator.
const OPENID_CONFIGURATION: &str = "/.well-known/openid-configuration";

/// The metadata parameter a provider advertises support for client ID metadata documents
/// under, which a client that would present an HTTPS URL as its client id reads first.
const CIMD_SUPPORTED: &str = "client_id_metadata_document_supported";

/// A value `CIMDPolicyIdType` admits (`^[a-z0-9]+$`, length 1..64, from
/// `smithy_query(query="shape",shape="CIMDPolicyIdType")`) that no create in this suite ever
/// mints.
const UNMINTED_POLICY_ID: &str = "00000000000000000000000000000000";

/// The sentence every CIMD policy lookup that resolves nothing answers.
const POLICY_NOT_FOUND: &str = "CIMDPolicy does not exist.";

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(engine));
    router.set_request_authentication(false);
    router
}

/// Call `operation` with `body` and return its status and JSON response body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", AUTHORITY)
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", AUTHORIZATION)
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, payload)
}

/// Call `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// The `__type` of an error body, which is the wire error code.
fn error_code(payload: &Value) -> &str {
    payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
}

/// The `message` of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// Create a pool and return its minted `UserPoolId`.
async fn pool(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok(router, "CreateUserPool", &json!({ "PoolName": name })).await;
    created["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string()
}

/// Create an app client in `user_pool_id` and return its minted `ClientId`.
async fn client(router: &MultiServiceRouter, user_pool_id: &str, name: &str) -> String {
    let created = ok(
        router,
        "CreateUserPoolClient",
        &json!({ "UserPoolId": user_pool_id, "ClientName": name }),
    )
    .await;
    created["UserPoolClient"]["ClientId"]
        .as_str()
        .expect("a minted client id")
        .to_string()
}

/// The request body a create of one policy carries.
fn create_body(
    user_pool_id: &str,
    client_id: &str,
    policy_name: &str,
    patterns: &[&str],
    cache_duration: Option<i64>,
) -> Value {
    let mut body = serde_json::Map::new();
    body.insert("UserPoolId".to_string(), json!(user_pool_id));
    body.insert("ClientId".to_string(), json!(client_id));
    body.insert("PolicyName".to_string(), json!(policy_name));
    body.insert("URLPatterns".to_string(), json!(patterns));
    if let Some(seconds) = cache_duration {
        body.insert("CacheDuration".to_string(), json!(seconds));
    }
    Value::Object(body)
}

/// Create one policy and return the `CIMDPolicy` the create answered.
async fn create_policy(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    client_id: &str,
    policy_name: &str,
    patterns: &[&str],
    cache_duration: Option<i64>,
) -> Value {
    ok(
        router,
        "CreateCIMDPolicy",
        &create_body(
            user_pool_id,
            client_id,
            policy_name,
            patterns,
            cache_duration,
        ),
    )
    .await["CIMDPolicy"]
        .clone()
}

/// The `CIMDPolicyId`s the pool's listing reports, gathered over every page.
async fn listed_ids(router: &MultiServiceRouter, user_pool_id: &str) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut body = serde_json::Map::new();
        body.insert("UserPoolId".to_string(), json!(user_pool_id));
        if let Some(token) = &next_token {
            body.insert("NextToken".to_string(), json!(token));
        }
        let payload = ok(router, "ListCIMDPolicies", &Value::Object(body)).await;
        for entry in payload["CIMDPolicies"]
            .as_array()
            .expect("CIMDPolicies is a list")
        {
            ids.insert(
                entry["CIMDPolicyId"]
                    .as_str()
                    .expect("an entry names its policy")
                    .to_string(),
            );
        }
        next_token = payload
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if next_token.is_none() {
            return ids;
        }
    }
}

/// The summary the pool's listing reports for `cimd_policy_id`.
async fn listed_summary(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    cimd_policy_id: &str,
) -> Value {
    let payload = ok(
        router,
        "ListCIMDPolicies",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    payload["CIMDPolicies"]
        .as_array()
        .expect("CIMDPolicies is a list")
        .iter()
        .find(|entry| entry["CIMDPolicyId"] == json!(cimd_policy_id))
        .cloned()
        .unwrap_or_else(|| panic!("the listing must report {cimd_policy_id}, got {payload}"))
}

/// The discovery document `user_pool_id` publishes on this emulator, fetched anonymously as
/// a relying party fetches it.
async fn discovery_document(router: &MultiServiceRouter, user_pool_id: &str) -> Value {
    let response = router
        .dispatch(
            http::Request::builder()
                .method("GET")
                .uri(format!("/{user_pool_id}{OPENID_CONFIGURATION}"))
                .header("host", AUTHORITY)
                .body(Bytes::new())
                .expect("the request is well formed"),
        )
        .await;
    let status = response.status().as_u16();
    assert_eq!(
        status,
        200,
        "the discovery document of {user_pool_id} must be served, got {status} with {:?}",
        String::from_utf8_lossy(response.body())
    );
    serde_json::from_slice(response.body()).expect("the discovery document is JSON")
}

/// One row of the create table.
struct CreateCase {
    case: &'static str,
    policy_name: &'static str,
    patterns: &'static [&'static str],
    /// The `CacheDuration` the create carries, or `None` for a create that carries none.
    cache_duration: Option<i64>,
    /// How many further policies the SAME app client already holds when this row's policy is
    /// created.
    held_before: usize,
}

/// The rows differ along what the rule generalises over: the size of the pattern list at each
/// published bound, whether and where a cache duration sits in its published range, the
/// characters and length of the policy name, and how many policies the app client already
/// holds.
const CREATE_CASES: &[CreateCase] = &[
    CreateCase {
        case: "one pattern and no cache duration, the first policy of its app client",
        policy_name: "storefront",
        patterns: &["https://app.example.com/client-metadata.json"],
        cache_duration: None,
        held_before: 0,
    },
    CreateCase {
        case: "a wildcard pattern with the published minimum cache duration",
        policy_name: "partners-2026",
        patterns: &["https://*.partners.example.com/*"],
        cache_duration: Some(86_400),
        held_before: 1,
    },
    CreateCase {
        case: "the published maximum of five patterns and a cache duration in between",
        policy_name: "Zahlungs-Dienst.v2",
        patterns: &[
            "https://one.example.com/cimd.json",
            "https://two.example.com/cimd.json",
            "https://three.example.com/cimd.json",
            "https://four.example.com/cimd.json",
            "https://five.example.com/*",
        ],
        cache_duration: Some(604_800),
        held_before: 2,
    },
    CreateCase {
        case: "a 32-character name, the published maximum, with the maximum cache duration",
        policy_name: "abcdefghijklmnopqrstuvwxyz012345",
        patterns: &[
            "https://edge.example.com/a/metadata",
            "https://edge.example.com/b/metadata",
        ],
        cache_duration: Some(31_556_952),
        held_before: 0,
    },
];

#[tokio::test]
async fn a_created_policy_is_stored_and_every_reader_renders_it() {
    let router = router();
    let user_pool_id = pool(&router, "cimd-create-pool").await;
    let mut all_ids = BTreeSet::new();

    for (index, case) in CREATE_CASES.iter().enumerate() {
        let label = case.case;
        let client_id = client(&router, &user_pool_id, &format!("cimd-client-{index}")).await;

        // The policies this row's app client already holds, so the row's own create is not
        // always the first of its client or of the pool.
        for held in 0..case.held_before {
            let policy = create_policy(
                &router,
                &user_pool_id,
                &client_id,
                &format!("held-{index}-{held}"),
                &["https://held.example.com/cimd.json"],
                None,
            )
            .await;
            all_ids.insert(
                policy["CIMDPolicyId"]
                    .as_str()
                    .expect("a minted policy id")
                    .to_string(),
            );
        }

        let created = create_policy(
            &router,
            &user_pool_id,
            &client_id,
            case.policy_name,
            case.patterns,
            case.cache_duration,
        )
        .await;
        let cimd_policy_id = created["CIMDPolicyId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {label:?}: a create answers a minted id, got {created}"))
            .to_string();
        all_ids.insert(cimd_policy_id.clone());

        // A minted id is one `CIMDPolicyIdType` admits: lowercase letters and digits, 1..64
        // of them (`smithy_query(query="shape",shape="CIMDPolicyIdType")`).
        assert!(
            !cimd_policy_id.is_empty()
                && cimd_policy_id.len() <= 64
                && cimd_policy_id
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()),
            "case {label:?}: the minted id must satisfy ^[a-z0-9]+$ and length 1..64, got \
             {cimd_policy_id:?}"
        );

        // The create answers the policy it stored, member for member.
        assert_eq!(
            created["UserPoolId"],
            json!(user_pool_id),
            "case {label:?}: the policy names the pool it was created in, got {created}"
        );
        assert_eq!(
            created["ClientId"],
            json!(client_id),
            "case {label:?}: the policy names the app client it is associated with, got {created}"
        );
        assert_eq!(
            created["PolicyName"],
            json!(case.policy_name),
            "case {label:?}: the policy keeps the name it was created with, got {created}"
        );
        assert_eq!(
            created["URLPatterns"],
            json!(case.patterns),
            "case {label:?}: the policy keeps the patterns it was created with, got {created}"
        );
        assert_eq!(
            created.get("CacheDuration").and_then(Value::as_i64),
            case.cache_duration,
            "case {label:?}: a policy reports the cache duration it was created with and none \
             otherwise, got {created}"
        );
        assert_eq!(
            created.get("CreationDate"),
            created.get("LastModifiedDate"),
            "case {label:?}: a policy nothing has updated was last modified when it was \
             created, got {created}"
        );

        // Read back by id: the STORED record, identical to the create's answer.
        let described = ok(
            &router,
            "DescribeCIMDPolicy",
            &json!({ "UserPoolId": user_pool_id, "CIMDPolicyId": cimd_policy_id }),
        )
        .await["CIMDPolicy"]
            .clone();
        assert_eq!(
            described, created,
            "case {label:?}: a describe renders the stored policy the create answered, got \
             {described}"
        );

        // And in the pool's listing, which agrees on every member both views carry.
        let summary = listed_summary(&router, &user_pool_id, &cimd_policy_id).await;
        for member in [
            "CIMDPolicyId",
            "ClientId",
            "PolicyName",
            "CacheDuration",
            "CreationDate",
            "LastModifiedDate",
        ] {
            assert_eq!(
                summary.get(member),
                created.get(member),
                "case {label:?}: the listing's {member} must agree with the stored policy, got \
                 {summary} beside {created}"
            );
        }
    }

    let listed = listed_ids(&router, &user_pool_id).await;
    assert_eq!(
        listed, all_ids,
        "the pool's listing reports exactly the policies it holds: expected {all_ids:?}, got \
         {listed:?}"
    );
}

#[tokio::test]
async fn a_write_naming_an_app_client_the_pool_does_not_hold_stores_nothing() {
    let router = router();
    let user_pool_id = pool(&router, "cimd-refusal-pool").await;
    let other_pool = pool(&router, "cimd-other-pool").await;
    let client_id = client(&router, &user_pool_id, "refusal-client").await;
    let other_client = client(&router, &other_pool, "other-client").await;

    // A `ClientId` `ClientIdType` admits (`^[\w+]+$`, length 1..128) that no create minted.
    let unminted_client = "aaaaaaaaaaaaaaaaaaaaaaaaaa";

    for (label, body, message) in [
        (
            "an app client minted in another pool",
            create_body(
                &user_pool_id,
                &other_client,
                "cross-pool",
                &["https://cross.example.com/cimd.json"],
                None,
            ),
            format!("User pool client {other_client} does not exist in user pool {user_pool_id}."),
        ),
        (
            "an app client id nothing minted",
            create_body(
                &user_pool_id,
                unminted_client,
                "unminted-client",
                &["https://unminted.example.com/cimd.json"],
                None,
            ),
            format!("User pool client {unminted_client} does not exist."),
        ),
        (
            "an issued-shaped pool id no pool answers to",
            create_body(
                "us-east-1_absentPl0",
                &client_id,
                "absent-pool",
                &["https://absent.example.com/cimd.json"],
                None,
            ),
            "User pool us-east-1_absentPl0 does not exist.".to_string(),
        ),
        (
            "a pool id no create could ever have issued",
            create_body(
                "not-a-pool_id",
                &client_id,
                "unissued-pool",
                &["https://unissued.example.com/cimd.json"],
                None,
            ),
            format!("User pool client {client_id} does not exist in user pool not-a-pool_id."),
        ),
    ] {
        let (status, payload) = call(&router, "CreateCIMDPolicy", &body).await;
        assert_eq!(
            (status, error_code(&payload)),
            (400, "ResourceNotFoundException"),
            "case {label:?}: expected a ResourceNotFoundException, got {status} with {payload}"
        );
        assert_eq!(
            error_message(&payload),
            message,
            "case {label:?}: the refusal states which half of the lookup failed, got {payload}"
        );
    }

    // Not one of the refusals stored a policy, in either pool.
    for named in [&user_pool_id, &other_pool] {
        let listed = listed_ids(&router, named).await;
        assert!(
            listed.is_empty(),
            "a refused create stores no policy in {named}, got {listed:?}"
        );
    }

    // The same lookup governs an UPDATE: a stored policy is not re-pointed at an app client
    // the pool does not hold.
    let stored = create_policy(
        &router,
        &user_pool_id,
        &client_id,
        "stored",
        &["https://stored.example.com/cimd.json"],
        Some(86_400),
    )
    .await;
    let cimd_policy_id = stored["CIMDPolicyId"].as_str().expect("a minted id");
    let (status, payload) = call(
        &router,
        "UpdateCIMDPolicy",
        &json!({
            "UserPoolId": user_pool_id,
            "CIMDPolicyId": cimd_policy_id,
            "ClientId": other_client,
            "URLPatterns": ["https://moved.example.com/cimd.json"],
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload)),
        (400, "ResourceNotFoundException"),
        "an update naming another pool's app client is refused, got {status} with {payload}"
    );
    let read = ok(
        &router,
        "DescribeCIMDPolicy",
        &json!({ "UserPoolId": user_pool_id, "CIMDPolicyId": cimd_policy_id }),
    )
    .await["CIMDPolicy"]
        .clone();
    assert_eq!(
        read, stored,
        "a refused update writes nothing to the stored policy, got {read}"
    );
}

#[tokio::test]
async fn a_policy_id_the_named_pool_does_not_hold_is_refused_by_every_operation() {
    let router = router();
    let user_pool_id = pool(&router, "cimd-lookup-pool").await;
    let other_pool = pool(&router, "cimd-lookup-other-pool").await;
    let client_id = client(&router, &user_pool_id, "lookup-client").await;
    let stored = create_policy(
        &router,
        &user_pool_id,
        &client_id,
        "lookup",
        &["https://lookup.example.com/cimd.json"],
        None,
    )
    .await;
    let cimd_policy_id = stored["CIMDPolicyId"]
        .as_str()
        .expect("a minted id")
        .to_string();

    for (label, named_pool, policy_id, message) in [
        (
            "an id no create ever minted",
            user_pool_id.clone(),
            UNMINTED_POLICY_ID.to_string(),
            POLICY_NOT_FOUND.to_string(),
        ),
        (
            "an id stored in another pool",
            other_pool.clone(),
            cimd_policy_id.clone(),
            POLICY_NOT_FOUND.to_string(),
        ),
        (
            "a pool that does not exist",
            "us-east-1_absentPl0".to_string(),
            cimd_policy_id.clone(),
            "User pool us-east-1_absentPl0 does not exist.".to_string(),
        ),
    ] {
        for operation in ["DescribeCIMDPolicy", "DeleteCIMDPolicy"] {
            let (status, payload) = call(
                &router,
                operation,
                &json!({ "UserPoolId": named_pool, "CIMDPolicyId": policy_id }),
            )
            .await;
            assert_eq!(
                (status, error_code(&payload)),
                (400, "ResourceNotFoundException"),
                "case {label:?} on {operation}: expected a ResourceNotFoundException, got \
                 {status} with {payload}"
            );
            assert_eq!(
                error_message(&payload),
                message,
                "case {label:?} on {operation}: the refusal states what was not found, got \
                 {payload}"
            );
        }
    }

    // None of the refusals touched the stored policy.
    let read = ok(
        &router,
        "DescribeCIMDPolicy",
        &json!({ "UserPoolId": user_pool_id, "CIMDPolicyId": cimd_policy_id }),
    )
    .await["CIMDPolicy"]
        .clone();
    assert_eq!(
        read, stored,
        "a refused lookup leaves the stored policy exactly as it was, got {read}"
    );
}

#[tokio::test]
async fn an_update_writes_the_members_it_carries_and_keeps_the_rest() {
    let router = router();
    let user_pool_id = pool(&router, "cimd-update-pool").await;
    let client_id = client(&router, &user_pool_id, "update-client").await;
    let second_client = client(&router, &user_pool_id, "update-second-client").await;
    let created = create_policy(
        &router,
        &user_pool_id,
        &client_id,
        "before",
        &["https://before.example.com/cimd.json"],
        Some(86_400),
    )
    .await;
    let cimd_policy_id = created["CIMDPolicyId"]
        .as_str()
        .expect("a minted id")
        .to_string();

    // An update that names only the required members leaves the policy's name and its cache
    // duration as they stand: the operation documents no default to revert them to, and the
    // name is a required member of the policy a read reports.
    let kept = ok(
        &router,
        "UpdateCIMDPolicy",
        &json!({
            "UserPoolId": user_pool_id,
            "CIMDPolicyId": cimd_policy_id,
            "ClientId": client_id,
            "URLPatterns": ["https://after.example.com/*", "https://after.example.net/*"],
        }),
    )
    .await["CIMDPolicy"]
        .clone();
    assert_eq!(
        kept["URLPatterns"],
        json!(["https://after.example.com/*", "https://after.example.net/*"]),
        "an update writes the patterns it carries, got {kept}"
    );
    assert_eq!(
        (kept["PolicyName"].clone(), kept["CacheDuration"].clone()),
        (created["PolicyName"].clone(), created["CacheDuration"].clone()),
        "an update that names neither keeps the stored name and cache duration, got {kept}"
    );
    assert_eq!(
        kept["CreationDate"], created["CreationDate"],
        "an update leaves the instant the policy was created, got {kept}"
    );

    // An update that names every member writes every one of them, including the app client
    // the policy is associated with.
    let rewritten = ok(
        &router,
        "UpdateCIMDPolicy",
        &json!({
            "UserPoolId": user_pool_id,
            "CIMDPolicyId": cimd_policy_id,
            "ClientId": second_client,
            "PolicyName": "after",
            "CacheDuration": 31_556_952,
            "URLPatterns": ["https://rewritten.example.com/cimd.json"],
        }),
    )
    .await["CIMDPolicy"]
        .clone();
    assert_eq!(
        (
            rewritten["ClientId"].clone(),
            rewritten["PolicyName"].clone(),
            rewritten["CacheDuration"].clone(),
            rewritten["URLPatterns"].clone(),
        ),
        (
            json!(second_client),
            json!("after"),
            json!(31_556_952),
            json!(["https://rewritten.example.com/cimd.json"]),
        ),
        "an update writes every member it carries, got {rewritten}"
    );

    // Every reader sees what the update wrote, because it wrote the stored record.
    let described = ok(
        &router,
        "DescribeCIMDPolicy",
        &json!({ "UserPoolId": user_pool_id, "CIMDPolicyId": cimd_policy_id }),
    )
    .await["CIMDPolicy"]
        .clone();
    assert_eq!(
        described, rewritten,
        "a describe renders the policy the update wrote, got {described}"
    );
    let summary = listed_summary(&router, &user_pool_id, &cimd_policy_id).await;
    assert_eq!(
        (summary["PolicyName"].clone(), summary["ClientId"].clone()),
        (
            rewritten["PolicyName"].clone(),
            rewritten["ClientId"].clone()
        ),
        "the listing reports the policy the update wrote, got {summary}"
    );
}

#[tokio::test]
async fn a_deleted_policy_is_gone_from_every_reader() {
    let router = router();
    let user_pool_id = pool(&router, "cimd-delete-pool").await;
    let client_id = client(&router, &user_pool_id, "delete-client").await;
    let first = create_policy(
        &router,
        &user_pool_id,
        &client_id,
        "first",
        &["https://first.example.com/cimd.json"],
        None,
    )
    .await["CIMDPolicyId"]
        .as_str()
        .expect("a minted id")
        .to_string();
    let second = create_policy(
        &router,
        &user_pool_id,
        &client_id,
        "second",
        &["https://second.example.com/cimd.json"],
        Some(86_400),
    )
    .await["CIMDPolicyId"]
        .as_str()
        .expect("a minted id")
        .to_string();

    let payload = ok(
        &router,
        "DeleteCIMDPolicy",
        &json!({ "UserPoolId": user_pool_id, "CIMDPolicyId": first }),
    )
    .await;
    assert_eq!(
        payload,
        json!({}),
        "this operation models no output, so its body carries no member, got {payload}"
    );

    let (status, read) = call(
        &router,
        "DescribeCIMDPolicy",
        &json!({ "UserPoolId": user_pool_id, "CIMDPolicyId": first }),
    )
    .await;
    assert_eq!(
        (status, error_code(&read)),
        (400, "ResourceNotFoundException"),
        "a deleted policy is no longer readable by id, got {status} with {read}"
    );
    let listed = listed_ids(&router, &user_pool_id).await;
    assert_eq!(
        listed,
        BTreeSet::from([second.clone()]),
        "the listing reports exactly the surviving policy, got {listed:?}"
    );
    ok(
        &router,
        "DescribeCIMDPolicy",
        &json!({ "UserPoolId": user_pool_id, "CIMDPolicyId": second }),
    )
    .await;
}

#[tokio::test]
async fn the_listing_pages_the_pools_policies_and_refuses_another_listings_token() {
    let router = router();
    let user_pool_id = pool(&router, "cimd-paging-pool").await;
    let other_pool = pool(&router, "cimd-paging-other-pool").await;
    let client_id = client(&router, &user_pool_id, "paging-client").await;
    let other_client = client(&router, &other_pool, "paging-other-client").await;

    let mut minted = BTreeSet::new();
    for index in 0..3 {
        let policy = create_policy(
            &router,
            &user_pool_id,
            &client_id,
            &format!("paging-{index}"),
            &[&format!("https://paging{index}.example.com/cimd.json")],
            None,
        )
        .await;
        minted.insert(
            policy["CIMDPolicyId"]
                .as_str()
                .expect("a minted id")
                .to_string(),
        );
    }
    create_policy(
        &router,
        &other_pool,
        &other_client,
        "paging-elsewhere",
        &["https://elsewhere.example.com/cimd.json"],
        None,
    )
    .await;

    // One policy per page: each page carries the one entry it was asked for and a
    // token for the next, and the last page carries none — so the walk reports
    // every stored policy of THIS pool exactly once and nothing of the other's.
    let mut seen = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut body = serde_json::Map::new();
        body.insert("UserPoolId".to_string(), json!(user_pool_id));
        body.insert("MaxResults".to_string(), json!(1));
        if let Some(token) = &next_token {
            body.insert("NextToken".to_string(), json!(token));
        }
        let payload = ok(&router, "ListCIMDPolicies", &Value::Object(body)).await;
        let page = payload["CIMDPolicies"]
            .as_array()
            .expect("CIMDPolicies is a list");
        assert!(
            page.len() <= 1,
            "a page carries at most the MaxResults asked for, got {payload}"
        );
        for entry in page {
            seen.push(
                entry["CIMDPolicyId"]
                    .as_str()
                    .expect("an entry names its policy")
                    .to_string(),
            );
        }
        next_token = payload
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if next_token.is_none() {
            break;
        }
    }
    let walked: BTreeSet<String> = seen.iter().cloned().collect();
    assert_eq!(
        (walked.clone(), seen.len()),
        (minted.clone(), minted.len()),
        "the paged walk reports this pool's policies exactly once each: expected {minted:?}, got \
         {seen:?}"
    );

    // A token this listing did not issue names no page of it: the token of ANOTHER
    // pool's listing, and a value that is no token at all.
    let foreign = ok(
        &router,
        "ListCIMDPolicies",
        &json!({ "UserPoolId": user_pool_id, "MaxResults": 1 }),
    )
    .await["NextToken"]
        .as_str()
        .expect("a page token for a pool holding more policies than one page")
        .to_string();
    for (label, named_pool, token) in [
        ("another pool's page token", other_pool.clone(), foreign),
        (
            "a value no listing ever issued",
            user_pool_id.clone(),
            "not-a-token".to_string(),
        ),
    ] {
        let (status, payload) = call(
            &router,
            "ListCIMDPolicies",
            &json!({ "UserPoolId": named_pool, "NextToken": token }),
        )
        .await;
        assert_eq!(
            (status, error_code(&payload)),
            (400, "InvalidParameterException"),
            "case {label:?}: expected an InvalidParameterException, got {status} with {payload}"
        );
        assert_eq!(
            error_message(&payload),
            "Invalid pagination token provided",
            "case {label:?}: the refusal states the token is not one of this listing's, got \
             {payload}"
        );
    }
}

#[tokio::test]
async fn a_policy_omits_its_app_client_once_that_app_client_is_gone() {
    let router = router();
    let user_pool_id = pool(&router, "cimd-orphan-pool").await;
    let client_id = client(&router, &user_pool_id, "orphan-client").await;
    let created = create_policy(
        &router,
        &user_pool_id,
        &client_id,
        "orphan",
        &["https://orphan.example.com/cimd.json"],
        Some(86_400),
    )
    .await;
    let cimd_policy_id = created["CIMDPolicyId"]
        .as_str()
        .expect("a minted id")
        .to_string();

    ok(
        &router,
        "DeleteUserPoolClient",
        &json!({ "UserPoolId": user_pool_id, "ClientId": client_id }),
    )
    .await;

    // "Amazon Cognito omits this value when the app client no longer exists"
    // (`CIMDPolicyType.ClientId`): the policy is still stored and still reported,
    // and only the association it can no longer resolve is left out.
    let described = ok(
        &router,
        "DescribeCIMDPolicy",
        &json!({ "UserPoolId": user_pool_id, "CIMDPolicyId": cimd_policy_id }),
    )
    .await["CIMDPolicy"]
        .clone();
    assert_eq!(
        described.get("ClientId"),
        None,
        "a policy whose app client is gone reports no ClientId, got {described}"
    );
    for member in ["PolicyName", "URLPatterns", "CacheDuration", "CreationDate"] {
        assert_eq!(
            described.get(member),
            created.get(member),
            "the policy keeps its {member} when its app client is deleted, got {described}"
        );
    }
    let summary = listed_summary(&router, &user_pool_id, &cimd_policy_id).await;
    assert_eq!(
        summary.get("ClientId"),
        None,
        "the listing omits the app client of a policy whose app client is gone, got {summary}"
    );
}

#[tokio::test]
async fn the_discovery_document_advertises_cimd_support_only_while_a_policy_exists() {
    let router = router();
    let user_pool_id = pool(&router, "cimd-discovery-pool").await;
    let bystander = pool(&router, "cimd-discovery-bystander").await;
    let client_id = client(&router, &user_pool_id, "discovery-client").await;

    /// What the document says about client ID metadata documents: `Some(true)` once the pool
    /// holds a policy, and nothing at all while it holds none.
    async fn advertised(router: &MultiServiceRouter, user_pool_id: &str) -> Option<bool> {
        discovery_document(router, user_pool_id)
            .await
            .get(CIMD_SUPPORTED)
            .map(|value| {
                value.as_bool().unwrap_or_else(|| {
                    panic!("{CIMD_SUPPORTED} is a boolean metadata parameter, got {value}")
                })
            })
    }

    assert_eq!(
        advertised(&router, &user_pool_id).await,
        None,
        "a pool that holds no policy advertises no support for a client ID metadata document"
    );

    let first = create_policy(
        &router,
        &user_pool_id,
        &client_id,
        "discovery-first",
        &["https://discovery.example.com/cimd.json"],
        None,
    )
    .await["CIMDPolicyId"]
        .as_str()
        .expect("a minted id")
        .to_string();
    assert_eq!(
        advertised(&router, &user_pool_id).await,
        Some(true),
        "a pool that holds a policy advertises support for a client ID metadata document"
    );
    assert_eq!(
        advertised(&router, &bystander).await,
        None,
        "another pool's policy advertises nothing for a pool that holds none"
    );

    let second = create_policy(
        &router,
        &user_pool_id,
        &client_id,
        "discovery-second",
        &["https://discovery.example.net/cimd.json"],
        Some(86_400),
    )
    .await["CIMDPolicyId"]
        .as_str()
        .expect("a minted id")
        .to_string();
    ok(
        &router,
        "DeleteCIMDPolicy",
        &json!({ "UserPoolId": user_pool_id, "CIMDPolicyId": first }),
    )
    .await;
    assert_eq!(
        advertised(&router, &user_pool_id).await,
        Some(true),
        "a pool that still holds one of its policies keeps advertising support"
    );

    ok(
        &router,
        "DeleteCIMDPolicy",
        &json!({ "UserPoolId": user_pool_id, "CIMDPolicyId": second }),
    )
    .await;
    assert_eq!(
        advertised(&router, &user_pool_id).await,
        None,
        "a pool whose last policy is deleted advertises no support again"
    );
}
