// SPDX-License-Identifier: CC0-1.0

//! Whether the READ AppSync makes after the table refused a conditional write of an
//! `AMAZON_DYNAMODB` data source is a read that data source may make, and what the field is
//! answered when it is not.
//!
//! The rule these cases assert, one level above the recorded case (an APPSYNC_JS `DeleteItem`
//! guarded by `attribute_exists` over the key attribute, under a role granting the three write
//! actions and no read):
//!
//! > A write the table refused on the condition the request stated is only compared with the
//! > row the key holds after READING that row, and that read is AppSync's own call of the data
//! > source: it is admitted by the very permissions the write was weighed against. Where those
//! > permissions do not admit the read of the table, no comparison is made and the field reports
//! > the condition failure the table answered — never the read's own refusal, which the caller
//! > never asked for. Where they do admit it, the refusal is absorbed exactly when the row the
//! > key holds is the result the write asked for.
//!
//! The rows span what the rule generalises over: WHICH single-item write the condition guards (a
//! delete, whose asked-for result is a key holding nothing, and a put, which carries the whole
//! row it would leave), whether that asked-for result already holds, whether the request states
//! a condition at all, and whether the permissions in force admit the read — driven over two
//! data sources of ONE table, one under a role allowed every action on it and one under a role
//! allowed only its three writes.
//!
//! Every case reads what the table holds back through DynamoDB's own API, so an answer that does
//! not follow from the stored row cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api::LOOPBACK_HOST;
use crate::event_api_data_plane::appsync;
use crate::graphql_api_dynamodb_conditional_and_delta_log::create_table;
use crate::graphql_api_iam_realtime_dynamodb_flow::{
    create_role, create_role_allowing, dynamodb, emulator,
};
use crate::graphql_api_mapping_template_resolvers::{
    install_schema, post_graphql, GraphqlApi, REGION,
};

/// The one table both data sources of the suite address, and the attribute it is keyed by.
const TABLE: &str = "appsync-weighed-seats";
const KEY_ATTRIBUTE: &str = "code";

/// The attribute every write of the suite carries beside the key.
const FARE_ATTRIBUTE: &str = "fare";

/// The two data sources of that table: one reached under a role allowed every DynamoDB action on
/// it, and one under a role allowed only the writes — so the post-failure read is admitted for
/// the first and withheld for the second.
const READING_SOURCE: &str = "SeatsRead";
const BLIND_SOURCE: &str = "SeatsBlind";

/// The actions the blind data source's role allows: the three single-item writes a mutation of
/// this suite makes, and no read at all.
const WRITE_ACTIONS: &[&str] = &[
    "dynamodb:PutItem",
    "dynamodb:UpdateItem",
    "dynamodb:DeleteItem",
];

/// The class AppSync reports a write the TABLE refused on its condition under: the service the
/// call was made to and the class of the exception its client raised.
const CONDITION_REFUSED: &str = "DynamoDB:ConditionalCheckFailedException";

/// The fixed text the sentence of that class opens with, which is the requirement; what follows
/// it names the service and the status, and carries values of the one call it was answered for.
const CONDITION_REFUSED_SENTENCE: &str = "The conditional request failed";

/// The phrase an AUTHORIZATION refusal states, which no answer of these cases may carry: the
/// read a comparison would have been made with is AppSync's own, so a caller whose write was
/// refused on its condition is told about the condition and not about that read.
const NOT_AUTHORIZED: &str = "is not authorized to perform";

/// The `runtime` every resolver of this suite is defined under. Source: `AppSyncRuntime`'s own
/// values (`smithy_query(query="shape",shape="AppSyncRuntime,RuntimeName")`).
const RUNTIME: (&str, &str) = ("APPSYNC_JS", "1.0.0");

/// The schema the API is created with: one mutation per (write, data source) pair the rows
/// drive, and the type they answer carries the three members a case selects.
const SCHEMA: &str = "schema { query: Query mutation: Mutation }\n\
     \n\
     type Seat {\n  code: ID!\n  holder: String\n  fare: Int\n}\n\
     \n\
     type Query {\n  seat(code: ID!): Seat\n}\n\
     \n\
     type Mutation {\n  \
     releaseIfPresent(code: ID!): Seat\n  \
     releaseIfPresentBlind(code: ID!): Seat\n  \
     releaseBlind(code: ID!): Seat\n  \
     claimIfAbsent(code: ID!, fare: Int!): Seat\n  \
     claimIfAbsentBlind(code: ID!, fare: Int!): Seat\n}\n";

/// RULE: the comparison that absorbs a refused conditional write is made only through a read the
/// data source's own permissions admit, and the field reports the condition failure where they
/// do not.
#[tokio::test]
async fn a_refused_conditional_write_is_absorbed_only_through_a_read_the_permissions_admit() {
    let suite = setup("weighed").await;

    /// One case of the walk: what it exercises, the mutation it drives with its arguments,
    /// whether the answer carries the condition failure, what the field answers, and what the
    /// table holds for that key afterwards (`Value::Null` for a key holding nothing).
    struct Case<'a> {
        case: &'a str,
        field: &'a str,
        variables: Value,
        refused: bool,
        answers: Value,
        held: Value,
    }

    // The rows every case whose write is refused on a key that already holds something is
    // weighed against, seeded through DynamoDB's own writer so the stored row is not itself the
    // work under test.
    for (code, fare) in [
        ("stored-read", 99),
        ("stored-blind", 99),
        ("equal-read", 99),
        ("equal-blind", 99),
        ("differs-read", 1),
        ("differs-blind", 1),
    ] {
        seed(&suite.router, code, fare).await;
    }

    let cases = vec![
        Case {
            case: "a conditioned delete of a key holding nothing, the read admitted",
            field: "releaseIfPresent",
            variables: json!({"code": "absent-read"}),
            refused: false,
            answers: Value::Null,
            held: Value::Null,
        },
        Case {
            case: "that same delete where the read is withheld",
            field: "releaseIfPresentBlind",
            variables: json!({"code": "absent-blind"}),
            refused: true,
            answers: Value::Null,
            held: Value::Null,
        },
        Case {
            case: "a delete stating no condition at all, the read withheld",
            field: "releaseBlind",
            variables: json!({"code": "absent-plain"}),
            refused: false,
            answers: Value::Null,
            held: Value::Null,
        },
        Case {
            case: "a conditioned delete of a stored key, the read admitted",
            field: "releaseIfPresent",
            variables: json!({"code": "stored-read"}),
            refused: false,
            answers: json!({"code": "stored-read", "holder": null, "fare": 99}),
            held: Value::Null,
        },
        Case {
            case: "a conditioned delete of a stored key, the read withheld",
            field: "releaseIfPresentBlind",
            variables: json!({"code": "stored-blind"}),
            refused: false,
            answers: json!({"code": "stored-blind", "holder": null, "fare": 99}),
            held: Value::Null,
        },
        Case {
            case: "a conditioned put of a key holding nothing, the read admitted",
            field: "claimIfAbsent",
            variables: json!({"code": "fresh-read", "fare": 99}),
            refused: false,
            answers: json!({"code": "fresh-read", "holder": null, "fare": 99}),
            held: item("fresh-read", 99),
        },
        Case {
            case: "a conditioned put whose row the key already holds, the read admitted",
            field: "claimIfAbsent",
            variables: json!({"code": "equal-read", "fare": 99}),
            refused: false,
            answers: json!({"code": "equal-read", "holder": null, "fare": 99}),
            held: item("equal-read", 99),
        },
        Case {
            case: "that same put where the read is withheld",
            field: "claimIfAbsentBlind",
            variables: json!({"code": "equal-blind", "fare": 99}),
            refused: true,
            answers: Value::Null,
            held: item("equal-blind", 99),
        },
        Case {
            case: "a conditioned put whose row differs from the one the key holds, the read \
                   admitted",
            field: "claimIfAbsent",
            variables: json!({"code": "differs-read", "fare": 99}),
            refused: true,
            answers: Value::Null,
            held: item("differs-read", 1),
        },
    ];

    for case in &cases {
        let what = case.case;
        let body = mutated(&suite, what, case.field, case.variables.clone()).await;
        let reported = errors(&body);
        if case.refused {
            assert_eq!(
                reported.len(),
                1,
                "case {what:?}: expected exactly the refusal the table answered, got {body}"
            );
            assert_eq!(
                reported[0]["errorType"].as_str(),
                Some(CONDITION_REFUSED),
                "case {what:?}: expected the class {CONDITION_REFUSED:?}, got {body}"
            );
            let message = reported[0]["message"].as_str().unwrap_or_default();
            assert!(
                message.starts_with(CONDITION_REFUSED_SENTENCE),
                "case {what:?}: expected the sentence to open with \
                 {CONDITION_REFUSED_SENTENCE:?}, got {message:?}"
            );
            assert!(
                !message.contains(NOT_AUTHORIZED),
                "case {what:?}: the read AppSync could not make is not what the caller is told \
                 about, got {message:?}"
            );
        } else {
            assert!(
                body["errors"].is_null(),
                "case {what:?}: expected no errors member at all, got {body}"
            );
        }
        assert_eq!(
            body["data"][case.field], case.answers,
            "case {what:?}: expected the field to answer {}, got {body}",
            case.answers
        );
        let held = stored(&suite.router, code_of(&case.variables)).await;
        assert_eq!(
            held, case.held,
            "case {what:?}: expected the table to hold {}, got {held}",
            case.held
        );
    }
}

/// The key one case addressed, as its own arguments state it.
fn code_of(variables: &Value) -> &str {
    variables["code"].as_str().unwrap_or_default()
}

/// One row as DynamoDB holds it: the key and the fare, which is every attribute a write of this
/// suite leaves.
fn item(code: &str, fare: i64) -> Value {
    json!({
        KEY_ATTRIBUTE: {"S": code},
        FARE_ATTRIBUTE: {"N": fare.to_string()},
    })
}

/// Write one row straight into the table, through DynamoDB's own writer, so the row a refused
/// write is compared against is seeded outside the comparison under test.
async fn seed(router: &MultiServiceRouter, code: &str, fare: i64) {
    let written = dynamodb(
        router,
        "PutItem",
        json!({"TableName": TABLE, "Item": item(code, fare)}),
    )
    .await;
    assert!(
        written.is_object(),
        "seeding {code:?}: PutItem must be served, got {written}"
    );
}

/// What the table holds for `code`, read through DynamoDB's own reader with a consistent read,
/// and `Value::Null` for a key holding nothing.
async fn stored(router: &MultiServiceRouter, code: &str) -> Value {
    let read = dynamodb(
        router,
        "GetItem",
        json!({
            "TableName": TABLE,
            "Key": {KEY_ATTRIBUTE: {"S": code}},
            "ConsistentRead": true,
        }),
    )
    .await;
    read["Item"].clone()
}

/// Drive one mutation of `field` and answer the document the endpoint served.
async fn mutated(suite: &Suite, case: &str, field: &str, variables: Value) -> Value {
    let document = if variables.get(FARE_ATTRIBUTE).is_some() {
        format!(
            "mutation M($code: ID!, $fare: Int!) \
             {{ {field}(code: $code, fare: $fare) {{ code holder fare }} }}"
        )
    } else {
        format!("mutation M($code: ID!) {{ {field}(code: $code) {{ code holder fare }} }}")
    };
    let (status, body) = post_graphql(
        case,
        &suite.api,
        &json!({"query": document, "variables": variables}),
        &[("x-api-key", suite.api.api_key.as_str())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a GraphQL request is answered 200, got {status} and {body}"
    );
    body
}

/// The errors one answer reports, which is the empty list for an answer that reports none.
fn errors(body: &Value) -> Vec<Value> {
    body["errors"].as_array().cloned().unwrap_or_default()
}

/// Everything one case drives: the router the services are mounted on and the API whose socket
/// the cases POST to.
struct Suite {
    router: MultiServiceRouter,
    api: GraphqlApi,
}

/// Mount the services, create the table, the two roles and the API with its data sources and
/// resolvers, and answer what a case drives.
async fn setup(name: &str) -> Suite {
    let router = emulator();
    create_table(&router, TABLE, &[(KEY_ATTRIBUTE, "HASH")]).await;
    let arn = table_arn(&router).await;
    let reading = create_role(&router, &format!("appsync-weighed-{name}-reader"), &arn).await;
    let blind = create_role_allowing(
        &router,
        &format!("appsync-weighed-{name}-writer"),
        WRITE_ACTIONS,
        &arn,
    )
    .await;
    let api = create_api(&router, name, &reading, &blind).await;
    Suite { router, api }
}

/// The ARN DynamoDB holds the table under, which the roles' policies are written over.
async fn table_arn(router: &MultiServiceRouter) -> String {
    let described = dynamodb(router, "DescribeTable", json!({"TableName": TABLE})).await;
    let arn = described["Table"]["TableArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !arn.is_empty(),
        "setup: DescribeTable must report the ARN the table is held under, got {described}"
    );
    arn
}

/// Create the `API_KEY` API with [`SCHEMA`], the two data sources of the one table and one
/// APPSYNC_JS resolver per mutation field.
async fn create_api(
    router: &MultiServiceRouter,
    name: &str,
    reading_role: &str,
    blind_role: &str,
) -> GraphqlApi {
    let (status, created) = appsync(
        router,
        "POST",
        "/v1/apis",
        Some(json!({
            "name": format!("weighed-comparison-{name}"),
            "authenticationType": "API_KEY",
        })),
    )
    .await;
    assert_eq!(status, 200, "CreateGraphqlApi must answer 200, got {created}");
    let api = &created["graphqlApi"];
    let api_id = api["apiId"].as_str().unwrap_or_default().to_string();
    let graphql = crate::graphql_api_endpoint_dns_records::published_authority(api, "GRAPHQL");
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
    for (source, role) in [(READING_SOURCE, reading_role), (BLIND_SOURCE, blind_role)] {
        let (status, answered) = appsync(
            router,
            "POST",
            &format!("/v1/apis/{api_id}/datasources"),
            Some(json!({
                "name": source,
                "type": "AMAZON_DYNAMODB",
                "serviceRoleArn": role,
                "dynamodbConfig": {"tableName": TABLE, "awsRegion": REGION},
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "CreateDataSource({source}) must answer 200, got {answered}"
        );
    }
    for (field, source, request) in RESOLVERS {
        let (status, answered) = appsync(
            router,
            "POST",
            &format!("/v1/apis/{api_id}/types/Mutation/resolvers"),
            Some(json!({
                "fieldName": field,
                "kind": "UNIT",
                "dataSourceName": source,
                "code": format!("{IMPORTS}\n{request}\n{RESPONSE_HANDLER}"),
                "runtime": {"name": RUNTIME.0, "runtimeVersion": RUNTIME.1},
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "CreateResolver for Mutation.{field} must answer 200, got {answered}"
        );
    }
    GraphqlApi {
        api_id,
        graphql,
        api_key: key["apiKey"]["id"].as_str().unwrap_or_default().to_string(),
    }
}

/// What every resolver of this suite imports, and the response half each shares: a step whose
/// call did not resolve is re-raised as the error of the field — the recorded resolver's own
/// response function — and every other step answers what the call came to.
const IMPORTS: &str = "import { util } from '@aws-appsync/utils';";
const RESPONSE_HANDLER: &str = "export function response(ctx) {\n  \
     if (ctx.error) {\n    \
     util.error(ctx.error.message, ctx.error.type);\n  }\n  \
     return ctx.result;\n}\n";

/// Every resolver the suite's API carries: the field, the data source it resolves against — the
/// one whose role admits the read, or the one whose role does not — and the request handler that
/// builds the request object.
const RESOLVERS: &[(&str, &str, &str)] = &[
    ("releaseIfPresent", READING_SOURCE, CONDITIONED_DELETE),
    ("releaseIfPresentBlind", BLIND_SOURCE, CONDITIONED_DELETE),
    ("releaseBlind", BLIND_SOURCE, PLAIN_DELETE),
    ("claimIfAbsent", READING_SOURCE, CONDITIONED_PUT),
    ("claimIfAbsentBlind", BLIND_SOURCE, CONDITIONED_PUT),
];

/// The delete of the key the caller names, guarded by the key attribute being there — the
/// recorded resolver's own request half, which states the condition as a line of its own.
const CONDITIONED_DELETE: &str = "export function request(ctx) {\n  \
     const req = {operation: 'DeleteItem', \
     key: util.dynamodb.toMapValues({code: ctx.args.code})};\n  \
     req.condition = {expression: 'attribute_exists(code)'};\n  \
     return req;\n}\n";

/// The same delete stating no condition at all, which is the sibling the recorded resolver is
/// identical to but for that one line.
const PLAIN_DELETE: &str = "export function request(ctx) {\n  \
     return {operation: 'DeleteItem', \
     key: util.dynamodb.toMapValues({code: ctx.args.code})};\n}\n";

/// The put of the row the caller names, guarded by the key attribute NOT being there: the write
/// that carries the whole row it would leave, so the comparison has a row to make.
const CONDITIONED_PUT: &str = "export function request(ctx) {\n  \
     const req = {operation: 'PutItem', \
     key: util.dynamodb.toMapValues({code: ctx.args.code}), \
     attributeValues: util.dynamodb.toMapValues({fare: ctx.args.fare})};\n  \
     req.condition = {expression: 'attribute_not_exists(code)'};\n  \
     return req;\n}\n";
