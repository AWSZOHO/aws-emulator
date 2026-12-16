// SPDX-License-Identifier: CC0-1.0

//! The MEMBERS one error of a GraphQL result carries, driven over the API's own published
//! endpoint.
//!
//! The rule these rows assert, one level above the recorded case (one field withheld from a
//! caller a Lambda authorizer admitted):
//!
//! > Every error AppSync reports ABOUT THE RESULT — one that names the `path` of the field it
//! > is about — carries the `data` the resolution carried and the `errorInfo` beside it, each
//! > explicitly `null` where there is nothing to report, beside the `path`, the `locations`,
//! > the `message` and the class the error is of. A client reading `errors[0].errorInfo`, which
//! > is the channel a resolver reports its own error detail through, therefore reads a value
//! > rather than a member that is not there, whichever way the field failed.
//!
//! The rows span what the rule generalises over: HOW the field failed (the schema reserving it
//! for another authorization mode, so the refusal is decided before any resolver runs; a
//! resolver refusing the field it is resolving; an error a resolver worded itself; an error it
//! carried detail with; and one appended beside a value that did resolve), the definition form
//! the resolver is written in (`code` and mapping templates), and whether the field resolved to
//! a value at all.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api::LOOPBACK_HOST;
use crate::event_api_data_plane::appsync;
use crate::graphql_api_mapping_template_resolvers::{
    emulator, install_schema, post_graphql, GraphqlApi,
};

/// The `runtime` a resolver defined by `code` names. Source: `AppSyncRuntime`'s own values
/// (`smithy_query(query="shape",shape="AppSyncRuntime,RuntimeName")`).
const RUNTIME: (&str, &str) = ("APPSYNC_JS", "1.0.0");

/// The local data source every resolver of this suite resolves against: `NONE` is "There is no
/// data source", so the request half's own payload is the result.
const DATA_SOURCE: &str = "local";

/// The two authorization modes this suite's API sets up, so its schema can reserve a field for
/// the one a call is NOT of. Source: `AuthenticationType`'s own values
/// (`smithy_query(query="shape",shape="AuthenticationType")`).
const API_KEY_MODE: &str = "API_KEY";
const IAM_MODE: &str = "AWS_IAM";

/// The error AppSync reports for a field the caller may not access; the service's own copies are
/// `service::graphql_api::field_auth::UNAUTHORIZED_FIELD_ERROR_TYPE` and
/// `unauthorized_field_message`.
const UNAUTHORIZED_FIELD_ERROR_TYPE: &str = "Unauthorized";
const UNAUTHORIZED_FIELD: &str = "Not Authorized to access";

/// The sentences the resolvers of this suite word themselves, and the class the detailed one
/// names: template text and code of the suite's own, so what the answer carries is what the
/// resolver stated.
const PLAIN_MESSAGE: &str = "this field failed for a reason of its own";
const DETAILED_MESSAGE: &str = "this field failed and said what it held";
const DETAILED_ERROR_TYPE: &str = "DetailedFailure";
const NOTED_MESSAGE: &str = "noted beside the value";

/// The value the field that DOES resolve answers, which is what proves an appended error is
/// reported beside a value rather than instead of one.
const NOTED_VALUE: &str = "noted-value";

/// The schema this suite's API serves: one field per way a field fails, and the field the
/// schema reserves for the mode the calls are not of.
const SCHEMA: &str = "schema { query: Query }\n\
                      \n\
                      type Query {\n  withheld: String @aws_iam\n  refused: String\n  \
                      plain: String\n  detailed: String\n  noted: String\n}\n";

/// One row: what a failing assertion calls it, the field it selects, the value that field must
/// resolve to, the members the one reported error must carry, and whether those are ALL of them.
struct Row {
    case: &'static str,
    field: &'static str,
    resolved: Value,
    members: Value,
    whole: bool,
}

/// The sentence a refusal of `field` states, as AppSync words one: the field, and the type that
/// declares it.
fn unauthorized(field: &str) -> String {
    format!("{UNAUTHORIZED_FIELD} {field} on type Query")
}

#[tokio::test]
async fn every_error_about_the_result_carries_its_data_and_its_error_info() {
    let router = emulator();
    let api = create_api(&router).await;
    let rows: &[Row] = &[
        Row {
            case: "a field the schema reserves for another authorization mode",
            field: "withheld",
            resolved: Value::Null,
            members: json!({
                "path": ["withheld"],
                "data": Value::Null,
                "errorType": UNAUTHORIZED_FIELD_ERROR_TYPE,
                "errorInfo": Value::Null,
                "message": unauthorized("withheld"),
            }),
            whole: true,
        },
        Row {
            case: "a resolver that refuses the field it is resolving",
            field: "refused",
            resolved: Value::Null,
            members: json!({
                "path": ["refused"],
                "data": Value::Null,
                "errorType": UNAUTHORIZED_FIELD_ERROR_TYPE,
                "errorInfo": Value::Null,
                "message": unauthorized("refused"),
            }),
            whole: true,
        },
        Row {
            case: "an error a mapping template worded with no detail",
            field: "plain",
            resolved: Value::Null,
            members: json!({
                "path": ["plain"],
                "data": Value::Null,
                "errorInfo": Value::Null,
                "message": PLAIN_MESSAGE,
            }),
            whole: false,
        },
        Row {
            case: "an error a resolver carried its own detail with",
            field: "detailed",
            resolved: Value::Null,
            members: json!({
                "path": ["detailed"],
                "data": {"held": "the value it had"},
                "errorType": DETAILED_ERROR_TYPE,
                "errorInfo": {"reason": "the detail it reported"},
                "message": DETAILED_MESSAGE,
            }),
            whole: false,
        },
        Row {
            case: "an error appended beside the value that did resolve",
            field: "noted",
            resolved: json!(NOTED_VALUE),
            members: json!({
                "path": ["noted"],
                "data": Value::Null,
                "errorInfo": Value::Null,
                "message": NOTED_MESSAGE,
            }),
            whole: false,
        },
    ];
    for row in rows {
        let case = row.case;
        let query = format!("query {{ {} }}", row.field);
        let (status, answered) = post_graphql(
            case,
            &api,
            &json!({"query": query}),
            &[("x-api-key", api.api_key.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a field that did not resolve is a GraphQL result, got {status} \
             and {answered}"
        );
        assert_eq!(
            answered["data"],
            json!({row.field: row.resolved.clone()}),
            "case {case:?}: expected the field to resolve to {}, got {answered}",
            row.resolved
        );
        let errors = answered["errors"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            errors.len(),
            1,
            "case {case:?}: expected exactly one error, got {answered}"
        );
        let entry = errors[0].clone();
        // WHERE in the document the selection was written, counted in the query text this row
        // posted rather than stated as a constant.
        let column = query.find(row.field).unwrap_or_default().saturating_add(1);
        let located = json!([{"line": 1, "column": column, "sourceName": Value::Null}]);
        let mut expected: Map<String, Value> =
            row.members.as_object().cloned().unwrap_or_default();
        expected.insert("locations".to_string(), located);
        if row.whole {
            assert_eq!(
                entry,
                Value::Object(expected.clone()),
                "case {case:?}: expected exactly the error {}, got {entry}",
                Value::Object(expected)
            );
            continue;
        }
        for (name, value) in &expected {
            assert_eq!(
                entry.get(name),
                Some(value),
                "case {case:?}: expected the error's {name} to be {value}, got {entry}"
            );
        }
    }
}

/// Create the API the rows drive: `API_KEY` as its `authenticationType` with `AWS_IAM` as an
/// additional provider, [`SCHEMA`], a `NONE` data source and one resolver per failing field.
async fn create_api(router: &MultiServiceRouter) -> GraphqlApi {
    let (status, created) = appsync(
        router,
        "POST",
        "/v1/apis",
        Some(json!({
            "name": "field-error-envelope",
            "authenticationType": API_KEY_MODE,
            "additionalAuthenticationProviders": [{"authenticationType": IAM_MODE}],
        })),
    )
    .await;
    assert_eq!(status, 200, "CreateGraphqlApi must answer 200, got {created}");
    let api_id = created["graphqlApi"]["apiId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let graphql = crate::graphql_api_endpoint_dns_records::published_authority(
        &created["graphqlApi"],
        "GRAPHQL",
    );
    assert!(
        graphql.starts_with(&format!("{LOOPBACK_HOST}:")),
        "uris.GRAPHQL must be published on an address this emulator serves, got {graphql:?}"
    );
    let (status, key) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/apikeys"),
        Some(json!({"description": "the suite's key"})),
    )
    .await;
    assert_eq!(status, 200, "CreateApiKey must answer 200, got {key}");
    install_schema(router, &api_id, SCHEMA).await;
    let (status, source) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/datasources"),
        Some(json!({"name": DATA_SOURCE, "type": "NONE"})),
    )
    .await;
    assert_eq!(status, 200, "CreateDataSource must answer 200, got {source}");
    // The field the schema reserves for the other mode carries a resolver too, so the row
    // asserts a refusal decided BEFORE any resolver ran rather than the absence of one.
    create_resolver(
        router,
        &api_id,
        "withheld",
        json!({
            "code": "export function request(ctx) { return {payload: 'unreached'}; }\n\
                     export function response(ctx) { return ctx.result; }",
        }),
    )
    .await;
    create_resolver(
        router,
        &api_id,
        "refused",
        json!({
            "code": "import { util } from '@aws-appsync/utils';\n\
                     export function request(ctx) { return {payload: null}; }\n\
                     export function response(ctx) { util.unauthorized(); }",
        }),
    )
    .await;
    create_resolver(
        router,
        &api_id,
        "plain",
        json!({
            "requestMappingTemplate": "{\"version\": \"2017-02-28\", \"payload\": {}}",
            "responseMappingTemplate": format!("$util.error('{PLAIN_MESSAGE}')"),
        }),
    )
    .await;
    create_resolver(
        router,
        &api_id,
        "detailed",
        json!({
            "code": format!(
                "import {{ util }} from '@aws-appsync/utils';\n\
                 export function request(ctx) {{ return {{payload: null}}; }}\n\
                 export function response(ctx) {{\n  \
                 util.error('{DETAILED_MESSAGE}', '{DETAILED_ERROR_TYPE}', \
                 {{held: 'the value it had'}}, {{reason: 'the detail it reported'}});\n}}"
            ),
        }),
    )
    .await;
    create_resolver(
        router,
        &api_id,
        "noted",
        json!({
            "requestMappingTemplate": format!(
                "{{\"version\": \"2017-02-28\", \"payload\": {{\"msg\": \"{NOTED_VALUE}\"}}}}"
            ),
            "responseMappingTemplate": format!(
                "$util.appendError('{NOTED_MESSAGE}')$util.toJson($ctx.result.msg)"
            ),
        }),
    )
    .await;
    GraphqlApi {
        api_id,
        graphql,
        api_key: key["apiKey"]["id"].as_str().unwrap_or_default().to_string(),
    }
}

/// Attach one UNIT resolver to `Query.<field>`, defined by `definition` — either `code` with
/// this suite's runtime or the two mapping templates.
async fn create_resolver(
    router: &MultiServiceRouter,
    api_id: &str,
    field: &str,
    definition: Value,
) {
    let mut request = json!({
        "fieldName": field,
        "kind": "UNIT",
        "dataSourceName": DATA_SOURCE,
    });
    if let Some(members) = definition.as_object() {
        for (name, value) in members {
            request[name] = value.clone();
        }
    }
    if definition.get("code").is_some() {
        request["runtime"] = json!({"name": RUNTIME.0, "runtimeVersion": RUNTIME.1});
    }
    let (status, created) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/types/Query/resolvers"),
        Some(request),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateResolver for {field} must answer 200, got {created}"
    );
}
