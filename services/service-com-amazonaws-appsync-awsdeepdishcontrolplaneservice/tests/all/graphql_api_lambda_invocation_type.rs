// SPDX-License-Identifier: CC0-1.0

//! WHICH invocation of an `AWS_LAMBDA` data source's function a resolver's request object asks
//! for — driven over the API's own published `GRAPHQL` endpoint.
//!
//! The rule these rows assert, one level above the recorded case (one resolver whose request
//! object states `invocationType: "Event"`):
//!
//! > A Lambda data source's request object names the invocation that is made: its `operation`
//! > is `Invoke` or `BatchInvoke`, and its `invocationType` is `RequestResponse` (the default,
//! > which "keeps the connection open until the function returns a response") or `Event`
//! > ("invoke the function asynchronously"). A `RequestResponse` invocation is WAITED on, so
//! > whatever that invocation came to decides the field — the value the function returned, and
//! > the failure of an invocation that answered nothing. An `Event` invocation is fire and
//! > forget, so NOTHING it came to decides anything: the field resolves to null and reports no
//! > error at all, batched or not. And a value outside either member's own set is a request
//! > object the data source cannot act on: nothing is invoked for it, the field resolves to
//! > nothing, and the one error reported is the fault of the half that produced that object —
//! > the mapping template's, here.
//!
//! What tells a WAITED-ON invocation from a fire-and-forget one here is the error: this emulator
//! mounts no Lambda in this target, so an invocation that is waited on answers nothing and the
//! field reports that failure under the class AppSync classifies an unmakeable invocation by
//! (the sibling suite `graphql_api_lambda_unmakeable_invocation_class` states that rule), while
//! a fire-and-forget invocation reports nothing whatever it came to. So each row's error — its
//! presence, its class and its sentence — is what says which invocation was made.
//!
//! The rows span what the rule generalises over: the invocation type absent (the default),
//! stated as the synchronous one, stated as the fire-and-forget one, the fire-and-forget one
//! under a resolver that MERGES its sibling resolutions, an operation whose casing is not the
//! modelled value's, and two invocation types outside the set
//! (`smithy_query(query="shape", shape="InvokeType")` states that set).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api_data_plane::appsync;
use crate::graphql_api_mapping_template_resolvers::{
    emulator, install_schema, post_graphql, GraphqlApi,
};

/// The `errorType` AppSync reports for an invocation of a Lambda data source that could not be
/// made, and the sentence this emulator states for one nothing served. The service's own copies
/// are `service::graphql_api::execution::LAMBDA_INVOCATION_ERROR_TYPE` and
/// `service::graphql_api::lambda::NO_LAMBDA`.
const INVOCATION_ERROR_TYPE: &str = "Lambda:IllegalArgument";
const NOTHING_SERVED_IT: &str = "No AWS Lambda is mounted in this emulator, so the data \
                                 source's function was not invoked.";

/// The `errorType` AppSync reports for a request object a MAPPING TEMPLATE rendered that its
/// data source cannot act on: the fault is that template's. The service's own copy is
/// `service::graphql_api::execution::MAPPING_TEMPLATE_ERROR_TYPE`.
const MAPPING_TEMPLATE_ERROR_TYPE: &str = "MappingTemplate";

/// The data source every resolver of this suite resolves against, the function ARN it is
/// configured with and the service role it is accessed under. No IAM is mounted beside this
/// service here, so nothing is held about that role and nothing is withheld from the
/// invocation.
const SOURCE: &str = "handler";
const FUNCTION_ARN: &str = "arn:aws:lambda:us-west-2:000000000000:function:appsync-invocation";
const SERVICE_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/appsync-invocation";

/// The schema every case selects a field of: one field per row, so each row has a resolver of
/// its own.
const SCHEMA: &str = "schema { query: Query }\n\
                      \n\
                      type Query {\n  plain: String\n  sync: String\n  fired: String\n  \
                      firedBatch: String\n  lowered: String\n  dryrun: String\n  odd: String\n}\n";

/// One row: what a failing assertion calls it, the field it resolves, the `operation` and the
/// `invocationType` its request object states, the maximum batching size its resolver
/// configures, and the one error the field must report — `None` for a row that must report
/// none at all.
struct Row {
    case: &'static str,
    field: &'static str,
    operation: &'static str,
    invocation_type: Option<&'static str>,
    max_batch_size: i32,
    error: Option<(&'static str, &'static str)>,
}

/// The rows of the rule, which are also what the resolvers are created from.
fn rows() -> [Row; 7] {
    [
        Row {
            case: "a request object naming no invocation type",
            field: "plain",
            operation: "Invoke",
            invocation_type: None,
            max_batch_size: 0,
            error: Some((INVOCATION_ERROR_TYPE, NOTHING_SERVED_IT)),
        },
        Row {
            case: "the synchronous invocation type, stated",
            field: "sync",
            operation: "Invoke",
            invocation_type: Some("RequestResponse"),
            max_batch_size: 0,
            error: Some((INVOCATION_ERROR_TYPE, NOTHING_SERVED_IT)),
        },
        Row {
            case: "the fire-and-forget invocation type",
            field: "fired",
            operation: "Invoke",
            invocation_type: Some("Event"),
            max_batch_size: 0,
            error: None,
        },
        Row {
            case: "the fire-and-forget invocation type under a batching size",
            field: "firedBatch",
            operation: "BatchInvoke",
            invocation_type: Some("Event"),
            max_batch_size: 2,
            error: None,
        },
        Row {
            case: "an operation whose casing is not the modelled value's",
            field: "lowered",
            operation: "invoke",
            invocation_type: None,
            max_batch_size: 0,
            error: Some((
                MAPPING_TEMPLATE_ERROR_TYPE,
                "Unsupported operation 'invoke'.",
            )),
        },
        Row {
            case: "an invocation type outside the set",
            field: "dryrun",
            operation: "Invoke",
            invocation_type: Some("DryRun"),
            max_batch_size: 0,
            error: Some((
                MAPPING_TEMPLATE_ERROR_TYPE,
                "Unsupported invocation type 'DryRun'.",
            )),
        },
        Row {
            case: "another invocation type outside the set",
            field: "odd",
            operation: "Invoke",
            invocation_type: Some("Async"),
            max_batch_size: 0,
            error: Some((
                MAPPING_TEMPLATE_ERROR_TYPE,
                "Unsupported invocation type 'Async'.",
            )),
        },
    ]
}

/// RULE: the request object decides the invocation — a waited-on one reports what it came to,
/// the fire-and-forget one reports nothing at all, and a value outside either member's set is
/// refused before anything is invoked.
#[tokio::test]
async fn a_lambda_requests_invocation_type_decides_what_the_field_reports() {
    let router = emulator();
    let api = create_api(&router).await;
    for row in &rows() {
        let case = row.case;
        let (status, answered) = post_graphql(
            case,
            &api,
            &json!({"query": format!("{{ {} }}", row.field)}),
            &[("x-api-key", api.api_key.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the endpoint must answer 200, got {status} {answered}"
        );
        // Every row resolves its field to nothing — no function answered one — so what each row
        // is about is the error beside it.
        assert_eq!(
            answered["data"],
            json!({row.field: Value::Null}),
            "case {case:?}: expected the field to resolve to nothing, got {answered}"
        );
        let errors = reported_errors(&answered);
        match row.error {
            None => assert!(
                errors.is_empty(),
                "case {case:?}: expected no error at all, got {errors:?}"
            ),
            Some((error_type, sentence)) => {
                assert_eq!(
                    errors.len(),
                    1,
                    "case {case:?}: expected exactly one error, got {errors:?}"
                );
                let (reported, message) = &errors[0];
                assert_eq!(
                    reported, error_type,
                    "case {case:?}: expected the errorType {error_type:?}, got {errors:?}"
                );
                assert!(
                    message.contains(sentence),
                    "case {case:?}: expected the error to state {sentence:?}, got {errors:?}"
                );
            }
        }
    }
}

/// The `errors` a result reports, as the pairs `(errorType, message)` each entry states.
fn reported_errors(answered: &Value) -> Vec<(String, String)> {
    answered["errors"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    (
                        entry["errorType"].as_str().unwrap_or_default().to_string(),
                        entry["message"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Create the API every row selects a field of: an `API_KEY` API carrying [`SCHEMA`], the Lambda
/// data source, and one resolver per row — each defined by the request object that row states.
async fn create_api(router: &MultiServiceRouter) -> GraphqlApi {
    let (status, created) = appsync(
        router,
        "POST",
        "/v1/apis",
        Some(json!({"name": "lambda-invocation-type", "authenticationType": "API_KEY"})),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateGraphqlApi must answer 200, got {created}"
    );
    let api = &created["graphqlApi"];
    let api_id = api["apiId"].as_str().unwrap_or_default().to_string();
    let graphql = crate::graphql_api_endpoint_dns_records::published_authority(api, "GRAPHQL");
    let (status, key) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/apikeys"),
        Some(json!({"description": "the suite's key"})),
    )
    .await;
    assert_eq!(status, 200, "setup: CreateApiKey must answer 200, got {key}");
    install_schema(router, &api_id, SCHEMA).await;
    let (status, source) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/datasources"),
        Some(json!({
            "name": SOURCE,
            "type": "AWS_LAMBDA",
            "serviceRoleArn": SERVICE_ROLE_ARN,
            "lambdaConfig": {"lambdaFunctionArn": FUNCTION_ARN},
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateDataSource must answer 200, got {source}"
    );
    for row in &rows() {
        // The request object the row renders, and the response half that reports what the data
        // source answered. That half never names `$ctx.error`, so nothing of it decides a
        // failure and the field reports the one its invocation came to.
        let invocation = row
            .invocation_type
            .map(|named| format!("\"invocationType\": \"{named}\", "))
            .unwrap_or_default();
        let request = format!(
            "{{\"version\": \"2018-05-29\", \"operation\": \"{}\", {invocation}\
             \"payload\": {{\"said\": $util.toJson($ctx.info.fieldName)}}}}",
            row.operation
        );
        let (status, created) = appsync(
            router,
            "POST",
            &format!("/v1/apis/{api_id}/types/Query/resolvers"),
            Some(json!({
                "fieldName": row.field,
                "kind": "UNIT",
                "dataSourceName": SOURCE,
                "maxBatchSize": row.max_batch_size,
                "requestMappingTemplate": request,
                "responseMappingTemplate": "$util.toJson($ctx.result)",
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: CreateResolver for {} must answer 200, got {created}",
            row.field
        );
    }
    GraphqlApi {
        api_id,
        graphql,
        api_key: key["apiKey"]["id"].as_str().unwrap_or_default().to_string(),
    }
}
