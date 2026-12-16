// SPDX-License-Identifier: CC0-1.0

//! WHICH value of a resolver's request object a refusal about an attribute value names, when that
//! object states several blocks of the same shape — the entries of a transaction.
//!
//! The rule these cases assert, one level above the recorded case (a `TransactWriteItems` request
//! template whose SECOND entry binds an expression value as a bare number):
//!
//! > A value of an `AMAZON_DYNAMODB` request object that has to be an ATTRIBUTE VALUE and is a
//! > plain one is refused by the path the WHOLE REQUEST OBJECT carries it at. For a value inside
//! > one entry of a transaction that path runs through `[transactItems][<the entry's zero-based
//! > index>]`, so a transaction whose entries state the same expression-value key still says which
//! > entry is at fault; for a value of a request object that states no entries, it is the path
//! > that object carries it at and nothing more. Nothing of the transaction is applied either way.
//!
//! The rows span what the rule generalises over: WHICH entry of the transaction carries the fault
//! (the first and the second, so the index is derived rather than written in), WHICH block of that
//! entry carries it (the `condition` of a put and the `update` of an update), a transaction whose
//! values are all typed, which is applied whole, and the same fault in a request object that
//! states one item rather than entries.
//!
//! Two services have to agree for any of it to hold — DynamoDB holds the table, IAM the data
//! source's role — so every expectation about what was written is read back through DynamoDB's
//! OWN reader: an item that did not reach that service cannot pass, and one that did cannot hide.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api::LOOPBACK_HOST;
use crate::event_api_data_plane::appsync;
use crate::graphql_api_dynamodb_conditional_and_delta_log::create_table;
use crate::graphql_api_iam_realtime_dynamodb_flow::{create_role, dynamodb, emulator};
use crate::graphql_api_mapping_template_resolvers::{
    install_schema, post_graphql, GraphqlApi, REGION,
};

/// The table every resolver of this suite addresses, and its one key attribute.
const TABLE: &str = "appsync-stacks";
const KEY_ATTRIBUTE: &str = "pk";

/// The `AMAZON_DYNAMODB` data source every resolver is bound to.
const DATA_SOURCE: &str = "stacks";

/// The class AppSync reports a request object its own TEMPLATE produced and this data source
/// cannot act on under: the failure is of the mapping template, so that is the class an error of
/// the field carries.
const MAPPING_TEMPLATE_ERROR_TYPE: &str = "MappingTemplate";

/// The schema every API of this suite is created with: one field per fault a row drives, each
/// answering the keys the transaction addressed.
const SCHEMA: &str = "schema { query: Query mutation: Mutation }\n\
     \n\
     type Query {\n  health: String\n}\n\
     \n\
     type Mutation {\n  \
     stackFirst(lid: ID!, box: ID!): [String]\n  \
     stackBare(lid: ID!, box: ID!): [String]\n  \
     stackUpdate(lid: ID!, box: ID!): [String]\n  \
     stackTyped(lid: ID!, box: ID!): [String]\n  \
     packBare(lid: ID!, box: ID!): [String]\n}\n";

/// The fields those resolvers are attached to.
const FIRST_FIELD: &str = "stackFirst";
const SECOND_FIELD: &str = "stackBare";
const UPDATE_FIELD: &str = "stackUpdate";
const TYPED_FIELD: &str = "stackTyped";
const SINGLE_FIELD: &str = "packBare";

/// The expression-value keys the templates bind, which a refusal about one of them names.
const CAP_VALUE: &str = ":cap";
const BUMP_VALUE: &str = ":bump";

/// RULE: a plain value where an attribute value belongs is refused by the path the whole request
/// object carries it at, and nothing of the transaction is applied.
#[tokio::test]
async fn an_untyped_value_is_refused_by_the_path_the_request_object_carries_it_at() {
    let suite = setup().await;

    /// One case: what it is called, the field it drives, and either the path the refusal must
    /// name or `None` for a request object every value of which is typed, which is applied.
    struct Row<'a> {
        case: &'a str,
        field: &'a str,
        refused_at: Option<String>,
    }
    let rows = [
        Row {
            case: "the condition of the FIRST entry of a transaction",
            field: FIRST_FIELD,
            refused_at: Some(entry_path(0, "condition", CAP_VALUE)),
        },
        Row {
            case: "the condition of the SECOND entry of the same transaction",
            field: SECOND_FIELD,
            refused_at: Some(entry_path(1, "condition", CAP_VALUE)),
        },
        Row {
            case: "the update of the second entry",
            field: UPDATE_FIELD,
            refused_at: Some(entry_path(1, "update", BUMP_VALUE)),
        },
        Row {
            case: "a request object that states one item rather than entries",
            field: SINGLE_FIELD,
            refused_at: Some(format!("$[condition][expressionValues][{CAP_VALUE}]")),
        },
        Row {
            case: "a transaction every value of which is typed",
            field: TYPED_FIELD,
            refused_at: None,
        },
    ];

    for (at, row) in rows.iter().enumerate() {
        let Row {
            case,
            field,
            refused_at,
        } = row;
        // One pair of keys per row, so what each row asserts about the table is about its own
        // items.
        let keys = (format!("lid-{at}"), format!("box-{at}"));
        let document = format!(
            "mutation S($l: ID!, $b: ID!) {{ {field}(lid: $l, box: $b) }}"
        );
        let body = posted(
            &suite.api,
            case,
            &document,
            json!({"l": &keys.0, "b": &keys.1}),
        )
        .await;
        match refused_at {
            Some(path) => {
                let reported = errors(&body);
                assert_eq!(
                    (reported.len(), body["data"][field].clone()),
                    (1, Value::Null),
                    "case {case:?}: an unusable request object is reported as one field error \
                     with the field nulled, got {body}"
                );
                let error = &reported[0];
                assert_eq!(
                    (
                        error["errorType"].as_str(),
                        error["message"].as_str(),
                        error["path"].as_array().map(Vec::as_slice),
                    ),
                    (
                        Some(MAPPING_TEMPLATE_ERROR_TYPE),
                        Some(expected_an_object(path, "NUMBER").as_str()),
                        Some([json!(field)].as_slice()),
                    ),
                    "case {case:?}: expected the refusal to name {path:?}, got {error}"
                );
                // Nothing of a refused transaction is applied: neither key stands at an item.
                for key in [&keys.0, &keys.1] {
                    assert_eq!(
                        stored_row(&suite.router, key).await,
                        Value::Null,
                        "case {case:?}: a refused request writes nothing under {key:?}"
                    );
                }
            }
            None => {
                assert_eq!(
                    (errors(&body), body["data"][field].clone()),
                    (Vec::<Value>::new(), json!([&keys.0, &keys.1])),
                    "case {case:?}: a request object whose values are all typed is applied and \
                     answers the keys it addressed, got {body}"
                );
                for key in [&keys.0, &keys.1] {
                    assert_eq!(
                        stored_row(&suite.router, key).await[KEY_ATTRIBUTE]["S"].as_str(),
                        Some(key.as_str()),
                        "case {case:?}: an applied transaction writes the item at {key:?}"
                    );
                }
            }
        }
    }
}

/// How AppSync refuses a value that has to be an ATTRIBUTE VALUE and is a plain one: the path the
/// request object carries it at, and the JSON type that was carried there instead.
fn expected_an_object(path: &str, carried: &str) -> String {
    format!("Expected JSON object for attribute value '{path}' but got '{carried}' instead.")
}

/// The path a value `member` of the `block` of the entry at `at` is carried at: the path syntax
/// AppSync names a field of the request object by, running through the entry that carries it.
fn entry_path(at: usize, block: &str, member: &str) -> String {
    format!("$[transactItems][{at}][{block}][expressionValues][{member}]")
}

/// POST one GraphQL document to the address the API published, as a client does, and answer the
/// document it was served — asserting it was answered 200, whatever it carries.
async fn posted(api: &GraphqlApi, case: &str, query: &str, variables: Value) -> Value {
    let (status, body) = post_graphql(
        case,
        api,
        &json!({"query": query, "variables": variables}),
        &[("x-api-key", api.api_key.as_str())],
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

/// The item the table holds for `key`, through DynamoDB's own reader.
async fn stored_row(router: &MultiServiceRouter, key: &str) -> Value {
    let read = dynamodb(
        router,
        "GetItem",
        json!({
            "TableName": TABLE,
            "Key": {KEY_ATTRIBUTE: {"S": key}},
            "ConsistentRead": true,
        }),
    )
    .await;
    read["Item"].clone()
}

/// Everything one case drives: the router the services are mounted on and the API whose socket
/// the cases POST to.
struct Suite {
    router: MultiServiceRouter,
    api: GraphqlApi,
}

/// Mount the services, create the table and the role, and create the API with its data source and
/// one resolver per field.
async fn setup() -> Suite {
    let router = emulator();
    create_table(&router, TABLE, &[(KEY_ATTRIBUTE, "HASH")]).await;
    let role = create_role(&router, "appsync-stacks-role", "*").await;
    let api = create_api(&router, &role).await;
    Suite { router, api }
}

/// The `transactItems` entry that writes the lid, which every transaction of this suite states
/// first and which carries nothing a refusal could be about.
const LID_ENTRY: &str = r##"{
      "table": "appsync-stacks",
      "operation": "PutItem",
      "key": {"pk": $util.dynamodb.toDynamoDBJson($ctx.args.lid)},
      "attributeValues": {"kind": $util.dynamodb.toDynamoDBJson("lid")}
    }"##;

/// The same entry with its condition value bound as a BARE NUMBER rather than as a typed
/// attribute value, which is the fault every refused row carries.
const LID_ENTRY_BARE_CONDITION: &str = r##"{
      "table": "appsync-stacks",
      "operation": "PutItem",
      "key": {"pk": $util.dynamodb.toDynamoDBJson($ctx.args.lid)},
      "attributeValues": {"kind": $util.dynamodb.toDynamoDBJson("lid")},
      "condition": {
        "expression": "attribute_not_exists(pk) OR cap < :cap",
        "expressionValues": {":cap": 5}
      }
    }"##;

/// The entry that writes the box, in the three forms the rows need: its condition value bound as
/// a bare number, as a typed attribute value, and the same fault in an UPDATE's own block.
const BOX_ENTRY_BARE_CONDITION: &str = r##"{
      "table": "appsync-stacks",
      "operation": "PutItem",
      "key": {"pk": $util.dynamodb.toDynamoDBJson($ctx.args.box)},
      "attributeValues": {"kind": $util.dynamodb.toDynamoDBJson("box")},
      "condition": {
        "expression": "attribute_not_exists(pk) OR cap < :cap",
        "expressionValues": {":cap": 5}
      }
    }"##;
const BOX_ENTRY_TYPED_CONDITION: &str = r##"{
      "table": "appsync-stacks",
      "operation": "PutItem",
      "key": {"pk": $util.dynamodb.toDynamoDBJson($ctx.args.box)},
      "attributeValues": {"kind": $util.dynamodb.toDynamoDBJson("box")},
      "condition": {
        "expression": "attribute_not_exists(pk) OR cap < :cap",
        "expressionValues": {":cap": $util.dynamodb.toDynamoDBJson(5)}
      }
    }"##;
const BOX_ENTRY_BARE_UPDATE: &str = r##"{
      "table": "appsync-stacks",
      "operation": "UpdateItem",
      "key": {"pk": $util.dynamodb.toDynamoDBJson($ctx.args.box)},
      "update": {
        "expression": "SET cap = :bump",
        "expressionValues": {":bump": 3}
      }
    }"##;

/// The request object a transaction of two entries is stated as.
fn transaction(first: &str, second: &str) -> String {
    format!(
        "{{\n  \"version\": \"2018-05-29\",\n  \
         \"operation\": \"TransactWriteItems\",\n  \
         \"transactItems\": [\n    {first},\n    {second}\n  ]\n}}"
    )
}

/// The request object of the row that states ONE item rather than entries: the same untyped
/// condition value, in a request object that carries it at the top.
const SINGLE_REQUEST: &str = r##"{
  "version": "2018-05-29",
  "operation": "PutItem",
  "key": {"pk": $util.dynamodb.toDynamoDBJson($ctx.args.lid)},
  "attributeValues": {"kind": $util.dynamodb.toDynamoDBJson("lid")},
  "condition": {
    "expression": "attribute_not_exists(pk) OR cap < :cap",
    "expressionValues": {":cap": 5}
  }
}"##;

/// The response template every resolver of this suite is defined by: it RAISES what went wrong
/// with the call before reporting anything, so a refusal of the request object is the error of the
/// field, and answers the keys the transaction addressed otherwise.
const TRANSACTION_RESPONSE: &str = "#if($ctx.error)\n\
     $util.error($ctx.error.message, $ctx.error.type)\n\
     #end\n\
     #set($ids = [])\n\
     #foreach($key in $ctx.result.keys)\n\
     $util.qr($ids.add($key.pk))\n\
     #end\n\
     $util.toJson($ids)";

/// Create the `API_KEY` API with [`SCHEMA`], the data source reached under `role_arn` and one
/// resolver per field, and answer what a case drives it through.
async fn create_api(router: &MultiServiceRouter, role_arn: &str) -> GraphqlApi {
    let (status, created) = appsync(
        router,
        "POST",
        "/v1/apis",
        Some(json!({"name": "stacks", "authenticationType": "API_KEY"})),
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
    let (status, source) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/datasources"),
        Some(json!({
            "name": DATA_SOURCE,
            "type": "AMAZON_DYNAMODB",
            "serviceRoleArn": role_arn,
            "dynamodbConfig": {"tableName": TABLE, "awsRegion": REGION},
        })),
    )
    .await;
    assert_eq!(status, 200, "CreateDataSource must answer 200, got {source}");
    let resolvers = [
        (
            FIRST_FIELD,
            transaction(LID_ENTRY_BARE_CONDITION, BOX_ENTRY_TYPED_CONDITION),
        ),
        (
            SECOND_FIELD,
            transaction(LID_ENTRY, BOX_ENTRY_BARE_CONDITION),
        ),
        (UPDATE_FIELD, transaction(LID_ENTRY, BOX_ENTRY_BARE_UPDATE)),
        (
            TYPED_FIELD,
            transaction(LID_ENTRY, BOX_ENTRY_TYPED_CONDITION),
        ),
        (SINGLE_FIELD, SINGLE_REQUEST.to_string()),
    ];
    for (field, request) in resolvers {
        let (status, resolver) = appsync(
            router,
            "POST",
            &format!("/v1/apis/{api_id}/types/Mutation/resolvers"),
            Some(json!({
                "fieldName": field,
                "kind": "UNIT",
                "dataSourceName": DATA_SOURCE,
                "requestMappingTemplate": request,
                "responseMappingTemplate": TRANSACTION_RESPONSE,
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "CreateResolver for Mutation.{field} must answer 200, got {resolver}"
        );
    }
    GraphqlApi {
        api_id,
        graphql,
        api_key: key["apiKey"]["id"].as_str().unwrap_or_default().to_string(),
    }
}
