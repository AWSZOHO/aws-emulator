// SPDX-License-Identifier: CC0-1.0

//! `ListTagsForResource` over the resources this service tags.
//!
//! The rule under test, over a TABLE of inputs rather than one case:
//! the operation answers the tag set PERSISTED on the resource `resourceArn`
//! names — a credential provider pool, or a credential provider nested under its
//! pool — and an empty map when that resource carries no tags; an ARN of the
//! modelled form that names no resource this account holds is the modelled
//! resource-not-found error.
//!
//! The rows differ along what the rule generalises over: how many tags the
//! resource carries (none, one, the ceiling the model's `TagMap` declares), the
//! shape of a key and a value at the published bounds, which KIND of resource the
//! ARN names, and which part of the ARN fails to resolve.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Map, Value};
use service_com_amazonaws_credentialbrokercontrol_awstesseracontrolplane::state::{
    self, ComAmazonawsCredentialbrokercontrolAwstesseracontrolplaneState as BrokerState,
};
use service_com_amazonaws_credentialbrokercontrol_awstesseracontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for, and the one the ARNs carry.
const REGION: &str = "us-east-1";

/// The endpoint an SDK addresses this service at (its `endpointPrefix`).
const BROKER_HOST: &str = "credentialbroker-control.us-east-1.amazonaws.com";

/// The most tags one resource may carry, from `smithy_query(query="shape",
/// shape="TagMap")` (`length 0..50`).
const TAG_CEILING: usize = 50;

/// The longest `TagKey` the model admits (`length 1..128`).
const TAG_KEY_MAX: usize = 128;

/// The longest `TagValue` the model admits (`length 0..256`).
const TAG_VALUE_MAX: usize = 256;

/// A SigV4 credential scope naming this service, which is how the router resolves a
/// request to it. Request authentication is off in the fixture, so the signature
/// itself is never verified.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEMULATORTEST/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=00"
    )
}

/// How long a poll waits for a condition the clock owes before giving up.
/// Generous: it bounds a condition, never the speed of the host.
const CLOCK_DEADLINE: Duration = Duration::from_secs(60);

/// How long each look in such a poll loop waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One answered call: the HTTP status and the parsed body.
#[derive(Debug)]
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The string member `name` carries, or the empty string when it carries none.
    fn text(&self, name: &str) -> String {
        self.body
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The `tags` map of a tag listing, as the body reports it.
    fn tags(&self) -> Value {
        self.body.get("tags").cloned().unwrap_or(Value::Null)
    }

    /// The wire error code (`__type`), as a client matches on it.
    fn error_code(&self) -> String {
        self.text("__type")
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string()
    }
}

/// One emulator holding this service and the Secrets Manager a provider's secret
/// material lives in, over ONE shared engine — as `router/src/lib.rs` mounts them.
struct Broker {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

impl Broker {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        Self { engine, router }
    }

    /// The same store the handlers reach.
    fn state(&self) -> engine::ServiceState<BrokerState> {
        state::service_state(&*self.engine).expect("the credential broker store is reachable")
    }

    /// Make every transition the clock owes due now, so a test observes a settled
    /// record without waiting the span out.
    fn settle_now(&self) {
        self.state().lock().settle_now();
    }

    /// One `restJson1` call to this service.
    async fn post(&self, route: &str, body: &Value) -> Answer {
        let request = http::Request::builder()
            .method(http::Method::POST)
            .uri(format!("https://{BROKER_HOST}{route}"))
            .header("host", BROKER_HOST)
            .header("content-type", "application/json")
            .header("authorization", authorization("credentialbroker"))
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        Answer { status, body }
    }

    async fn list_tags(&self, resource_arn: &str) -> Answer {
        self.post(
            "/ListTagsForResource",
            &json!({"resourceArn": resource_arn}),
        )
        .await
    }

    /// A pool created with `tags`, settled to `READY`, reported as its id.
    async fn tagged_pool(&self, name: &str, tags: &Value) -> String {
        let mut request = Map::new();
        request.insert("name".to_string(), json!(name));
        if !tags.is_null() {
            request.insert("tags".to_string(), tags.clone());
        }
        let created = self
            .post(
                "/CreateCredentialProviderPool",
                &Value::Object(request.clone()),
            )
            .await;
        assert_eq!(
            created.status, 202,
            "the fixture pool {name:?} must be accepted, got {created:?}"
        );
        self.settle_now();
        created.text("credentialProviderPoolId")
    }

    /// A provider of `pool_id` created with `tags`, reported as its id.
    async fn tagged_provider(&self, pool_id: &str, name: &str, tags: &Value) -> String {
        let mut request = Map::new();
        request.insert(
            "credentialProviderPoolIdentifier".to_string(),
            json!(pool_id),
        );
        request.insert("name".to_string(), json!(name));
        request.insert(
            "providerConfigurationInput".to_string(),
            json!({"apiKeyConfiguration": {"apiKeySecretInput": {"apiKey": "sk-live-0001"}}}),
        );
        if !tags.is_null() {
            request.insert("tags".to_string(), tags.clone());
        }
        let created = self
            .post("/CreateCredentialProvider", &Value::Object(request))
            .await;
        assert_eq!(
            created.status, 202,
            "the fixture provider {name:?} must be accepted, got {created:?}"
        );
        created.text("credentialProviderId")
    }
}

/// The ARN a pool id has in this emulator's account and Region.
fn pool_arn(pool_id: &str) -> String {
    format!(
        "arn:aws:credentialbroker:{REGION}:{}:credentialproviderpool/{pool_id}",
        ::engine::emulator_account_id()
    )
}

/// The ARN a provider id has under the pool `pool_id`.
fn provider_arn(pool_id: &str, provider_id: &str) -> String {
    format!("{}/credentialprovider/{provider_id}", pool_arn(pool_id))
}

/// A tag map of `count` distinct keys, for the rows that vary how MANY tags a
/// resource carries.
fn tag_map(count: usize) -> Value {
    let mut tags = Map::new();
    for index in 0..count {
        tags.insert(format!("key-{index}"), json!(format!("value-{index}")));
    }
    Value::Object(tags)
}

/// RULE: a tag listing answers the tag set the resource holds, and the empty map
/// when it holds none.
#[tokio::test]
async fn a_pools_tags_are_reported_as_the_pool_holds_them() {
    let broker = Broker::new();
    let rows: Vec<(&str, Value)> = vec![
        ("a pool created with no tags at all", Value::Null),
        ("a pool created with an empty tag map", json!({})),
        ("a single tag", json!({"team": "identity"})),
        (
            "keys that differ only in case, which are distinct tags",
            json!({"Env": "prod", "env": "test"}),
        ),
        (
            "a key at the published length bound and a value at its own",
            Value::Object(Map::from_iter([
                ("k".repeat(TAG_KEY_MAX), json!("v".repeat(TAG_VALUE_MAX))),
                ("empty-valued".to_string(), json!("")),
            ])),
        ),
        (
            "as many tags as the model's TagMap admits",
            tag_map(TAG_CEILING),
        ),
    ];

    for (index, (case, tags)) in rows.iter().enumerate() {
        let pool_id = broker.tagged_pool(&format!("tagged-pool-{index}"), tags).await;
        let expected = if tags.is_null() { json!({}) } else { tags.clone() };

        let listed = broker.list_tags(&pool_arn(&pool_id)).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: the listing must answer 200, got {listed:?}"
        );
        assert_eq!(
            listed.tags(),
            expected,
            "case {case:?}: the listing must report the stored tags, got {listed:?}"
        );
    }
}

/// RULE: the tags of a provider are the provider's own — the ARN of the resource
/// decides whose tags are reported, and the pool that holds it keeps its own set.
#[tokio::test]
async fn a_providers_tags_are_its_own_and_not_its_pools() {
    let broker = Broker::new();
    let pool_tags = json!({"owner": "pool", "env": "test"});
    let pool_id = broker.tagged_pool("provider-tag-pool", &pool_tags).await;

    let rows: Vec<(&str, Value)> = vec![
        ("a provider created with no tags", Value::Null),
        ("a provider with tags of its own", json!({"owner": "provider"})),
        (
            "a provider carrying as many tags as the model admits",
            tag_map(TAG_CEILING),
        ),
    ];

    for (index, (case, tags)) in rows.iter().enumerate() {
        let provider_id = broker
            .tagged_provider(&pool_id, &format!("tagged-provider-{index}"), tags)
            .await;
        let expected = if tags.is_null() { json!({}) } else { tags.clone() };

        let listed = broker
            .list_tags(&provider_arn(&pool_id, &provider_id))
            .await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: the listing must answer 200, got {listed:?}"
        );
        assert_eq!(
            listed.tags(),
            expected,
            "case {case:?}: the provider's own tags must be reported, got {listed:?}"
        );

        let pool_listed = broker.list_tags(&pool_arn(&pool_id)).await;
        assert_eq!(
            pool_listed.tags(),
            pool_tags,
            "case {case:?}: the pool keeps its own tag set, got {pool_listed:?}"
        );
    }
}

/// RULE: an ARN of the modelled form that names no resource this account holds is
/// refused as the modelled resource-not-found error, whichever part of it fails to
/// resolve.
#[tokio::test]
async fn an_arn_that_names_no_resource_is_refused() {
    let broker = Broker::new();
    let pool_id = broker.tagged_pool("refusal-pool", &json!({"a": "b"})).await;
    let provider_id = broker
        .tagged_provider(&pool_id, "refusal-provider", &json!({"c": "d"}))
        .await;
    let other_pool = broker.tagged_pool("other-pool", &Value::Null).await;
    let account = ::engine::emulator_account_id();
    // A 12-digit account id that is NOT this emulator's, whatever this emulator's is.
    let other_account = match account {
        "123456789012" => "210987654321",
        _ => "123456789012",
    };

    let rows: Vec<(&str, String)> = vec![
        (
            "a pool id nobody holds",
            pool_arn("cpp0000000000000"),
        ),
        (
            "a provider id the named pool does not hold",
            provider_arn(&pool_id, "cpr0000000000000"),
        ),
        (
            "a provider of ANOTHER pool, addressed under this one",
            provider_arn(&other_pool, &provider_id),
        ),
        (
            "the pool's id under another Region",
            format!("arn:aws:credentialbroker:eu-west-1:{account}:credentialproviderpool/{pool_id}"),
        ),
        (
            "the pool's id under another account",
            format!(
                "arn:aws:credentialbroker:{REGION}:{other_account}:credentialproviderpool/{pool_id}"
            ),
        ),
        (
            "the provider's id under another partition",
            format!(
                "arn:aws-cn:credentialbroker:{REGION}:{account}:credentialproviderpool/{pool_id}\
                 /credentialprovider/{provider_id}"
            ),
        ),
    ];

    for (case, arn) in &rows {
        let refused = broker.list_tags(arn).await;
        assert_eq!(
            refused.status, 404,
            "case {case:?}: an ARN naming no resource must be refused with 404, got {refused:?}"
        );
        assert_eq!(
            refused.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: the refusal must name the absent resource, got {refused:?}"
        );
        assert_eq!(
            refused.text("message"),
            format!("Resource not found: {arn}"),
            "case {case:?}: the refusal must name the ARN the request carried, got {refused:?}"
        );
    }

    // A bare id is not a `resourceArn`: the modelled pattern admits only the ARN
    // form, so the boundary refuses it before the handler runs.
    let bare = broker.list_tags(&pool_id).await;
    assert_eq!(
        bare.status, 400,
        "a bare id is outside the modelled ARN form, got {bare:?}"
    );

    // The resource that DOES exist is still reported, so the refusals above are
    // about the ARN and not about the store.
    let held = broker.list_tags(&pool_arn(&pool_id)).await;
    assert_eq!(
        held.tags(),
        json!({"a": "b"}),
        "the pool that exists must still report its tags, got {held:?}"
    );
}

/// RULE: an ARN whose own form the pattern admits but whose embedded resource id is
/// longer than a resource id can be names no resource that could exist, so it is
/// refused as invalid input rather than reported as a resource nobody holds.
///
/// The bound is the one form a `CredentialProviderPoolId` and a
/// `CredentialProviderId` share (`^[a-z0-9]{1,64}$`), so the rows are an id AT the
/// bound — which resolves, and is therefore merely absent — and one PAST it.
#[tokio::test]
async fn an_arn_embedding_an_impossible_resource_id_is_refused_as_invalid() {
    let broker = Broker::new();
    let pool_id = broker.tagged_pool("bounds-pool", &Value::Null).await;
    let provider_id = broker
        .tagged_provider(&pool_id, "bounds-provider", &Value::Null)
        .await;

    // Longest id the model admits, from `smithy_query(query="shape",
    // shape="CredentialProviderPoolId")`.
    const ID_MAX: usize = 64;

    let rows: Vec<(&str, String, u16, &str, &str)> = vec![
        (
            "a pool id at the bound, which could exist and simply does not",
            pool_arn(&"a".repeat(ID_MAX)),
            404,
            "ResourceNotFoundException",
            "",
        ),
        (
            "a pool id one character past the bound",
            pool_arn(&"a".repeat(ID_MAX + 1)),
            400,
            "ValidationException",
            "Invalid credential provider pool ARN",
        ),
        (
            "a provider id at the bound under a pool that exists",
            provider_arn(&pool_id, &"b".repeat(ID_MAX)),
            404,
            "ResourceNotFoundException",
            "",
        ),
        (
            "a provider id one character past the bound",
            provider_arn(&pool_id, &"b".repeat(ID_MAX + 1)),
            400,
            "ValidationException",
            "Invalid credential provider ARN",
        ),
        (
            "a provider ARN whose POOL segment is past the bound",
            provider_arn(&"a".repeat(ID_MAX + 1), &provider_id),
            400,
            "ValidationException",
            "Invalid credential provider ARN",
        ),
    ];

    for (case, arn, status, code, message) in &rows {
        let answered = broker.list_tags(arn).await;
        assert_eq!(
            answered.status, *status,
            "case {case:?}: expected HTTP {status}, got {answered:?}"
        );
        assert_eq!(
            answered.error_code(),
            *code,
            "case {case:?}: expected the error code {code}, got {answered:?}"
        );
        if !message.is_empty() {
            assert_eq!(
                answered.text("message"),
                *message,
                "case {case:?}: the refusal must be worded for the ARN's own kind, got \
                 {answered:?}"
            );
            assert_eq!(
                answered.text("reason"),
                "INVALID_FIELD_VALUE",
                "case {case:?}: the refusal must name why the field is not valid, got {answered:?}"
            );
        }
    }
}

/// RULE: a tag listing reads the store, so once a resource leaves it the ARN names
/// no resource — the listing reports that without any call having moved it.
#[tokio::test]
async fn a_deleted_pool_and_its_providers_stop_reporting_tags() {
    let broker = Broker::new();
    let pool_id = broker.tagged_pool("doomed-pool", &json!({"env": "test"})).await;
    let provider_id = broker
        .tagged_provider(&pool_id, "doomed-provider", &json!({"env": "test"}))
        .await;
    let pool = pool_arn(&pool_id);
    let provider = provider_arn(&pool_id, &provider_id);

    // The provider goes first: a pool that still holds one is not deletable.
    let released = broker
        .post(
            "/DeleteCredentialProvider",
            &json!({
                "credentialProviderPoolIdentifier": pool_id,
                "credentialProviderIdentifier": provider_id,
            }),
        )
        .await;
    assert_eq!(
        released.status, 202,
        "the provider's delete must be accepted, got {released:?}"
    );
    // A provider that is being deleted still holds its tags: it is still in the
    // store.
    let held = broker.list_tags(&provider).await;
    assert_eq!(
        held.tags(),
        json!({"env": "test"}),
        "a provider being deleted still reports its tags, got {held:?}"
    );
    broker.settle_now();
    let orphan = broker.list_tags(&provider).await;
    assert_eq!(
        orphan.status, 404,
        "a provider that finished deleting reports no tags, got {orphan:?}"
    );

    let accepted = broker
        .post(
            "/DeleteCredentialProviderPool",
            &json!({"credentialProviderPoolIdentifier": pool_id}),
        )
        .await;
    assert_eq!(
        accepted.status, 202,
        "the delete must be accepted, got {accepted:?}"
    );
    // A pool that is being deleted still holds its tags: it is still in the store.
    let listed = broker.list_tags(&pool).await;
    assert_eq!(
        listed.tags(),
        json!({"env": "test"}),
        "a pool being deleted still reports its tags, got {listed:?}"
    );

    broker.settle_now();
    // Poll for the condition the clock owes rather than waiting a fixed time.
    let deadline = std::time::Instant::now() + CLOCK_DEADLINE;
    loop {
        let gone = broker.list_tags(&pool).await;
        if gone.status == 404 {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the deleted pool must stop reporting tags, got {gone:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
        broker.settle_now();
    }
}
