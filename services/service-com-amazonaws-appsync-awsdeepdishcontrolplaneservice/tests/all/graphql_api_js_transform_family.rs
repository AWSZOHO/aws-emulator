// SPDX-License-Identifier: CC0-1.0

//! The `util.transform` FAMILY an APPSYNC_JS resolver reaches, driven over the address the API
//! publishes.
//!
//! The rules these cases assert, each one level above the recorded cases they came from (one
//! query handler calling `util.transform.toSubscriptionFilter`, and one answering the OpenSearch
//! query DSL of a filter):
//!
//! > Every helper the transformation family publishes is callable from any handler of the
//! > runtime, and each writes the document the data source it is named for carries a filter in:
//! > `toSubscriptionFilter` the `filterGroup` a subscription is filtered by, as the object
//! > `extensions.setSubscriptionFilter` takes, and `toElasticsearchQueryDSL` /
//! > `toOpenSearchQueryDSL` the compound `bool` query of the OpenSearch query DSL, as the JSON
//! > text of it — all read from the ONE filter-object language of the family, so the group an
//! > `or` states is the disjunction the DSL states.
//!
//! > A helper of the family called OUTSIDE the handler its answer is for — a subscription filter
//! > built in a query handler — leaves the answer intact: the field resolves to its own value
//! > and the response reports no error for it.
//!
//! The rows span what the rules generalise over: the HELPER called and the document it writes,
//! the OPERATOR the filter compares under, the GROUP that joins its comparisons, the further
//! parameters the subscription helper takes, and the FORM each answer takes (an object and JSON
//! text) — with every value of an answer driven from the request's own argument rather than
//! written into the resolver.
//!
//! The harness is the one the runtime suite carries
//! ([`crate::graphql_api_js_runtime_library`]: the emulator the router mounts, `create_api`,
//! `create_unit_resolver` and `post_graphql`), reused rather than copied.

use serde_json::{json, Value};

use crate::graphql_api_js_runtime_library::{create_api, create_unit_resolver, post_graphql};
use crate::graphql_api_mapping_template_resolvers::emulator;

/// The argument every field of this suite takes, so the values an answered document carries
/// come from the REQUEST rather than from the resolver's text.
const TOKEN: &str = "t-watch";
/// And a second one, so a run proves nothing of an answer is the resolver's own text.
const OTHER_TOKEN: &str = "t-second";

/// One row of the table: the field, the expression its response handler answers, and the
/// document that field must carry once the text it travels as is parsed.
struct Row {
    case: &'static str,
    field: &'static str,
    /// The expression, written over `ctx.args.token`.
    expression: fn() -> String,
    /// The document the field's text parses to, over the token the request carried.
    expected: fn(&str) -> Value,
}

/// The rows.
///
/// Source of the helpers and of the documents they write: the AppSync resolver-utility
/// reference's transformation family — `toSubscriptionFilter`, whose answer
/// `extensions.setSubscriptionFilter` takes as a `filterGroup` of filter objects carrying
/// `{fieldName, operator, value}`, and `toElasticsearchQueryDSL` / `toOpenSearchQueryDSL`, whose
/// answer is the compound `bool` query of the OpenSearch query DSL, with a group per attribute
/// the filter compares and an exact comparison of text asked of the attribute's `keyword`
/// subfield.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a subscription filter over one equality",
            field: "subscribed",
            expression: || {
                "JSON.stringify(util.transform.toSubscriptionFilter(\
                 {id: {eq: ctx.args.token}}))"
                    .to_string()
            },
            expected: |token| {
                json!({"filterGroup": [
                    {"filters": [{"fieldName": "id", "operator": "eq", "value": token}]},
                ]})
            },
        },
        Row {
            case: "a subscription filter over an or group, which states one object per branch",
            field: "subscribedEither",
            expression: || {
                "JSON.stringify(util.transform.toSubscriptionFilter(\
                 {or: [{id: {eq: ctx.args.token}}, {rank: {gt: 2}}]}))"
                    .to_string()
            },
            expected: |token| {
                json!({"filterGroup": [
                    {"filters": [{"fieldName": "id", "operator": "eq", "value": token}]},
                    {"filters": [{"fieldName": "rank", "operator": "gt", "value": 2}]},
                ]})
            },
        },
        Row {
            case: "a subscription filter whose call leaves an attribute out",
            field: "subscribedIgnoring",
            expression: || {
                "JSON.stringify(util.transform.toSubscriptionFilter(\
                 {id: {eq: ctx.args.token}, secret: {eq: 'hidden'}}, ['secret']))"
                    .to_string()
            },
            expected: |token| {
                json!({"filterGroup": [
                    {"filters": [{"fieldName": "id", "operator": "eq", "value": token}]},
                ]})
            },
        },
        Row {
            case: "the query DSL of one equality, under the OpenSearch name",
            field: "dsl",
            expression: || {
                "util.transform.toOpenSearchQueryDSL({title: {eq: ctx.args.token}})".to_string()
            },
            expected: |token| json!({"match": {"title.keyword": token}}),
        },
        Row {
            case: "the same document under the Elasticsearch name of the same helper",
            field: "dslLegacy",
            expression: || {
                "util.transform.toElasticsearchQueryDSL({title: {eq: ctx.args.token}})"
                    .to_string()
            },
            expected: |token| json!({"match": {"title.keyword": token}}),
        },
        Row {
            case: "the query DSL of a containment and a range, joined as one compound query",
            field: "dslCombined",
            expression: || {
                "util.transform.toElasticsearchQueryDSL(\
                 {and: [{body: {contains: ctx.args.token}}, {votes: {between: [1, 9]}}]})"
                    .to_string()
            },
            expected: |token| {
                json!({"bool": {"must": [
                    {"match": {"body": token}},
                    {"range": {"votes": {"gte": 1, "lte": 9}}},
                ]}})
            },
        },
        Row {
            case: "the query DSL of an or group, whose branches may hold instead of each other",
            field: "dslEither",
            expression: || {
                "util.transform.toOpenSearchQueryDSL(\
                 {or: [{title: {eq: ctx.args.token}}, {author: {beginsWith: 'a'}}]})"
                    .to_string()
            },
            expected: |token| {
                json!({"bool": {"should": [
                    {"match": {"title.keyword": token}},
                    {"match_phrase_prefix": {"author": "a"}},
                ]}})
            },
        },
        Row {
            case: "what each helper answers WITH: the filter as an object, the DSL as text",
            field: "forms",
            expression: || {
                "JSON.stringify([\
                 typeof util.transform.toSubscriptionFilter({id: {eq: ctx.args.token}}), \
                 typeof util.transform.toOpenSearchQueryDSL({id: {eq: ctx.args.token}})])"
                    .to_string()
            },
            expected: |_| json!(["object", "string"]),
        },
    ]
}

#[tokio::test]
async fn every_transform_helper_writes_the_document_its_data_source_carries_a_filter_in() {
    let router = emulator();
    let rows = rows();
    let api = create_api(&router, "transform-family", &schema(&rows)).await;
    for row in &rows {
        create_unit_resolver(
            &router,
            &api.api_id,
            "Query",
            row.field,
            &answering(&(row.expression)()),
        )
        .await;
    }

    // Both tokens drive the same resolvers, so what changes between the runs is the REQUEST's
    // own argument.
    for token in [TOKEN, OTHER_TOKEN] {
        let case = "every transformation helper, in one request";
        let selection: String = rows
            .iter()
            .map(|row| format!("  {}(token: $token)\n", row.field))
            .collect();
        let (status, answered) = post_graphql(
            case,
            &api,
            &json!({
                "query": format!("query P($token: String!) {{\n{selection}}}"),
                "variables": {"token": token},
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?} for {token:?}: an executed document is answered 200, got {status} \
             and {answered}"
        );
        assert!(
            answered.get("errors").is_none(),
            "case {case:?} for {token:?}: every helper of the family answers a document, got \
             {answered}"
        );
        for row in &rows {
            let carried = &answered["data"][row.field];
            let parsed = carried
                .as_str()
                .and_then(|text| serde_json::from_str::<Value>(text).ok())
                .unwrap_or(Value::Null);
            let expected = (row.expected)(token);
            assert_eq!(
                parsed, expected,
                "case {:?} for {token:?}: expected {expected}, got {carried}",
                row.case
            );
        }
    }
}

#[tokio::test]
async fn a_subscription_filter_built_in_a_query_handler_leaves_the_answer_intact() {
    let router = emulator();
    let schema = "schema { query: Query }\n\
                  \n\
                  type Watched {\n  id: String\n}\n\
                  \n\
                  type Query {\n  watch(token: String!): Watched\n}\n";
    let api = create_api(&router, "transform-outside", schema).await;
    // The handler states a subscription filter and installs it from a QUERY — which is not the
    // handler such a call is for — and then answers the field's own value.
    create_unit_resolver(
        &router,
        &api.api_id,
        "Query",
        "watch",
        "import { util, extensions } from '@aws-appsync/utils';\n\
         export function request(ctx) {\n  \
           extensions.setSubscriptionFilter(\n    \
             util.transform.toSubscriptionFilter({id: {eq: ctx.args.token}})\n  \
           );\n  \
           return {payload: {id: ctx.args.token}};\n\
         }\n\
         export function response(ctx) { return ctx.result; }\n",
    )
    .await;

    for token in [TOKEN, OTHER_TOKEN] {
        let case = "a subscription call made outside its own handler";
        let (status, answered) = post_graphql(
            case,
            &api,
            &json!({
                "query": "query P($token: String!) { watch(token: $token) { id } }",
                "variables": {"token": token},
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?} for {token:?}: an executed document is answered 200, got {status} \
             and {answered}"
        );
        assert_eq!(
            (answered["data"].clone(), answered.get("errors")),
            (json!({"watch": {"id": token}}), None),
            "case {case:?} for {token:?}: the query resolves normally, got {answered}"
        );
    }
}

/// The schema the table's API serves: one field per row, each taking the request's own token.
fn schema(rows: &[Row]) -> String {
    let mut schema = String::from("schema { query: Query }\n\ntype Query {\n");
    for row in rows {
        schema.push_str(&format!("  {}(token: String!): String\n", row.field));
    }
    schema.push_str("}\n");
    schema
}

/// The two halves of a resolver that answers `expression` in its RESPONSE handler: the request
/// half hands the local data source nothing, so what the field answers is what the expression
/// produced.
fn answering(expression: &str) -> String {
    format!(
        "import {{ util }} from '@aws-appsync/utils';\n\
         export function request(ctx) {{ return {{payload: null}}; }}\n\
         export function response(ctx) {{ return {expression}; }}\n"
    )
}
