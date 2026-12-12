// SPDX-License-Identifier: CC0-1.0

//! The value set this control plane ENUMERATES when it refuses an API key credential
//! provider's `apiKeySecretSource`, end to end over HTTP.
//!
//! The rule, one level above the one recorded request: a constraint clause about an
//! enumerated member enumerates the value set this ENDPOINT publishes for that member's
//! type, in the order the endpoint lists it, and it is the same enumeration wherever a value
//! outside the type arrives — the set belongs to the type, not to the operation that carried
//! the value. The published set of `SecretSourceType` is
//! `crate::state::PUBLISHED_SECRET_SOURCES`, this endpoint's own `[EXTERNAL, MANAGED]`,
//! while the shipped snapshot declares the two values in the other order
//! (`smithy_query(query="shape",shape="SecretSourceType")` -> `[MANAGED, EXTERNAL]`): a
//! snapshot is a snapshot of the service, and the enumeration a caller corrects its request
//! from is the service's.
//!
//! Only the SENTENCE is the published set's: what ADMITS a value is still the model, so the
//! rows also pin the other half — every value the type declares is still accepted, and a
//! request carrying one is answered by the operation rather than enumerated back.
//!
//! The rows differ along what the rule generalises over: the operation carrying the member
//! (both requests of this model that declare `apiKeySecretSource` as a member of their own —
//! `smithy_query(query="shape",shape="CreateApiKeyCredentialProviderRequest,\
//! UpdateApiKeyCredentialProviderRequest")`), and the submitted value (outside the type, a
//! wrong case of a declared value, one surrounded by whitespace, empty, and far longer than
//! any value). The `/identities` family states no value of the caller's, which is the echo
//! policy `src/service/validation.rs` states for it rather than anything this rule decides.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore;

/// The Region the rows sign for.
const REGION: &str = "us-east-1";

/// The clause every refused row expects: the member, and the published set in the order this
/// endpoint lists it.
const PUBLISHED_SOURCE_CLAUSE: &str = "1 validation error detected: Value at \
                                       'apiKeySecretSource' failed to satisfy constraint: \
                                       Member must satisfy enum value set: \
                                       [EXTERNAL, MANAGED]";

/// A `CredentialProviderName` inside its 1..128 `@length` and its `^[a-zA-Z0-9\-_]+$`
/// pattern, so a row's only broken constraint is the one it is about.
const PROVIDER: &str = "probe_source_provider";

/// One answer from the emulator: its status, its `x-amzn-errortype` and its parsed body.
struct Answer {
    status: u16,
    error_type: String,
    body: Value,
}

impl Answer {
    fn of(response: http::Response<Bytes>) -> Self {
        Self {
            status: response.status().as_u16(),
            error_type: response
                .headers()
                .get("x-amzn-errortype")
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_string(),
            body: if response.body().is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(response.body()).unwrap_or(Value::Null)
            },
        }
    }

    /// The `message` the answer states.
    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The emulator the rows run against: the control plane and Secrets Manager, on one engine,
/// because a provider's API key lives in that service.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::default();
        router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// One `restJson1` request to the control plane. The credential scope names
    /// `bedrock-agentcore`, which is what the router routes on.
    async fn control(&self, uri: &str, body: &Value) -> Answer {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
             aws4_request, SignedHeaders=host, Signature=abc"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri(uri)
            .header("authorization", authorization)
            .header("host", "bedrock-agentcore-control.amazonaws.com")
            .header("content-type", "application/json")
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        Answer::of(self.router.dispatch(request).await)
    }

    async fn create_provider(&self, body: &Value) -> Answer {
        self.control(CREATE, body).await
    }

    async fn update_provider(&self, body: &Value) -> Answer {
        self.control(UPDATE, body).await
    }

    async fn get_provider(&self, name: &str) -> Answer {
        self.control(
            "/identities/GetApiKeyCredentialProvider",
            &json!({"name": name}),
        )
        .await
    }
}

/// The two routes that carry `apiKeySecretSource` as a member of their own.
const CREATE: &str = "/identities/CreateApiKeyCredentialProvider";
const UPDATE: &str = "/identities/UpdateApiKeyCredentialProvider";

/// Every member targeting the secret source type enumerates the published set, whatever was
/// submitted and whichever operation carried it.
#[tokio::test]
async fn a_refused_secret_source_enumerates_the_published_value_set() {
    let emulator = Emulator::new();
    // (case, the route the row posts to, what it put in `apiKeySecretSource`)
    let rows: [(&str, &str, String); 8] = [
        (
            "a create with a source outside the type",
            CREATE,
            "NotASecretSource".to_string(),
        ),
        (
            "a create with a wrong case of a declared value",
            CREATE,
            "managed".to_string(),
        ),
        (
            "a create with a declared value surrounded by whitespace",
            CREATE,
            " EXTERNAL ".to_string(),
        ),
        ("a create with an empty source", CREATE, String::new()),
        (
            "a create with a value far longer than any source",
            CREATE,
            "S".repeat(512),
        ),
        (
            "an update with a source outside the type",
            UPDATE,
            "NotASecretSource".to_string(),
        ),
        (
            "an update with a wrong case of a declared value",
            UPDATE,
            "External".to_string(),
        ),
        (
            "an update with a source that only differs by a trailing character",
            UPDATE,
            "MANAGEDD".to_string(),
        ),
    ];

    for (case, uri, source) in rows {
        let refused = emulator
            .control(
                uri,
                &json!({
                    "name": PROVIDER,
                    "apiKey": "a-key-the-refusal-never-reaches",
                    "apiKeySecretSource": source,
                }),
            )
            .await;
        assert_eq!(
            (refused.status, refused.error_type.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {} {:?} ({})",
            refused.status,
            refused.error_type,
            refused.body
        );
        assert_eq!(
            refused.message(),
            PUBLISHED_SOURCE_CLAUSE,
            "case {case:?}: expected {PUBLISHED_SOURCE_CLAUSE:?}, got {:?}",
            refused.message()
        );

        // A refused request establishes nothing: the name it addressed still carries no
        // provider, so the enumeration is the whole of what the caller got.
        let read = emulator.get_provider(PROVIDER).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: a refused request leaves no provider behind, got {} ({})",
            read.status, read.body
        );
    }
}

/// Every value the shipped model declares is still ADMITTED: the published set is what a
/// refusal names, never what the service accepts.
///
/// `MANAGED` is served end to end — the provider reads back under the source it was created
/// with — and `EXTERNAL` reaches the operation too, which answers for the secret the
/// reference names rather than enumerating the type back at the caller.
#[tokio::test]
async fn every_declared_source_is_still_admitted() {
    let emulator = Emulator::new();

    let created = emulator
        .create_provider(&json!({
            "name": PROVIDER,
            "apiKey": "the-managed-key",
            "apiKeySecretSource": "MANAGED",
        }))
        .await;
    assert_eq!(
        created.status, 201,
        "case \"a MANAGED create\": a declared source is accepted, got {} ({})",
        created.status, created.body
    );
    let read = emulator.get_provider(PROVIDER).await;
    assert_eq!(
        (
            read.status,
            read.body
                .get("apiKeySecretSource")
                .and_then(Value::as_str)
                .unwrap_or_default()
        ),
        (200, "MANAGED"),
        "case \"a MANAGED create\": the provider reads back under the source it was created \
         with, got {} ({})",
        read.status,
        read.body
    );

    // `EXTERNAL` with a reference to a secret nobody holds: the operation answers about the
    // secret, which is what an ADMITTED value gets.
    let external = emulator
        .update_provider(&json!({
            "name": PROVIDER,
            "apiKeySecretSource": "EXTERNAL",
            "apiKeySecretConfig": {"secretId": "no/such/secret", "jsonKey": "apiKey"},
        }))
        .await;
    assert_eq!(
        external.status, 404,
        "case \"an EXTERNAL update\": a declared source reaches the operation, got {} ({})",
        external.status, external.body
    );
    assert!(
        !external.message().contains("enum value set"),
        "case \"an EXTERNAL update\": a declared source is never enumerated back, got {:?}",
        external.message()
    );
}
