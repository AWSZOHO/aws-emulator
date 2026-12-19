// SPDX-License-Identifier: CC0-1.0

//! A gateway target backed by the Bedrock KNOWLEDGE-BASES connector, over the services that own
//! the halves of it: this service holds the gateway and its targets and publishes the MCP
//! endpoint, the Bedrock Agent build-time plane holds the knowledge base and the documents
//! ingested into it, Amazon S3 Vectors holds the index those documents' vectors live in, and
//! the Bedrock Agent runtime plane serves the retrieval a tool call of such a target IS.
//!
//! The rule pinned here: a target naming a built-in connector contributes one tool per
//! operation its configuration selects, whatever wire protocol the integrated service speaks —
//! so the knowledge-bases connector's target settles `READY` and its gateway advertises
//! `<targetName>___Retrieve`, whose `inputSchema` is that operation's agent-supplied members
//! MINUS the ones the target's configuration fixes (the knowledge base it is pinned to) and
//! PLUS the parameters it exposes. A `tools/call` on it is that operation of that service,
//! addressed at the route the operation's own model binds, so what the tool reports is the
//! retrieval's own answer: the passages really ingested into the pinned knowledge base where
//! the call is served, and the dependency's own failure — named, with its status, the service
//! and the operation — where it is not.
//!
//! The suite lives beside this service's other connector suites
//! ([`crate::gateway_connector_target`] mounts the Step Functions connector the same way), with
//! the services the connector reaches mounted on the one shared engine.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

use crate::gateway_mcp_endpoint::mcp_message;

/// The Region every request here is signed for, and so the Region the vector store, the
/// knowledge base and the gateway belong to.
const REGION: &str = "us-east-1";

/// The role the knowledge base acts as and the role the gateway makes a tool's call under: a
/// service role of the account this emulator serves, inside both planes' modelled role ARN.
const ROLE_ARN: &str =
    "arn:aws:iam::000000000000:role/service-role/AmazonBedrockExecutionRoleForKnowledgeBase";

/// The vector bucket the knowledge base binds to, and the index inside it.
const VECTOR_BUCKET: &str = "kb-connector-vectors";
const VECTOR_INDEX: &str = "kb-connector-index";

/// How that index is created: the vectors of an embedding model are 32-bit floats compared by
/// cosine distance, with as many values as the embedding model publishes.
const VECTOR_DATA_TYPE: &str = "float32";
const VECTOR_DISTANCE_METRIC: &str = "cosine";
const EMBEDDING_MODEL: &str = "amazon.titan-embed-text-v2:0";
const EMBEDDING_DIMENSION: i64 = 1024;

/// The `connectorId` the model itself gives as the example of one
/// (`smithy_query(query="shape",shape="ConnectorSource")`).
const CONNECTOR_ID: &str = "bedrock-knowledge-bases";

/// The passage ingested into the knowledge base, and the question a tool call asks for it.
const PASSAGE: &str = "Hydraulic pump P-12 in bay 2 is serviced every 90 days.";
const QUESTION: &str = "how often is the hydraulic pump serviced";

/// The `DocumentStatus` a pushed document reaches once its ingestion is done.
const INDEXED: &str = "INDEXED";

/// A well-formed `KnowledgeBaseId` nothing holds (`@pattern ^[0-9a-zA-Z]{10}$`).
const ABSENT_KNOWLEDGE_BASE: &str = "ZZZZZZZZZZ";

/// How long a wait for a clock-owed transition — a knowledge base reaching `ACTIVE`, a gateway
/// or a target reaching `READY`, a document reaching [`INDEXED`] — keeps looking, and how long
/// it pauses between two looks. Each wait is for the CONDITION, so it finishes as soon as the
/// transition is due and a slower host only looks again.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);
const SETTLE_PAUSE: Duration = Duration::from_millis(25);

/// The exception a gateway names a call that failed in the service behind a connector target
/// by, and the separator the document stating that failure follows it after.
const DEPENDENCY_FAILED: &str = "DependencyFailedException";
const DEPENDENCY_FAILED_SEPARATOR: &str = " - ";

/// This service, the two Bedrock Agent planes and the vector store that holds the knowledge
/// base's index, over ONE shared engine — so the knowledge base a tool retrieves from is the
/// one this suite built.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    // `default()` registers no authenticator: the suite exercises routing, the handlers and
    // the projection rather than this process's SigV4 keys.
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_bedrockagent_amazonbedrockagentbuildtimelambda::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_bedrockagentruntime_amazonbedrockagentruntimeservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_s3vectors_s3vectors::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/\
         aws4_request, SignedHeaders=host, Signature=not-verified"
    )
}

/// One `restJson1` call of `service`, at the method and URI the operation's own `@http` binding
/// names, answered with its status and parsed body.
async fn call(
    router: &MultiServiceRouter,
    service: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("{service}.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(service))
        .body(Bytes::from(body.map(Value::to_string).unwrap_or_default()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    (response.status().as_u16(), mcp_message(response.body()))
}

/// One Amazon S3 Vectors operation over its `restJson1` wire: a POST to the operation's own
/// URI, which is how that model binds every one of them.
async fn s3vectors(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    call(
        router,
        "s3vectors",
        "POST",
        &format!("/{operation}"),
        Some(body),
    )
    .await
}

/// One JSON-RPC call to a published gateway endpoint, driven the way an MCP client holding
/// that URL does: the URL's own host and path, and a SigV4 credential for the signing name the
/// gateway's `AWS_IAM` authorizer admits.
async fn mcp(router: &MultiServiceRouter, url: &str, message: &Value) -> (u16, Value) {
    let rest = url
        .strip_prefix("https://")
        .expect("the published gateway URL is an https URL");
    let (host, path) = match rest.find('/') {
        Some(at) => (rest[..at].to_string(), rest[at..].to_string()),
        None => (rest.to_string(), "/".to_string()),
    };
    let request = http::Request::builder()
        .method("POST")
        .uri(path)
        .header("host", host)
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .header("mcp-protocol-version", "2025-03-26")
        .header("authorization", authorization("bedrock-agentcore"))
        .body(Bytes::from(message.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    (response.status().as_u16(), mcp_message(response.body()))
}

/// A string member of an answer, by dotted path.
fn text(document: &Value, path: &str) -> String {
    let mut at = document;
    for key in path.split('.') {
        at = &at[key];
    }
    at.as_str()
        .unwrap_or_else(|| panic!("{path} is no string in {document}"))
        .to_string()
}

/// Create a knowledge base over an index of a vector bucket this suite creates, and wait for
/// the `CREATING` -> `ACTIVE` transition its create owes, answering its minted id.
async fn active_knowledge_base(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = s3vectors(
        router,
        "CreateVectorBucket",
        &json!({"vectorBucketName": VECTOR_BUCKET}),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateVectorBucket must be served, got {status} with {created}"
    );
    let vector_bucket_arn = text(&created, "vectorBucketArn");
    let (status, index) = s3vectors(
        router,
        "CreateIndex",
        &json!({
            "vectorBucketName": VECTOR_BUCKET,
            "indexName": VECTOR_INDEX,
            "dataType": VECTOR_DATA_TYPE,
            "dimension": EMBEDDING_DIMENSION,
            "distanceMetric": VECTOR_DISTANCE_METRIC,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateIndex must be served, got {status} with {index}"
    );
    let (status, created) = call(
        router,
        "bedrock",
        "PUT",
        "/knowledgebases/",
        Some(&json!({
            "name": name,
            "roleArn": ROLE_ARN,
            "knowledgeBaseConfiguration": {
                "type": "VECTOR",
                "vectorKnowledgeBaseConfiguration": {
                    "embeddingModelArn":
                        format!("arn:aws:bedrock:{REGION}::foundation-model/{EMBEDDING_MODEL}"),
                },
            },
            "storageConfiguration": {
                "type": "S3_VECTORS",
                "s3VectorsConfiguration": {
                    "vectorBucketArn": vector_bucket_arn,
                    "indexName": VECTOR_INDEX,
                },
            },
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: CreateKnowledgeBase must be accepted, got {status} with {created}"
    );
    let knowledge_base_id = text(&created, "knowledgeBase.knowledgeBaseId");
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, read) = call(
            router,
            "bedrock",
            "GET",
            &format!("/knowledgebases/{knowledge_base_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: GetKnowledgeBase must answer, got {status} with {read}"
        );
        if text(&read, "knowledgeBase.status") == "ACTIVE" {
            return knowledge_base_id;
        }
        assert!(
            Instant::now() < deadline,
            "setup: the knowledge base never reached ACTIVE, last read {read}"
        );
        tokio::time::sleep(SETTLE_PAUSE).await;
    }
}

/// Push one inline text document into a CUSTOM data source of `knowledge_base_id` and wait
/// until the plane reports it [`INDEXED`] — the content a retrieval of this knowledge base
/// reads.
async fn ingested_passage(router: &MultiServiceRouter, knowledge_base_id: &str) {
    let (status, created) = call(
        router,
        "bedrock",
        "PUT",
        &format!("/knowledgebases/{knowledge_base_id}/datasources/"),
        Some(&json!({"name": "pushed", "dataSourceConfiguration": {"type": "CUSTOM"}})),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateDataSource must be served, got {status} with {created}"
    );
    let data_source_id = text(&created, "dataSource.dataSourceId");
    let (status, ingested) = call(
        router,
        "bedrock",
        "PUT",
        &format!("/knowledgebases/{knowledge_base_id}/datasources/{data_source_id}/documents"),
        Some(&json!({"documents": [{
            "content": {
                "dataSourceType": "CUSTOM",
                "custom": {
                    "customDocumentIdentifier": {"id": "pump"},
                    "sourceType": "IN_LINE",
                    "inlineContent": {"type": "TEXT", "textContent": {"data": PASSAGE}},
                },
            },
        }]})),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: IngestKnowledgeBaseDocuments must be accepted, got {status} with {ingested}"
    );
    let identifiers = json!({"documentIdentifiers": [
        {"dataSourceType": "CUSTOM", "custom": {"id": "pump"}},
    ]});
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, read) = call(
            router,
            "bedrock",
            "POST",
            &format!(
                "/knowledgebases/{knowledge_base_id}/datasources/{data_source_id}\
                 /documents/getDocuments"
            ),
            Some(&identifiers),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: GetKnowledgeBaseDocuments must answer, got {status} with {read}"
        );
        if read["documentDetails"]
            .as_array()
            .is_some_and(|details| details.iter().all(|detail| detail["status"] == INDEXED))
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "setup: the pushed document never reached {INDEXED}, last read {read}"
        );
        tokio::time::sleep(SETTLE_PAUSE).await;
    }
}

/// Create an MCP gateway and wait for the `CREATING` -> `READY` transition its create owes —
/// the status from which its endpoint serves and from which it takes a target — answering
/// `(gatewayId, gatewayUrl)`.
async fn ready_gateway(router: &MultiServiceRouter, name: &str) -> (String, String) {
    let (status, created) = call(
        router,
        "bedrock-agentcore-control",
        "POST",
        "/gateways/",
        Some(&json!({
            "name": name,
            "roleArn": ROLE_ARN,
            "protocolType": "MCP",
            "authorizerType": "AWS_IAM",
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: CreateGateway must be accepted, got {status} with {created}"
    );
    let gateway_id = text(&created, "gatewayId");
    let gateway_url = text(&created, "gatewayUrl");
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, read) = call(
            router,
            "bedrock-agentcore-control",
            "GET",
            &format!("/gateways/{gateway_id}/"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: GetGateway must answer, got {status} with {read}"
        );
        if text(&read, "status") == "READY" {
            return (gateway_id, gateway_url);
        }
        assert!(
            Instant::now() < deadline,
            "setup: the gateway never reached READY, last read {read}"
        );
        tokio::time::sleep(SETTLE_PAUSE).await;
    }
}

/// Add the target `name` carrying `configuration` to `gateway_id`, answering its minted id.
async fn create_target(
    router: &MultiServiceRouter,
    gateway_id: &str,
    name: &str,
    configuration: Value,
) -> String {
    let (status, created) = call(
        router,
        "bedrock-agentcore-control",
        "POST",
        &format!("/gateways/{gateway_id}/targets/"),
        Some(&json!({
            "name": name,
            "targetConfiguration": {"mcp": {"connector": configuration}},
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {name:?}: expected HTTP 202 from CreateGatewayTarget, got {status} with {created}"
    );
    text(&created, "targetId")
}

/// Wait until the target `target_id` leaves the transient `CREATING` status its create owes a
/// transition out of, and answer the status it settled at.
async fn settled_target(router: &MultiServiceRouter, gateway_id: &str, target_id: &str) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, read) = call(
            router,
            "bedrock-agentcore-control",
            "GET",
            &format!("/gateways/{gateway_id}/targets/{target_id}/"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {target_id:?}: GetGatewayTarget must answer, got {status} with {read}"
        );
        let reported = text(&read, "status");
        if reported != "CREATING" {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {target_id:?}: the target never left CREATING, last read {read}"
        );
        tokio::time::sleep(SETTLE_PAUSE).await;
    }
}

/// The `inputSchema` a `Retrieve` tool of a target pinning its knowledge base advertises: the
/// query an agent asks, as `KnowledgeBaseQuery` declares it, and nothing the target pinned.
fn query_only_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "retrievalQuery": {
                "type": "object",
                "properties": {"text": {"type": "string"}},
            },
        },
        "required": ["retrievalQuery"],
    })
}

/// The property a tool advertises for a retrieval configuration the target states in full:
/// the MANAGED search a pre-built connector performs, with the knobs
/// `ManagedSearchConfiguration` declares.
fn managed_search_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "managedSearchConfiguration": {
                "type": "object",
                "properties": {
                    "numberOfResults": {"type": "integer"},
                    "filter": {"type": "object"},
                    "rerankingModelType": {
                        "type": "string",
                        "enum": ["CUSTOM", "MANAGED", "NONE"],
                    },
                    "rerankingConfiguration": {"type": "object"},
                },
            },
        },
    })
}

/// What a `tools/call` on one of the rows below comes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The connected service SERVED the retrieval, so the tool reports its answer.
    Served,
    /// The GATEWAY refused the call on the tool's own advertised schema, before anything was
    /// called: the call carried no value for a member that schema requires.
    Refused,
    /// The connected service ANSWERED without serving, so the tool reports that failure.
    Dependency,
}

/// One target's pinned `parameterValues`, by the knowledge base it names.
fn pins(knowledge_base: &str, retrieval_configuration: Option<Value>) -> Value {
    let mut values = json!({"knowledgeBaseId": knowledge_base});
    if let Some(configuration) = retrieval_configuration {
        values["retrievalConfiguration"] = configuration;
    }
    values
}

/// RULE: a target naming the knowledge-bases connector settles `READY` and its gateway
/// advertises `<targetName>___Retrieve`, whose `inputSchema` is the operation's agent-supplied
/// members minus every one the target's configuration fixes and plus the ones it exposes; and a
/// `tools/call` on that tool IS that operation of that service, made with the values the target
/// stated — so the tool reports the retrieval's own answer over what was ingested into the
/// pinned knowledge base, and, where that service did not serve the call, the dependency's own
/// failure: the exception a failed dependency is named by, then the type its answer stated, the
/// sentence it gave, the status it answered and the service and operation that were called.
///
/// The rows differ along what the target's configuration states: how the tool is selected
/// (provisioned by a per-tool configuration, enabled by name, or neither, which enables every
/// tool the connector provides), what it states beside the knowledge base, which of the
/// parameters it carries it exposes to the agent, and which knowledge base it pins — the one
/// this suite ingested into, one nothing holds, and one whose search asks for a reranking by a
/// model the configuration never named.
#[tokio::test]
async fn a_knowledge_base_connector_target_serves_the_retrieve_tool_it_is_pinned_to() {
    let router = router();
    let knowledge_base = active_knowledge_base(&router, "kb-connector").await;
    ingested_passage(&router, &knowledge_base).await;
    let (gateway_id, gateway_url) = ready_gateway(&router, "kbgateway").await;

    // (case, target name, the connector configuration, the schema its tool advertises, what a
    // call of that tool comes to)
    let rows: Vec<(&str, &str, Value, Value, Outcome)> = vec![
        (
            "a per-tool configuration pinning the knowledge base",
            "pinned",
            json!({
                "source": {"connectorId": CONNECTOR_ID},
                "configurations": [{
                    "name": "Retrieve",
                    "parameterValues": pins(&knowledge_base, None),
                }],
            }),
            query_only_schema(),
            Outcome::Served,
        ),
        (
            "the tool enabled by name beside the pin",
            "enabled",
            json!({
                "source": {"connectorId": CONNECTOR_ID},
                "enabled": ["Retrieve"],
                "configurations": [{
                    "name": "Retrieve",
                    "description": "ask the maintenance manual",
                    "parameterValues": pins(&knowledge_base, None),
                }],
            }),
            query_only_schema(),
            Outcome::Served,
        ),
        (
            "a configuration stating how the search runs as well",
            "configured",
            json!({
                "source": {"connectorId": CONNECTOR_ID},
                "configurations": [{
                    "name": "Retrieve",
                    "parameterValues": pins(
                        &knowledge_base,
                        Some(json!({"managedSearchConfiguration": {"numberOfResults": 3}})),
                    ),
                }],
            }),
            json!({
                "type": "object",
                "properties": {
                    "retrievalQuery": {
                        "type": "object",
                        "properties": {"text": {"type": "string"}},
                    },
                    "retrievalConfiguration": managed_search_schema(),
                },
                "required": ["retrievalQuery"],
            }),
            Outcome::Served,
        ),
        (
            "a parameter the configuration exposes to the agent, and only that one",
            "tuned",
            json!({
                "source": {"connectorId": CONNECTOR_ID},
                "configurations": [{
                    "name": "Retrieve",
                    "parameterValues": pins(&knowledge_base, None),
                    "parameterOverrides": [{
                        "path": "/retrievalConfiguration/managedSearchConfiguration/numberOfResults",
                        "description": "How many passages to return",
                        "visible": true,
                    }],
                }],
            }),
            json!({
                "type": "object",
                "properties": {
                    "retrievalQuery": {
                        "type": "object",
                        "properties": {"text": {"type": "string"}},
                    },
                    "retrievalConfiguration": {
                        "type": "object",
                        "properties": {
                            "managedSearchConfiguration": {
                                "type": "object",
                                "properties": {
                                    "numberOfResults": {
                                        "type": "integer",
                                        "description": "How many passages to return",
                                    },
                                },
                            },
                        },
                    },
                },
                "required": ["retrievalQuery"],
            }),
            Outcome::Served,
        ),
        (
            "no selection and no pin at all, which enables every tool the connector provides \
             and advertises every member an agent supplies",
            "everything",
            json!({"source": {"connectorId": CONNECTOR_ID}}),
            json!({
                "type": "object",
                "properties": {
                    "knowledgeBaseId": {"type": "string"},
                    "retrievalQuery": {
                        "type": "object",
                        "properties": {"text": {"type": "string"}},
                    },
                },
                "required": ["knowledgeBaseId", "retrievalQuery"],
            }),
            // A call of it below carries no knowledge base of its own, which that schema
            // requires, so the gateway refuses the call rather than making one.
            Outcome::Refused,
        ),
        (
            "a knowledge base nothing holds",
            "absent",
            json!({
                "source": {"connectorId": CONNECTOR_ID},
                "configurations": [{
                    "name": "Retrieve",
                    "parameterValues": pins(ABSENT_KNOWLEDGE_BASE, None),
                }],
            }),
            query_only_schema(),
            Outcome::Dependency,
        ),
        (
            "a managed search reranked by a model nothing configured",
            "reranked",
            json!({
                "source": {"connectorId": CONNECTOR_ID},
                "configurations": [{
                    "name": "Retrieve",
                    "parameterValues": pins(
                        &knowledge_base,
                        Some(json!({
                            "managedSearchConfiguration": {"rerankingModelType": "CUSTOM"},
                        })),
                    ),
                }],
            }),
            json!({
                "type": "object",
                "properties": {
                    "retrievalQuery": {
                        "type": "object",
                        "properties": {"text": {"type": "string"}},
                    },
                    "retrievalConfiguration": managed_search_schema(),
                },
                "required": ["retrievalQuery"],
            }),
            Outcome::Dependency,
        ),
    ];

    // Every target is created first and waited for afterwards: each one's transition out of
    // `CREATING` is owed by the clock, so they come due together rather than one after another.
    let mut created = Vec::new();
    for (_, name, configuration, _, _) in &rows {
        created.push(create_target(&router, &gateway_id, name, configuration.clone()).await);
    }
    for ((case, name, _, _, _), target_id) in rows.iter().zip(&created) {
        let settled = settled_target(&router, &gateway_id, target_id).await;
        assert_eq!(
            settled, "READY",
            "case {case:?}: the target {name:?} must settle READY, got {settled:?}"
        );
    }

    let (status, listed) = mcp(
        &router,
        &gateway_url,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}}),
    )
    .await;
    assert_eq!(
        status, 200,
        "the published endpoint must serve tools/list, got {status} with {listed}"
    );
    let advertised = listed["result"]["tools"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    for (case, name, _, expected, _) in &rows {
        let qualified = format!("{name}___Retrieve");
        let tool = advertised
            .iter()
            .find(|tool| text(tool, "name") == qualified)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected {qualified:?} to be advertised, got {advertised:?}")
            });
        assert_eq!(
            &tool["inputSchema"], expected,
            "case {case:?}: expected the schema {expected}, got {}",
            tool["inputSchema"]
        );
    }

    // The description a configuration states for its tool is the tool's, and a tool no
    // configuration describes carries none — MCP leaves it optional.
    let described = advertised
        .iter()
        .find(|tool| text(tool, "name") == "enabled___Retrieve")
        .expect("the described target's tool is advertised");
    assert_eq!(
        described["description"],
        json!("ask the maintenance manual"),
        "case \"a described tool\": got {described}"
    );
    let undescribed = advertised
        .iter()
        .find(|tool| text(tool, "name") == "pinned___Retrieve")
        .expect("the pinned target's tool is advertised");
    assert_eq!(
        undescribed.get("description"),
        None,
        "case \"a tool the configuration describes nowhere\": got {undescribed}"
    );

    for (case, name, _, _, outcome) in &rows {
        let qualified = format!("{name}___Retrieve");
        let (status, called) = mcp(
            &router,
            &gateway_url,
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": qualified,
                    "arguments": {"retrievalQuery": {"text": QUESTION}},
                },
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the JSON-RPC exchange must succeed, got {status} with {called}"
        );
        let result = &called["result"];
        let served = *outcome == Outcome::Served;
        assert_eq!(
            result["isError"],
            json!(!served),
            "case {case:?}: expected isError={}, got {result}",
            !served
        );
        let reported = text(&result["content"][0], "text");
        match outcome {
            Outcome::Served => {
                // The answer is the retrieval's own: the passage really ingested into the
                // pinned knowledge base, in the response document that operation answers with.
                let answer: Value = serde_json::from_str(&reported).unwrap_or_else(|error| {
                    panic!(
                        "case {case:?}: expected the retrieval's answer, got {error} for {reported}"
                    )
                });
                let passages: Vec<String> = answer["retrievalResults"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|found| {
                        found["content"]["text"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string()
                    })
                    .collect();
                assert!(
                    passages.iter().any(|found| found.contains("P-12")),
                    "case {case:?}: expected the ingested passage to be retrieved, got \
                     {passages:?}"
                );
            }
            Outcome::Refused => {
                // The gateway refused the call on the tool's OWN advertised schema, so the
                // member it requires is named and no dependency was called at all.
                assert!(
                    reported.contains("knowledgeBaseId")
                        && !reported.contains(DEPENDENCY_FAILED),
                    "case {case:?}: expected the gateway's own refusal naming the member it \
                     requires, got {reported}"
                );
            }
            Outcome::Dependency => {
                // A call the service did not serve is the dependency's own failure, as the
                // document a client reads it out of.
                let (named, detail) = reported
                    .split_once(DEPENDENCY_FAILED_SEPARATOR)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected a dependency failure, got {reported}")
                    });
                assert_eq!(
                    named, DEPENDENCY_FAILED,
                    "case {case:?}: expected the failed dependency to be named, got {reported}"
                );
                let carried: Value = serde_json::from_str(detail).unwrap_or_else(|error| {
                    panic!(
                        "case {case:?}: expected the failure as a document, got {error} for \
                         {detail}"
                    )
                });
                assert_eq!(
                    (
                        carried["service"].clone(),
                        carried["operation"].clone(),
                        carried.get("errorMessage").is_some(),
                    ),
                    (json!("bedrock"), json!("Retrieve"), true),
                    "case {case:?}: expected the called service and operation to be named, got \
                     {carried}"
                );
                assert!(
                    carried["statusCode"]
                        .as_u64()
                        .is_some_and(|status| (400..500).contains(&status)),
                    "case {case:?}: expected the status the service answered, got {carried}"
                );
            }
        }
        // Nothing of a failed call is reported as a result: a tool error carries no retrieval
        // at all.
        assert!(
            served || !reported.contains("retrievalResults"),
            "case {case:?}: a failed call reports no retrieval, got {reported}"
        );
    }
}
