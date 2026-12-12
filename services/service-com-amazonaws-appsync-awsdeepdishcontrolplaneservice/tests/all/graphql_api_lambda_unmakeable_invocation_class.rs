// SPDX-License-Identifier: CC0-1.0

//! What a client reads when a field resolved by an `AWS_LAMBDA` data source got NO ANSWER from
//! its function — driven over the API's own published `GRAPHQL` endpoint.
//!
//! The rule these rows assert, one level above the recorded case (a data source whose
//! `lambdaFunctionArn` names a function that does not exist yet):
//!
//! > A step bound to such a data source whose invocation produced no answer from the function
//! > resolves its field to NOTHING and is reported inside a `200` answer as ONE error of that
//! > field's own path which CARRIES A CLASS: the `errorType` AppSync classifies an invocation
//! > of a Lambda data source it could not make under, beside the sentence stating what went
//! > wrong, the `path` of the field and the `locations` of its selection. That class is never
//! > absent, so a client branching on `errorType` tells such a failure from an authorization
//! > denial or a mapping-template fault without matching on the sentence.
//!
//! The rows span what the rule generalises over: WHY no answer exists (nothing in this emulator
//! served the invocation at all, and a configured value that names no function to invoke), the
//! STEP the invocation was made from (a Direct Lambda resolver, a resolver defined by mapping
//! templates, and a function of a PIPELINE resolver), and the batching form (one event, and a
//! resolver configuring a maximum batching size, whose invocation carries a list).
//!
//! The sentence of each failure is this emulator's own — there is no AWS wording for an
//! invocation nothing served — so what the rows pin about it is that it states which failure it
//! is; the CLASS beside it is AppSync's.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api_data_plane::appsync;
use crate::graphql_api_mapping_template_resolvers::{
    emulator, install_schema, post_graphql, GraphqlApi,
};

/// The `errorType` AppSync reports for an invocation of a Lambda data source that could not be
/// made. The service's own copy is
/// `service::graphql_api::execution::LAMBDA_INVOCATION_ERROR_TYPE`.
const INVOCATION_ERROR_TYPE: &str = "Lambda:IllegalArgument";

/// The two `AWS_LAMBDA` data sources of this suite: the one whose `lambdaFunctionArn` IS a
/// function ARN — so the invocation is attempted and reaches nothing, this emulator mounting no
/// Lambda — and the one whose configured value names no function at all, so there is nothing to
/// attempt.
const SOURCE: &str = "handler";
const UNADDRESSED_SOURCE: &str = "handlerUnaddressed";

/// The function ARN [`SOURCE`] is configured with, and the value [`UNADDRESSED_SOURCE`] carries
/// instead — a name rather than an ARN, which addresses no Lambda endpoint.
const FUNCTION_ARN: &str = "arn:aws:lambda:us-west-2:000000000000:function:appsync-unmakeable";
const NOT_A_FUNCTION_VALUE: &str = "appsync-unmakeable";

/// The service role both data sources are accessed under (`DataSource$serviceRoleArn`, which a
/// Lambda data source requires). No IAM is mounted beside this service here, so nothing is held
/// about that role and nothing is withheld from the invocation — a service role is routinely
/// provisioned out of band, and what these rows are about is the invocation itself.
const SERVICE_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/appsync-unmakeable";

/// The sentences the two failures state. The service's own copies are
/// `service::graphql_api::lambda::NO_LAMBDA` and
/// `service::graphql_api::execution::NOT_A_FUNCTION`.
const NOTHING_SERVED_IT: &str = "No AWS Lambda is mounted in this emulator, so the data \
                                 source's function was not invoked.";
const NAMES_NO_FUNCTION: &str = "This data source's lambdaFunctionArn names no Lambda function:";

/// The `functionVersion` a pipeline function defined in templates carries: "the only supported
/// value is 2018-05-29" (`CreateFunction$functionVersion`).
const FUNCTION_VERSION: &str = "2018-05-29";

/// The one function of the pipeline resolver, which is what prefixes the error that step
/// reports.
const PIPELINE_FUNCTION: &str = "invoker";

/// The schema every case selects a field of: one field per step form the rows drive.
const SCHEMA: &str = "schema { query: Query }\n\
                      \n\
                      type Query {\n  direct: String\n  templated: String\n  \
                      batched: String\n  piped: String\n  unaddressed: String\n}\n";

/// One row: what a failing assertion calls it, the field the document selects, and the sentence
/// the error of that field must state.
type Row = (&'static str, &'static str, &'static str);

#[tokio::test]
async fn an_invocation_that_answered_nothing_is_reported_under_the_lambda_invocation_class() {
    let router = emulator();
    let api = create_api(&router).await;
    // The rows differ along the step the invocation was made from, the batching form, and why
    // the invocation produced no answer.
    let cases: [Row; 5] = [
        ("a Direct Lambda resolver", "direct", NOTHING_SERVED_IT),
        (
            "a resolver defined by mapping templates",
            "templated",
            NOTHING_SERVED_IT,
        ),
        (
            "a resolver configuring a maximum batching size",
            "batched",
            NOTHING_SERVED_IT,
        ),
        ("a function of a pipeline resolver", "piped", NOTHING_SERVED_IT),
        (
            "a data source naming no function to invoke",
            "unaddressed",
            NAMES_NO_FUNCTION,
        ),
    ];
    for (case, field, sentence) in cases {
        let (status, answered) = post_graphql(
            case,
            &api,
            &json!({"query": format!("{{ {field} }}")}),
            &[("x-api-key", api.api_key.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the endpoint must answer 200, got {status} {answered}"
        );
        assert_eq!(
            answered["data"][field],
            Value::Null,
            "case {case:?}: the field must resolve to nothing, got {answered}"
        );
        let reported = answered["errors"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: expected exactly one error of the field, got {answered}"
        );
        let error = &reported[0];
        assert_eq!(
            error["errorType"].as_str(),
            Some(INVOCATION_ERROR_TYPE),
            "case {case:?}: expected the errorType {INVOCATION_ERROR_TYPE:?}, got {error}"
        );
        assert_eq!(
            error["path"],
            json!([field]),
            "case {case:?}: expected the error of the field's own path, got {error}"
        );
        let message = error["message"].as_str().unwrap_or_default();
        assert!(
            message.contains(sentence),
            "case {case:?}: expected a message stating {sentence:?}, got {error}"
        );
        assert!(
            error["locations"]
                .as_array()
                .is_some_and(|locations| !locations.is_empty()),
            "case {case:?}: expected the locations of the selection, got {error}"
        );
    }
}

/// Create the API every row selects a field of: an `API_KEY` API carrying [`SCHEMA`], the two
/// Lambda data sources, and one resolver per step form.
async fn create_api(router: &MultiServiceRouter) -> GraphqlApi {
    let (status, created) = appsync(
        router,
        "POST",
        "/v1/apis",
        Some(json!({"name": "lambda-unmakeable", "authenticationType": "API_KEY"})),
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
    for (name, configured) in [
        (SOURCE, FUNCTION_ARN),
        (UNADDRESSED_SOURCE, NOT_A_FUNCTION_VALUE),
    ] {
        let (status, source) = appsync(
            router,
            "POST",
            &format!("/v1/apis/{api_id}/datasources"),
            Some(json!({
                "name": name,
                "type": "AWS_LAMBDA",
                "serviceRoleArn": SERVICE_ROLE_ARN,
                "lambdaConfig": {"lambdaFunctionArn": configured},
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: CreateDataSource {name} must answer 200, got {source}"
        );
    }
    create_resolvers(router, &api_id).await;
    GraphqlApi {
        api_id,
        graphql,
        api_key: key["apiKey"]["id"].as_str().unwrap_or_default().to_string(),
    }
}

/// Attach one resolver per field: two Direct Lambda resolvers (one of them batched), one
/// defined by mapping templates, one over the data source that names no function, and one
/// PIPELINE resolver whose single function resolves against the same data source.
async fn create_resolvers(router: &MultiServiceRouter, api_id: &str) {
    // The request object a resolver of a Lambda data source renders: the `Invoke` operation and
    // the event the function is handed as its `payload`.
    let request_template =
        "{\"version\": \"2017-02-28\", \"operation\": \"Invoke\", \
         \"payload\": {\"said\": $util.toJson($ctx.info.fieldName)}}";
    // The response half of every templated step here never names `$ctx.error`, so nothing of it
    // decides the failure and the field reports it.
    let response_template = "$util.toJson($ctx.result)";
    let unit: &[(&str, &str, Option<&str>, i32)] = &[
        ("direct", SOURCE, None, 0),
        ("templated", SOURCE, Some(request_template), 0),
        ("batched", SOURCE, None, 2),
        ("unaddressed", UNADDRESSED_SOURCE, None, 0),
    ];
    for (field, source, request, max_batch_size) in unit {
        let mut body = json!({
            "fieldName": field,
            "kind": "UNIT",
            "dataSourceName": source,
            "maxBatchSize": max_batch_size,
        });
        if let Some(request) = request {
            body["requestMappingTemplate"] = json!(request);
            body["responseMappingTemplate"] = json!(response_template);
        }
        let (status, created) = appsync(
            router,
            "POST",
            &format!("/v1/apis/{api_id}/types/Query/resolvers"),
            Some(body),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: CreateResolver for {field} must answer 200, got {created}"
        );
    }
    let (status, function) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/functions"),
        Some(json!({
            "name": PIPELINE_FUNCTION,
            "dataSourceName": SOURCE,
            "functionVersion": FUNCTION_VERSION,
            "requestMappingTemplate": request_template,
            "responseMappingTemplate": response_template,
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateFunction must answer 200, got {function}"
    );
    let function_id = function["functionConfiguration"]["functionId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let (status, created) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/types/Query/resolvers"),
        Some(json!({
            "fieldName": "piped",
            "kind": "PIPELINE",
            "pipelineConfig": {"functions": [function_id]},
            "requestMappingTemplate": "{}",
            "responseMappingTemplate": "$util.toJson($ctx.prev.result)",
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateResolver for the piped field must answer 200, got {created}"
    );
}
