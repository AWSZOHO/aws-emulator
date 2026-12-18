// SPDX-License-Identifier: CC0-1.0

//! A resolver whose data source is of the `AMAZON_BEDROCK_RUNTIME` type, driven over the API's
//! own published `GRAPHQL` endpoint with the Amazon Bedrock Runtime mounted on the same engine
//! — so what the field resolves to is what that service itself answered about the inference.
//!
//! The rule these cases assert, one level above the recorded case (one query invoking one
//! model):
//!
//! > A step whose data source is of the `AMAZON_BEDROCK_RUNTIME` type RUNS the inference its
//! > request half asked for on the Bedrock Runtime: the request object's `operation` names the
//! > call (`InvokeModel` or `Converse`), `modelId` the model to run it on and `body` the
//! > payload that call carries, and the result the response half is handed is what the model
//! > answered — including the blocked messaging a guardrail that intervened replaced the
//! > model's output with. A request object this data source cannot act on is refused at the
//! > field, before any inference runs, as an error of the calling code's own class: a field the
//! > named call needs and the object leaves out is "Value for field '$[…]' not found." and an
//! > `operation` outside the two is "Unsupported operation '…'."; a refusal the runtime itself
//! > answered is reported as that service's own error class.
//!
//! The rows span what the rule generalises over: which call the request object names, the form
//! the model is named in (a bare identifier, a foundation-model ARN, a cross-region inference
//! profile id, the `resourceArn` spelling), the family whose native body the call carries
//! (Amazon Nova and Anthropic Claude, whose request and response envelopes differ), how the
//! body is stated (a document and the text of one), which field of the request object is
//! missing, and what the runtime answers for a model it does not hold.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_appsync_awsdeepdishcontrolplaneservice::EmulatedService;
use service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::state as bedrock;
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api_data_plane::appsync;
use crate::graphql_api_mapping_template_resolvers::{try_post_answer, GRAPHQL_PATH};

/// How long a case waits for the clock to perform a schema creation, far past the service's own
/// span, so a loaded machine still reaches it, and how often it looks again.
const CREATION_DEADLINE: Duration = Duration::from_secs(60);
const POLL_SPACING: Duration = Duration::from_millis(50);

/// The `runtime` the resolver of this suite is defined under. Source: `AppSyncRuntime`'s own
/// values (`smithy_query(query="shape",shape="AppSyncRuntime,RuntimeName")`).
const RUNTIME: (&str, &str) = ("APPSYNC_JS", "1.0.0");

/// The schema every API of this suite is created with: one field taking the request object the
/// case drives and answering what the inference came to, as JSON text.
const SCHEMA: &str = "schema { query: Query }\n\
                      \n\
                      type Query {\n  ask(request: AWSJSON!): AWSJSON\n}\n";

/// The resolver attached to that field: its request half returns the request object the case
/// handed it, UNCHANGED, so what each row varies is the request object itself; its response
/// half re-raises whatever went wrong (`ctx.error`) and otherwise answers the model's result.
const RESOLVER_CODE: &str = "export function request(ctx) {\n\
                             return JSON.parse(ctx.args.request);\n\
                             }\n\
                             export function response(ctx) {\n\
                             if (ctx.error) { util.error(ctx.error.message, ctx.error.type); }\n\
                             return ctx.result;\n\
                             }\n";

/// The name of the data source every resolver of this suite resolves against. `DataSource$name`
/// admits only identifier characters (`^[_A-Za-z][_0-9A-Za-z]*$`).
const DATA_SOURCE: &str = "models";

/// The role the data source names, in the shape `serviceRoleArn` carries. IAM holds nothing
/// under it — a data source's service role is routinely provisioned out of band — so it
/// withholds nothing from the inference.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/service-role/appsync-bedrock";

/// The `errorType` of a step whose own request object the data source cannot act on, and the
/// tag the `errorType` of a refusal the runtime ANSWERED carries.
const REQUEST_ERROR_TYPE: &str = "Code";
const ANSWERED_ERROR_TYPE_PREFIX: &str = "BedrockRuntime:";

/// Two models of the runtime's own inventory whose `InvokeModel` request and response envelopes
/// DIFFER: Amazon Nova takes the Converse-shaped body and answers under `output.message`, while
/// Anthropic Claude takes the Messages API's body and answers under `content`.
const NOVA_MODEL: &str = "amazon.nova-lite-v1:0";
const CLAUDE_MODEL: &str = "anthropic.claude-3-haiku-20240307-v1:0";

/// A word a case's guardrail blocks, which nothing else of a request or a completion carries.
const BANNED_WORD: &str = "zephyrine";

/// The guardrail a case names in its own request object, as the control plane minted its id.
const GUARDRAIL_ID: &str = "gr0000000001";

/// What the guardrail of that case answers in place of the model's output.
const BLOCKED_OUTPUT: &str = "This answer was withheld by the account's guardrail.";

/// A router with AppSync and the Amazon Bedrock Runtime over ONE engine: the model inventory the
/// inference is resolved against and the guardrail this account enforces belong to that service.
fn emulator() -> (Arc<engine::InMemoryEngine>, MultiServiceRouter) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    (engine, router)
}

/// One created GraphQL API of this suite: the address its `GRAPHQL` endpoint is served on, and
/// a live API key to present to it.
struct Api {
    graphql: String,
    api_key: String,
}

/// The native `InvokeModel` body of the Amazon Nova request schema, which is the Converse-shaped
/// one (`messages`, with its generation budget under `inferenceConfig`).
fn nova_body(prompt: &str) -> Value {
    json!({
        "messages": [{"role": "user", "content": [{"text": prompt}]}],
        "inferenceConfig": {"maxTokens": 64},
    })
}

/// The native `InvokeModel` body of the Anthropic Claude Messages API, whose own required
/// members are `messages`, `max_tokens` and `anthropic_version`.
fn claude_body(prompt: &str) -> Value {
    json!({
        "anthropic_version": "bedrock-2023-05-31",
        "max_tokens": 64,
        "messages": [{"role": "user", "content": prompt}],
    })
}

#[tokio::test]
async fn every_inference_call_a_request_object_names_is_run_on_the_model_it_names() {
    let (_engine, router) = emulator();
    let api = create_api(&router, "served").await;

    /// One row: what a failing assertion calls it, the request object the field is handed, and
    /// the path into the result the model's own text is carried at — which differs by family and
    /// by call, so a row asserts the envelope its own call answers in.
    struct Row<'a> {
        case: &'a str,
        request: Value,
        text_at: &'a [&'a str],
    }
    /// The Converse-shaped envelope Amazon Nova's `InvokeModel` and every `Converse` call answer
    /// in, and the Messages API envelope Anthropic Claude's `InvokeModel` answers in.
    const CONVERSE_TEXT: &[&str] = &["output", "message", "content", "0", "text"];
    const MESSAGES_TEXT: &[&str] = &["content", "0", "text"];

    let rows: Vec<Row> = vec![
        Row {
            case: "the native call on a bare model identifier",
            request: json!({
                "operation": "InvokeModel",
                "modelId": NOVA_MODEL,
                "body": nova_body("summarise this order"),
            }),
            text_at: CONVERSE_TEXT,
        },
        Row {
            case: "the native call on the same model's foundation-model ARN",
            request: json!({
                "operation": "InvokeModel",
                "modelId": format!("arn:aws:bedrock:us-west-2::foundation-model/{NOVA_MODEL}"),
                "body": nova_body("summarise this order"),
            }),
            text_at: CONVERSE_TEXT,
        },
        Row {
            case: "the native call on a cross-region inference profile id",
            request: json!({
                "operation": "InvokeModel",
                "modelId": format!("us.{NOVA_MODEL}"),
                "body": nova_body("summarise this order"),
            }),
            text_at: CONVERSE_TEXT,
        },
        Row {
            case: "the native call with the model named under resourceArn",
            request: json!({
                "operation": "InvokeModel",
                "resourceArn": format!("arn:aws:bedrock:us-west-2::foundation-model/{NOVA_MODEL}"),
                "body": nova_body("summarise this order"),
            }),
            text_at: CONVERSE_TEXT,
        },
        Row {
            case: "the native call whose body is stated as the TEXT of a document",
            request: json!({
                "operation": "InvokeModel",
                "modelId": NOVA_MODEL,
                "body": nova_body("summarise this order").to_string(),
            }),
            text_at: CONVERSE_TEXT,
        },
        Row {
            case: "the native call on another family, whose request and response envelopes differ",
            request: json!({
                "operation": "InvokeModel",
                "modelId": CLAUDE_MODEL,
                "body": claude_body("summarise this order"),
            }),
            text_at: MESSAGES_TEXT,
        },
        Row {
            case: "the conversation call on a bare model identifier",
            request: json!({
                "operation": "Converse",
                "modelId": NOVA_MODEL,
                "body": {"messages": [{"role": "user", "content": [{"text": "hello"}]}]},
            }),
            text_at: CONVERSE_TEXT,
        },
        Row {
            case: "the conversation call on another family",
            request: json!({
                "operation": "Converse",
                "modelId": CLAUDE_MODEL,
                "body": {
                    "messages": [{"role": "user", "content": [{"text": "hello"}]}],
                    "inferenceConfig": {"maxTokens": 64},
                },
            }),
            text_at: CONVERSE_TEXT,
        },
    ];

    for Row {
        case,
        request,
        text_at,
    } in rows
    {
        let answered = asked(case, &api, &request).await;
        assert!(
            answered.get("errors").is_none(),
            "case {case:?}: the inference must be run, got {answered}"
        );
        let result = result_of(case, &answered);
        let text = at(&result, text_at);
        let text = text.as_str().unwrap_or_default();
        assert!(
            !text.is_empty(),
            "case {case:?}: expected the model's own answer at {text_at:?}, got {result}"
        );
    }
}

#[tokio::test]
async fn a_request_object_this_data_source_cannot_act_on_is_refused_at_the_field() {
    let (_engine, router) = emulator();
    let api = create_api(&router, "refused").await;

    // (case, the request object the field is handed, the sentence the field is refused with)
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "an object that states no operation at all",
            json!({"modelId": NOVA_MODEL, "body": nova_body("hello")}),
            "Value for field '$[operation]' not found.".to_string(),
        ),
        (
            "an operation stated as the empty string",
            json!({"operation": "", "modelId": NOVA_MODEL, "body": nova_body("hello")}),
            "Value for field '$[operation]' not found.".to_string(),
        ),
        (
            "an operation naming a call of another data source's own set",
            json!({"operation": "PutItem", "modelId": NOVA_MODEL, "body": nova_body("hello")}),
            "Unsupported operation 'PutItem'.".to_string(),
        ),
        (
            "an operation naming a served call in another casing",
            json!({"operation": "converse", "modelId": NOVA_MODEL, "body": nova_body("hello")}),
            "Unsupported operation 'converse'.".to_string(),
        ),
        (
            "an object that names no model at all",
            json!({"operation": "InvokeModel", "body": nova_body("hello")}),
            "Value for field '$[modelId]' not found.".to_string(),
        ),
        (
            "an object that carries no body at all",
            json!({"operation": "Converse", "modelId": NOVA_MODEL}),
            "Value for field '$[body]' not found.".to_string(),
        ),
    ];

    for (case, request, sentence) in rows {
        let answered = asked(case, &api, &request).await;
        let error = &answered["errors"][0];
        assert_eq!(
            error["message"].as_str().unwrap_or_default(),
            sentence,
            "case {case:?}: expected {sentence:?}, got {answered}"
        );
        assert_eq!(
            error["errorType"].as_str().unwrap_or_default(),
            REQUEST_ERROR_TYPE,
            "case {case:?}: a request-object fault is of the calling code's own class, got \
             {answered}"
        );
        assert_eq!(
            answered["data"]["ask"],
            Value::Null,
            "case {case:?}: a field that did not resolve carries no value, got {answered}"
        );
    }
}

#[tokio::test]
async fn a_refusal_the_runtime_answered_is_reported_as_that_services_own_class() {
    let (_engine, router) = emulator();
    let api = create_api(&router, "answered").await;

    // (case, the request object the field is handed) — each one the runtime itself refuses: a
    // model its inventory does not hold, a model it holds whose body is not that family's
    // request object, and a guardrail reference addressing no guardrail of this account.
    let rows: Vec<(&str, Value)> = vec![
        (
            "a model the inventory does not hold",
            json!({
                "operation": "InvokeModel",
                "modelId": "nobody.nope-v1",
                "body": nova_body("hello"),
            }),
            ),
        (
            "a body that is not the invoked family's request object",
            json!({
                "operation": "InvokeModel",
                "modelId": CLAUDE_MODEL,
                "body": {"messages": [{"role": "user", "content": "hello"}]},
            }),
        ),
        (
            "a guardrail reference addressing no guardrail of this account",
            json!({
                "operation": "InvokeModel",
                "modelId": NOVA_MODEL,
                "body": nova_body("hello"),
                "guardrailIdentifier": "gr000000notheld",
                "guardrailVersion": "1",
            }),
        ),
    ];

    for (case, request) in rows {
        let answered = asked(case, &api, &request).await;
        let error = &answered["errors"][0];
        let error_type = error["errorType"].as_str().unwrap_or_default();
        assert!(
            error_type.starts_with(ANSWERED_ERROR_TYPE_PREFIX)
                && error_type.len() > ANSWERED_ERROR_TYPE_PREFIX.len(),
            "case {case:?}: expected the runtime's own error class, got {answered}"
        );
        assert!(
            !error["message"].as_str().unwrap_or_default().is_empty(),
            "case {case:?}: expected the sentence the runtime stated, got {answered}"
        );
    }
}

/// RULE (the guardrail the REQUEST OBJECT names): a field whose request object turns a guardrail
/// on is invoked under it, so the field resolves to what that guardrail let through — its
/// withheld messaging where it intervened — beside the assessment it made, which is what resolver
/// code branching on a guardrail's verdict reads.
#[tokio::test]
async fn a_guardrail_the_request_object_names_reaches_the_field_with_its_assessment() {
    let (engine, router) = emulator();
    let api = create_api(&router, "named").await;
    let policies = bedrock::guardrail_registry::GuardrailPolicies {
        blocked_input_messaging: BLOCKED_OUTPUT.to_string(),
        blocked_outputs_messaging: BLOCKED_OUTPUT.to_string(),
        words: vec![bedrock::guardrail_registry::WordEntry {
            text: BANNED_WORD.to_string(),
            sides: bedrock::guardrail_registry::Sides::both(
                bedrock::guardrail_registry::PolicyAction::Block,
            ),
        }],
        ..bedrock::guardrail_registry::GuardrailPolicies::default()
    };
    assert!(
        bedrock::guardrail_registry::publish(
            &*engine,
            bedrock::guardrail_registry::PublishedGuardrail {
                id: GUARDRAIL_ID.to_string(),
                arn: engine::emulator_arn(
                    "bedrock",
                    "us-west-2",
                    &format!("guardrail/{GUARDRAIL_ID}")
                ),
                revisions: std::collections::BTreeMap::from([(
                    bedrock::guardrail_registry::DRAFT_VERSION.to_string(),
                    policies,
                )]),
            },
        ),
        "the guardrail the control plane publishes must reach the runtime's registry"
    );
    let request = |prompt: &str| {
        json!({
            "operation": "InvokeModel",
            "modelId": NOVA_MODEL,
            "body": nova_body(prompt),
            "guardrailIdentifier": GUARDRAIL_ID,
            "guardrailVersion": bedrock::guardrail_registry::DRAFT_VERSION,
        })
    };

    // (case, the prompt the field is asked with, whether the guardrail intervenes on it)
    for (case, prompt, intervened) in [
        ("a prompt the guardrail blocks", BANNED_WORD, true),
        ("a prompt it blocks nothing in", "summarise this order", false),
    ] {
        let answered = asked(case, &api, &request(prompt)).await;
        assert!(
            answered.get("errors").is_none(),
            "case {case:?}: a guarded invocation still resolves the field, got {answered}"
        );
        let result = result_of(case, &answered);
        let action = result
            .get(bedrock::enforced_guardrail::GUARDRAIL_ACTION_FIELD)
            .and_then(Value::as_str)
            .unwrap_or_default();
        let expected = match intervened {
            true => bedrock::enforced_guardrail::ACTION_INTERVENED,
            false => bedrock::enforced_guardrail::ACTION_NONE,
        };
        assert_eq!(
            action, expected,
            "case {case:?}: expected the action {expected:?}, got {result}"
        );
        let text = at(&result, &["output", "message", "content", "0", "text"]);
        let text = text.as_str().unwrap_or_default();
        assert_eq!(
            text == BLOCKED_OUTPUT,
            intervened,
            "case {case:?}: expected the withheld message to be carried={intervened}, got \
             {result}"
        );
        // A field bound to this data source resolves WITH the guardrail's own assessment beside
        // the model's answer, which is what resolver code branching on a guardrail's verdict
        // reads.
        let assessed = at(
            &result,
            &[
                bedrock::invoke_guardrail::TRACE_FIELD,
                "guardrail",
                "input",
                GUARDRAIL_ID,
            ],
        );
        assert!(
            assessed.is_object(),
            "case {case:?}: expected the guardrail's input assessment, got {result}"
        );
    }
}

/// RULE (the part a guardrail decides): what the field resolves to is what the MODEL answered,
/// so a guardrail that intervened on the invocation reaches the field as the messaging it
/// withheld the output behind — the whole point of binding a field to this data source.
#[tokio::test]
async fn a_guardrail_that_intervened_reaches_the_field_with_its_withheld_message() {
    let (engine, router) = emulator();
    let api = create_api(&router, "guarded").await;
    let request = |prompt: &str| {
        json!({
            "operation": "InvokeModel",
            "modelId": NOVA_MODEL,
            "body": nova_body(prompt),
        })
    };

    // Before the account enforces anything, the field carries the model's own answer and no
    // guardrail action at all.
    let unguarded = result_of(
        "no guardrail enforced",
        &asked("no guardrail enforced", &api, &request("summarise this order")).await,
    );
    assert_eq!(
        unguarded.get(bedrock::enforced_guardrail::GUARDRAIL_ACTION_FIELD),
        None,
        "case {:?}: an unguarded invocation reports no action, got {unguarded}",
        "no guardrail enforced"
    );

    bedrock::enforced_guardrail::install(
        &*engine,
        Some(bedrock::enforced_guardrail::EnforcedGuardrail {
            guardrail_id: "gr0000000001".to_string(),
            guardrail_version: "1".to_string(),
            blocked_input_messaging: BLOCKED_OUTPUT.to_string(),
            blocked_outputs_messaging: BLOCKED_OUTPUT.to_string(),
            words: vec![bedrock::enforced_guardrail::BlockedWord::new(
                BANNED_WORD.to_string(),
                None,
                None,
                None,
                None,
            )],
            managed_word_lists: Vec::new(),
            content_filters: Vec::new(),
            included_models: vec![bedrock::enforced_guardrail::ALL_MODELS.to_string()],
            excluded_models: Vec::new(),
            system_guarded_selectively: false,
            messages_guarded_selectively: false,
        }),
    );

    // (case, the prompt the field is asked with, whether the guardrail intervenes on it)
    for (case, prompt, intervened) in [
        ("a prompt the guardrail blocks", BANNED_WORD, true),
        ("a prompt it blocks nothing in", "summarise this order", false),
    ] {
        let answered = asked(case, &api, &request(prompt)).await;
        assert!(
            answered.get("errors").is_none(),
            "case {case:?}: a guarded invocation still resolves the field, got {answered}"
        );
        let result = result_of(case, &answered);
        let action = result
            .get(bedrock::enforced_guardrail::GUARDRAIL_ACTION_FIELD)
            .and_then(Value::as_str)
            .unwrap_or_default();
        let expected = match intervened {
            true => bedrock::enforced_guardrail::ACTION_INTERVENED,
            false => bedrock::enforced_guardrail::ACTION_NONE,
        };
        assert_eq!(
            action, expected,
            "case {case:?}: expected the action {expected:?}, got {result}"
        );
        let text = at(&result, &["output", "message", "content", "0", "text"]);
        let text = text.as_str().unwrap_or_default();
        assert_eq!(
            text == BLOCKED_OUTPUT,
            intervened,
            "case {case:?}: expected the withheld message to be carried={intervened}, got \
             {result}"
        );
    }
}

/// The value at `path` of `document`, where a numeric segment indexes a list: the result of one
/// family's envelope read without writing the walk out per row.
fn at(document: &Value, path: &[&str]) -> Value {
    let mut walked = document.clone();
    for segment in path {
        walked = match segment.parse::<usize>() {
            Ok(index) => walked.get(index).cloned().unwrap_or(Value::Null),
            Err(_) => walked.get(*segment).cloned().unwrap_or(Value::Null),
        };
    }
    walked
}

/// The result the field answered, parsed out of the JSON TEXT an `AWSJSON` field carries it as
/// ("a JSON string. Any valid JSON construct is automatically parsed and loaded").
fn result_of(case: &str, answered: &Value) -> Value {
    let carried = answered["data"]["ask"].as_str().unwrap_or_else(|| {
        panic!("case {case:?}: the field must answer the model's result, got {answered}")
    });
    serde_json::from_str(carried).unwrap_or_else(|_| {
        panic!("case {case:?}: the field's own JSON text must parse, got {carried:?}")
    })
}

/// Drive one request object through the field, over the API's published endpoint as a client
/// does, and answer the whole GraphQL document.
async fn asked(case: &str, api: &Api, request: &Value) -> Value {
    let document = json!({
        "query": "query Ask($request: AWSJSON!) { ask(request: $request) }",
        "variables": {"request": request.to_string()},
    });
    let (status, _, answered) = try_post_answer(
        case,
        &api.graphql,
        GRAPHQL_PATH,
        "POST",
        &document,
        &[("x-api-key", api.api_key.as_str())],
    )
    .await
    .unwrap_or_else(|| {
        panic!(
            "case {case:?}: the published GraphQL endpoint {:?} must answer this request",
            api.graphql
        )
    });
    assert_eq!(
        status, 200,
        "case {case:?}: a GraphQL request is answered 200, got {status} and {answered}"
    );
    answered
}

/// Create one API of this suite: an `API_KEY` API carrying [`SCHEMA`], a data source of the
/// `AMAZON_BEDROCK_RUNTIME` type and the one resolver that drives it.
async fn create_api(router: &MultiServiceRouter, name: &str) -> Api {
    let (status, created) = appsync(
        router,
        "POST",
        "/v1/apis",
        Some(json!({
            "name": format!("bedrock-{name}"),
            "authenticationType": "API_KEY",
        })),
    )
    .await;
    assert_eq!(status, 200, "CreateGraphqlApi must answer 200, got {created}");
    let api_id = created["graphqlApi"]["apiId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let graphql =
        crate::graphql_api_endpoint_dns_records::published_authority(&created["graphqlApi"], "GRAPHQL");
    let (status, key) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/apikeys"),
        Some(json!({"description": "the suite's key"})),
    )
    .await;
    assert_eq!(status, 200, "CreateApiKey must answer 200, got {key}");
    create_schema(router, &api_id).await;
    let (status, data_source) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/datasources"),
        Some(json!({
            "name": DATA_SOURCE,
            "type": "AMAZON_BEDROCK_RUNTIME",
            "serviceRoleArn": ROLE_ARN,
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateDataSource must answer 200, got {data_source}"
    );
    let (status, resolver) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/types/Query/resolvers"),
        Some(json!({
            "fieldName": "ask",
            "kind": "UNIT",
            "dataSourceName": DATA_SOURCE,
            "code": RESOLVER_CODE,
            "runtime": {"name": RUNTIME.0, "runtimeVersion": RUNTIME.1},
        })),
    )
    .await;
    assert_eq!(status, 200, "CreateResolver must answer 200, got {resolver}");
    Api {
        graphql,
        api_key: key["apiKey"]["id"].as_str().unwrap_or_default().to_string(),
    }
}

/// Install [`SCHEMA`] on `api_id`, waiting for the clock to perform the creation.
async fn create_schema(router: &MultiServiceRouter, api_id: &str) {
    use base64::Engine as _;
    let definition = base64::engine::general_purpose::STANDARD.encode(SCHEMA);
    let (status, started) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/schemacreation"),
        Some(json!({"definition": definition})),
    )
    .await;
    assert_eq!(
        status, 200,
        "StartSchemaCreation must answer 200, got {started}"
    );
    let deadline = tokio::time::Instant::now() + CREATION_DEADLINE;
    loop {
        let (status, settled) = appsync(
            router,
            "GET",
            &format!("/v1/apis/{api_id}/schemacreation"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "GetSchemaCreationStatus must answer 200, got {settled}"
        );
        if settled["status"].as_str() == Some("SUCCESS") {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the schema creation must be performed, got {settled}"
        );
        tokio::time::sleep(POLL_SPACING).await;
    }
}
