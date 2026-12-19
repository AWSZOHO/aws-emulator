// SPDX-License-Identifier: CC0-1.0

//! What a response field a resolver states with NO value does to the HTTP answer, driven over
//! the address the API publishes.
//!
//! The rule these cases assert, one level above the recorded case (a response handler setting
//! one header to `null`):
//!
//! > A response field a resolver states with no value states no field at all: the HTTP answer
//! > carries no such field, so a client testing for its presence reads it as absent — while a
//! > field stated with a value, including one that is empty text, is carried as stated. The
//! > field being resolved reports one error per field stated that way, classed as the denial of
//! > a stated response field that it is and naming the key the call stated, and still resolves
//! > to its own value.
//!
//! The rows span what the rule generalises over: the HELPER the field is stated through (the
//! single-field helper and the map helper), the LANGUAGE the definition is written in
//! (APPSYNC_JS code and a mapping template), and the value the call states (a value from the
//! request, empty text, and no value at all).
//!
//! The harness is the one the mapping-template suite carries
//! ([`crate::graphql_api_mapping_template_resolvers`]: the emulator the router mounts and the
//! POST that answers the response's own fields), reused rather than copied.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api_data_plane::appsync;
use crate::graphql_api_mapping_template_resolvers::{
    emulator, install_schema, try_post_answer, GRAPHQL_PATH,
};

/// The `runtime` a resolver defined by `code` names. Source: `AppSyncRuntime`'s own members
/// (`smithy_query(query="shape",shape="AppSyncRuntime,RuntimeName")`).
const RUNTIME: (&str, &str) = ("APPSYNC_JS", "1.0.0");

/// The data source every resolver of this suite resolves against: `NONE` is "There is no data
/// source", so the response handler is where the fields are stated.
const DATA_SOURCE: &str = "local";

/// The fields the resolvers state: one per value a call states — a value from the request,
/// empty text, and no value at all — through each helper that states one.
const PRESENT: &str = "x-sim-present";
const EMPTY: &str = "x-sim-empty";
const ABSENT: &str = "x-sim-absent";
const MAP_PRESENT: &str = "x-sim-map-present";
const MAP_ABSENT: &str = "x-sim-map-absent";

/// The class AppSync reports a stated response field the answer does not carry under. The
/// service's own copy is
/// `service::graphql_api::response_headers::RESTRICTED_HEADER_ERROR_TYPE`.
const RESPONSE_FIELD_ERROR_TYPE: &str = "ResponseHeaderError";

/// One created GraphQL API: the address its GraphQL endpoint is served on, and a live API key.
struct StampingApi {
    graphql: String,
    api_key: String,
}

#[tokio::test]
async fn a_response_field_stated_with_no_value_is_not_carried_at_all() {
    let router = emulator();
    let api = create_api(&router).await;

    // The two notes drive the stated VALUE from the request, so nothing an answer carries is
    // the resolver's own text.
    for note in ["first", "second-note"] {
        for field in ["stamp", "stampTemplate"] {
            let case = "a resolver stating a field with no value";
            let (status, fields, answered) = post(
                case,
                &api,
                &json!({
                    "query": format!("query P($note: String!) {{ {field}(note: $note) }}"),
                    "variables": {"note": note},
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?} for {field}/{note:?}: an executed document is answered 200, got \
                 {status} and {answered}"
            );
            assert_eq!(
                answered["data"][field].as_str(),
                Some(format!("stamped:{note}").as_str()),
                "case {case:?} for {field}/{note:?}: the field still resolves, got {answered}"
            );
            let carried = |name: &str| {
                fields
                    .iter()
                    .find(|(stated, _)| stated == name)
                    .map(|(_, value)| value.clone())
            };
            // A field stated WITH a value is carried as stated, empty text included.
            assert_eq!(
                (carried(PRESENT), carried(EMPTY)),
                (Some(note.to_string()), Some(String::new())),
                "case {case:?} for {field}/{note:?}: a stated value is carried, got {fields:?}"
            );
            // And a field stated with no value is not there at all.
            assert_eq!(
                (carried(ABSENT), carried(MAP_ABSENT)),
                (None, None),
                "case {case:?} for {field}/{note:?}: a field stated with no value is not \
                 carried, got {fields:?}"
            );
            // The map helper states its own fields the same way, so one of its members being
            // absent does not withhold the others.
            assert_eq!(
                carried(MAP_PRESENT),
                Some(note.to_string()),
                "case {case:?} for {field}/{note:?}: the map helper's stated value is carried, \
                 got {fields:?}"
            );
            // Each field stated with no value is reported beside the field's own value, under
            // the class a stated response field is denied by and naming the key it stated.
            let mut reported: Vec<(String, String, String)> = answered["errors"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|entry| {
                    (
                        entry["errorType"].as_str().unwrap_or_default().to_string(),
                        entry["message"].as_str().unwrap_or_default().to_string(),
                        entry["path"].to_string(),
                    )
                })
                .collect();
            reported.sort();
            let mut expected: Vec<(String, String, String)> = [ABSENT, MAP_ABSENT]
                .iter()
                .map(|name| {
                    (
                        RESPONSE_FIELD_ERROR_TYPE.to_string(),
                        format!("Cannot add a header with null value for key {name}."),
                        json!([field]).to_string(),
                    )
                })
                .collect();
            expected.sort();
            assert_eq!(
                reported, expected,
                "case {case:?} for {field}/{note:?}: every field stated with no value is \
                 reported, got {answered}"
            );
        }
    }
}

/// POST one GraphQL document to the address the API published, answering the status, the
/// response's own fields and the document.
async fn post(
    case: &str,
    api: &StampingApi,
    body: &Value,
) -> (u16, Vec<(String, String)>, Value) {
    try_post_answer(
        case,
        &api.graphql,
        GRAPHQL_PATH,
        "POST",
        body,
        &[("x-api-key", api.api_key.as_str())],
    )
    .await
    .unwrap_or_else(|| {
        panic!(
            "case {case:?}: the published GraphQL endpoint {:?} must answer this request",
            api.graphql
        )
    })
}

/// Create one `API_KEY` GraphQL API with a schema of two fields — one stated in code, one in a
/// mapping template — the `NONE` data source and one resolver each.
async fn create_api(router: &MultiServiceRouter) -> StampingApi {
    let (status, created) = appsync(
        router,
        "POST",
        "/v1/apis",
        Some(json!({
            "name": "null-response-field",
            "authenticationType": "API_KEY",
        })),
    )
    .await;
    assert_eq!(status, 200, "CreateGraphqlApi must answer 200, got {created}");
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
    assert_eq!(status, 200, "CreateApiKey must answer 200, got {key}");
    let schema = "schema { query: Query }\n\
                  \n\
                  type Query {\n  \
                  stamp(note: String!): String\n  \
                  stampTemplate(note: String!): String\n}\n";
    install_schema(router, &api_id, schema).await;
    let (status, source) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/datasources"),
        Some(json!({"name": DATA_SOURCE, "type": "NONE"})),
    )
    .await;
    assert_eq!(status, 200, "CreateDataSource must answer 200, got {source}");
    let code = format!(
        "export function request(ctx) {{ return {{payload: null}}; }}\n\
         export function response(ctx) {{\n  \
           util.http.addResponseHeader('{PRESENT}', ctx.args.note);\n  \
           util.http.addResponseHeader('{EMPTY}', '');\n  \
           util.http.addResponseHeader('{ABSENT}', null);\n  \
           util.http.addResponseHeaders({{'{MAP_PRESENT}': ctx.args.note, \
             '{MAP_ABSENT}': null}});\n  \
           return 'stamped:' + ctx.args.note;\n\
         }}\n"
    );
    let template = format!(
        "$util.http.addResponseHeader(\"{PRESENT}\", $ctx.args.note)\n\
         $util.http.addResponseHeader(\"{EMPTY}\", \"\")\n\
         $util.http.addResponseHeader(\"{ABSENT}\", $ctx.args.missing)\n\
         $util.http.addResponseHeaders({{\"{MAP_PRESENT}\": $ctx.args.note, \
           \"{MAP_ABSENT}\": $ctx.args.missing}})\n\
         $util.toJson(\"stamped:${{ctx.args.note}}\")"
    );
    for (field, definition) in [
        ("stamp", json!({"code": code, "runtime": runtime()})),
        (
            "stampTemplate",
            json!({
                "requestMappingTemplate": "{\"version\": \"2017-02-28\", \"payload\": {}}",
                "responseMappingTemplate": template,
            }),
        ),
    ] {
        create_resolver(router, &api_id, field, definition).await;
    }
    StampingApi {
        graphql,
        api_key: key["apiKey"]["id"].as_str().unwrap_or_default().to_string(),
    }
}

/// The `runtime` member a definition written in `code` carries.
fn runtime() -> Value {
    json!({"name": RUNTIME.0, "runtimeVersion": RUNTIME.1})
}

/// Attach one UNIT resolver to `Query.<field>`, defined by `definition`.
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
    let (status, created) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/types/Query/resolvers"),
        Some(request),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateResolver for Query.{field} must answer 200, got {created}"
    );
}
