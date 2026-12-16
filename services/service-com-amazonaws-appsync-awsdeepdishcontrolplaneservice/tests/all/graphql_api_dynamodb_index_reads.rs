// SPDX-License-Identifier: CC0-1.0

//! What a resolver READING THROUGH A SECONDARY INDEX of an `AMAZON_DYNAMODB` data source's table
//! is answered, and which permissions admit it.
//!
//! Two rules are asserted here, each over a set of inputs rather than over one request:
//!
//! 1. a call this data source makes THROUGH a secondary index of its table is weighed over that
//!    index's own IAM resource — the table's ARN followed by `/index/<index name>`, the resource
//!    the called service gives an index — so a grant written about one index admits a read of
//!    that index and of no other, and a grant written about the table alone admits a read OF the
//!    table while admitting no read through an index of it;
//! 2. what such a read reports follows the index's PROJECTION: `ALL_PROJECTED_ATTRIBUTES` answers
//!    the attributes the index holds and nothing else, and `ALL_ATTRIBUTES` is refused by the
//!    called service on a global index whose projection is not `ALL`, reported as that service's
//!    class and sentence with the field nulled and the table untouched.
//!
//! Three services have to agree for any of it to hold — DynamoDB holds the table, its indexes and
//! the projection rule, IAM the roles the data sources are reached under, and AppSync publishes
//! the endpoint and takes the authorization decision — so every read is driven over the socket
//! the API publishes and every stored value is read back through DynamoDB's OWN reader.
//!
//! The rows span what the rules generalise over: the projection type of the index read
//! (`KEYS_ONLY`, `INCLUDE` and `ALL`), the `Select` the resolver asks for
//! (`ALL_PROJECTED_ATTRIBUTES` and `ALL_ATTRIBUTES`), the schema addressed (an index of the
//! table and the table itself), and what the role in force grants (one index, every index of the
//! table, and the table alone).

use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api::LOOPBACK_HOST;
use crate::event_api_data_plane::appsync;
use crate::graphql_api_iam_realtime_dynamodb_flow::{create_role_allowing, dynamodb, emulator};
use crate::graphql_api_mapping_template_resolvers::{
    install_schema, post_graphql, GraphqlApi, REGION,
};

/// The table every resolver of this suite reads, its key attribute, the attribute its indexes are
/// keyed on, and the two attributes no key schema carries.
const TABLE: &str = "appsync-laps";
const KEY_ATTRIBUTE: &str = "rider";
const INDEX_KEY_ATTRIBUTE: &str = "course";
const TIME_ATTRIBUTE: &str = "time";
const NOTE_ATTRIBUTE: &str = "note";

/// The three indexes the table carries, one per projection type: "KEYS_ONLY - Only the index and
/// primary keys are projected into the index", "INCLUDE - … the attributes that are specified in
/// NonKeyAttributes", and "ALL - All of the table attributes are projected into the index"
/// (`Projection$ProjectionType` of the called service's model).
const KEYS_ONLY_INDEX: &str = "byCourse";
const INCLUDE_INDEX: &str = "byCourseTimed";
const ALL_INDEX: &str = "byCourseWhole";

/// The data sources every row resolves through, each reached under a role of its own: one allowed
/// the read on EVERY index of the table, one on the keys-only index alone, and one on the table
/// alone.
const EVERY_INDEX_SOURCE: &str = "laps";
const ONE_INDEX_SOURCE: &str = "lapsOneIndex";
const TABLE_ONLY_SOURCE: &str = "lapsTableOnly";

/// The fields those data sources are bound to, one per data source, so a row selects the
/// permissions in force by the field it asks for.
const EVERY_INDEX_FIELD: &str = "board";
const ONE_INDEX_FIELD: &str = "boardOneIndex";
const TABLE_ONLY_FIELD: &str = "boardTableOnly";

/// The two riders the table holds, the course they share and the lap times only the table and the
/// indexes that project them carry.
const RIDERS: [(&str, i64); 2] = [("ana", 91), ("bo", 97)];
const COURSE: &str = "alpine";

/// The `errorType` a refusal the CALLED service answered is reported under: that service, and the
/// class of the exception its client raised — its BASE exception, because that service's model
/// declares no error of its own either for a request it would not accept or for one its
/// permissions withheld.
const REFUSED_ERROR_TYPE: &str = "DynamoDB:DynamoDbException";

/// The clause the SDK layer that relayed a failed call states around that service's own sentence:
/// which service answered and with what status. What follows it is the relayed call's own
/// identifier, which is a per-run value.
const RELAYED_CLAUSE: &str = " (Service: DynamoDb, Status Code: 400, Request ID: ";

/// How long a poll loop waits for a state the clock owes, and how often it looks again. Generous:
/// what is under test is what the endpoint answers, never how fast the host reaches a transition.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const POLL_SPACING: Duration = Duration::from_millis(50);

/// The schema every API of this suite is created with: the lap the table holds, and one field per
/// set of permissions a row drives, each taking the key it selects on, the index it reads through
/// (empty for the table itself) and the `Select` it asks for (empty for none).
const SCHEMA: &str = "schema { query: Query }\n\
     \n\
     type Lap {\n  rider: String\n  course: String\n  time: Int\n  note: String\n}\n\
     \n\
     type Query {\n  \
     board(key: String!, index: String!, select: String!): [Lap]\n  \
     boardOneIndex(key: String!, index: String!, select: String!): [Lap]\n  \
     boardTableOnly(key: String!, index: String!, select: String!): [Lap]\n}\n";

/// The request template every field of this suite is defined by: a `Query` of the schema the
/// arguments name — the index when one was named, the table itself otherwise — selecting on the
/// key attribute that schema is partitioned by.
const REQUEST_TEMPLATE: &str = r##"{
  "version": "2018-05-29",
  "operation": "Query",
  #if($ctx.args.index != "")"index": $util.toJson($ctx.args.index),#end
  #if($ctx.args.select != "")"select": $util.toJson($ctx.args.select),#end
  "query": {
    "expression": #if($ctx.args.index != "")"course = :key"#else"rider = :key"#end,
    "expressionValues": {":key": $util.dynamodb.toDynamoDBJson($ctx.args.key)}
  }
}"##;

/// The response template: it RAISES what went wrong with the call before reporting anything, so a
/// refusal the called service answered is the error of the field, and reports the page's items
/// otherwise.
const RESPONSE_TEMPLATE: &str = "#if($ctx.error)\n\
     $util.error($ctx.error.message, $ctx.error.type)\n\
     #end\n\
     $util.toJson($ctx.result.items)";

/// What one reported lap carries, as a case compares it: the rider, the course, the lap time and
/// the note, with `None` for an attribute the read does not report.
type ReportedLap<'a> = (Option<&'a str>, Option<&'a str>, Option<i64>, Option<&'a str>);

/// What one row expects the field to be answered with.
enum Expected<'a> {
    /// The laps the page reports, each as the attributes it carries.
    Laps(Vec<ReportedLap<'a>>),
    /// One field error carrying the called service's class and the sentence it opens with, and
    /// whether that refusal is one the called service ANSWERED — which is what carries the
    /// relayed clause — rather than one the permissions withheld before any call was made.
    Refused { sentence: String, relayed: bool },
}

/// One case: what it is called, the field (and so the permissions) it drives, the index it reads
/// through, the `Select` it asks for, and what it must be answered with.
struct Row<'a> {
    case: &'a str,
    field: &'a str,
    index: &'a str,
    select: &'a str,
    expected: Expected<'a>,
}

/// RULE: a read through a secondary index is weighed over that index's own resource and reports
/// what that index projects; `ALL_ATTRIBUTES` through a global index that does not project every
/// attribute is refused by the called service.
#[tokio::test]
async fn an_index_read_is_weighed_over_the_index_and_reports_what_it_projects() {
    let suite = setup().await;
    let every = Some(COURSE);
    let rows = vec![
        Row {
            case: "the keys-only index, asked for what it projects",
            field: EVERY_INDEX_FIELD,
            index: KEYS_ONLY_INDEX,
            select: "ALL_PROJECTED_ATTRIBUTES",
            // Only the index and primary keys are projected, so the lap time and the note the
            // table holds are reported by neither lap.
            expected: Expected::Laps(vec![
                (Some(RIDERS[0].0), every, None, None),
                (Some(RIDERS[1].0), every, None, None),
            ]),
        },
        Row {
            case: "the keys-only index, with no Select at all",
            field: EVERY_INDEX_FIELD,
            index: KEYS_ONLY_INDEX,
            select: "",
            // "DynamoDB defaults to … ALL_PROJECTED_ATTRIBUTES when accessing an index"
            // (`Query$Select`), so naming none asks for the same page.
            expected: Expected::Laps(vec![
                (Some(RIDERS[0].0), every, None, None),
                (Some(RIDERS[1].0), every, None, None),
            ]),
        },
        Row {
            case: "the keys-only index, asked for every attribute",
            field: EVERY_INDEX_FIELD,
            index: KEYS_ONLY_INDEX,
            select: "ALL_ATTRIBUTES",
            expected: Expected::Refused {
                sentence: unprojected_select("ALL_ATTRIBUTES", KEYS_ONLY_INDEX),
                relayed: true,
            },
        },
        Row {
            case: "the including index, asked for what it projects",
            field: EVERY_INDEX_FIELD,
            index: INCLUDE_INDEX,
            select: "ALL_PROJECTED_ATTRIBUTES",
            // The keys and the one non-key attribute the index names, and not the other.
            expected: Expected::Laps(vec![
                (Some(RIDERS[0].0), every, Some(RIDERS[0].1), None),
                (Some(RIDERS[1].0), every, Some(RIDERS[1].1), None),
            ]),
        },
        Row {
            case: "the including index, asked for every attribute",
            field: EVERY_INDEX_FIELD,
            index: INCLUDE_INDEX,
            select: "ALL_ATTRIBUTES",
            expected: Expected::Refused {
                sentence: unprojected_select("ALL_ATTRIBUTES", INCLUDE_INDEX),
                relayed: true,
            },
        },
        Row {
            case: "the index that projects every attribute, asked for every attribute",
            field: EVERY_INDEX_FIELD,
            index: ALL_INDEX,
            select: "ALL_ATTRIBUTES",
            expected: Expected::Laps(vec![
                (
                    Some(RIDERS[0].0),
                    every,
                    Some(RIDERS[0].1),
                    Some(NOTE_FOR[0]),
                ),
                (
                    Some(RIDERS[1].0),
                    every,
                    Some(RIDERS[1].1),
                    Some(NOTE_FOR[1]),
                ),
            ]),
        },
        Row {
            case: "the keys-only index under a role granted that index alone",
            field: ONE_INDEX_FIELD,
            index: KEYS_ONLY_INDEX,
            select: "ALL_PROJECTED_ATTRIBUTES",
            expected: Expected::Laps(vec![
                (Some(RIDERS[0].0), every, None, None),
                (Some(RIDERS[1].0), every, None, None),
            ]),
        },
        Row {
            case: "another index under that same role",
            field: ONE_INDEX_FIELD,
            index: ALL_INDEX,
            select: "ALL_PROJECTED_ATTRIBUTES",
            expected: Expected::Refused {
                sentence: withheld(ALL_INDEX),
                relayed: false,
            },
        },
        Row {
            case: "an index read under a role granted the table alone",
            field: TABLE_ONLY_FIELD,
            index: KEYS_ONLY_INDEX,
            select: "ALL_PROJECTED_ATTRIBUTES",
            expected: Expected::Refused {
                sentence: withheld(KEYS_ONLY_INDEX),
                relayed: false,
            },
        },
        Row {
            case: "the table itself under that same role",
            field: TABLE_ONLY_FIELD,
            index: "",
            select: "",
            expected: Expected::Laps(vec![(
                Some(RIDERS[0].0),
                every,
                Some(RIDERS[0].1),
                Some(NOTE_FOR[0]),
            )]),
        },
    ];

    for row in &rows {
        let Row {
            case,
            field,
            index,
            select,
            expected,
        } = row;
        // The table read selects on the table's own partition key, every index read on the
        // attribute its indexes are keyed by.
        let key = if index.is_empty() {
            RIDERS[0].0
        } else {
            COURSE
        };
        let document = format!(
            "query B($k: String!, $i: String!, $s: String!) {{ \
             {field}(key: $k, index: $i, select: $s) \
             {{ {KEY_ATTRIBUTE} {INDEX_KEY_ATTRIBUTE} {TIME_ATTRIBUTE} {NOTE_ATTRIBUTE} }} }}"
        );
        let body = posted(
            &suite.api,
            case,
            &document,
            json!({"k": key, "i": index, "s": select}),
        )
        .await;
        match expected {
            Expected::Laps(laps) => {
                let reported = errors(&body);
                assert!(
                    reported.is_empty(),
                    "case {case:?}: expected a page and no errors, got {reported:?}"
                );
                assert_eq!(
                    &answered_laps(&body[FIELD_DATA][field]),
                    laps,
                    "case {case:?}: expected the laps the schema read projects, got {body}"
                );
            }
            Expected::Refused { sentence, relayed } => {
                refused(case, &body, field, sentence, *relayed);
            }
        }
    }

    // Every non-projected attribute is still held by the table itself: a read that reported none
    // of them reported a projection, it did not remove anything.
    for (rider, time) in RIDERS {
        let held = stored_row(&suite.router, rider).await;
        assert_eq!(
            (
                held[TIME_ATTRIBUTE]["N"].as_str(),
                held[NOTE_ATTRIBUTE]["S"].is_string()
            ),
            (Some(time.to_string().as_str()), true),
            "the table must still hold every attribute of {rider:?}, got {held}"
        );
    }
}

/// The member of the answered document the field's value sits under.
const FIELD_DATA: &str = "data";

/// The note each rider's item carries, which no index but the one projecting every attribute
/// holds.
const NOTE_FOR: [&str; 2] = ["first", "second"];

/// How the called service refuses a read of every item attribute FROM a global index that does
/// not project them all: "Global secondary index queries cannot fetch attributes from the parent
/// table" (`Query$Select` of that service's model), so the `Select` and the index the request
/// named are the sentence's variable parts.
fn unprojected_select(select: &str, index: &str) -> String {
    format!(
        "One or more parameter values were invalid: Select type {select} is not supported for \
         global secondary index {index} because its projection type is not ALL"
    )
}

/// What the resource the read addresses must name for a refusal to be about THAT index: a
/// permission the role in force does not hold is reported over the resource the call was weighed
/// on, which for an index read is the index's own ARN.
fn withheld(index: &str) -> String {
    format!("{TABLE}/index/{index}")
}

/// Assert that `body` reports exactly one field error of the called service's class whose message
/// carries `sentence`, with the field nulled — and, where the refusal is one that service
/// ANSWERED, the clause the SDK layer states around a relayed call.
fn refused(case: &str, body: &Value, field: &str, sentence: &str, relayed: bool) {
    let reported = errors(body);
    assert_eq!(
        (reported.len(), body[FIELD_DATA][field].clone()),
        (1, Value::Null),
        "case {case:?}: a refused read is reported as one field error with the field nulled, \
         got {body}"
    );
    let error = &reported[0];
    assert_eq!(
        error["errorType"].as_str(),
        Some(REFUSED_ERROR_TYPE),
        "case {case:?}: expected the class the called service's client raises, got {error}"
    );
    let message = error["message"].as_str().unwrap_or_default();
    assert!(
        message.contains(sentence),
        "case {case:?}: expected a message carrying {sentence:?}, got {message:?}"
    );
    assert_eq!(
        message.contains(RELAYED_CLAUSE),
        relayed,
        "case {case:?}: a refusal the called service answered carries {RELAYED_CLAUSE:?} and one \
         the permissions withheld carries none, got {message:?}"
    );
}

/// The laps one answer reports, each as the attributes it carries.
fn answered_laps(value: &Value) -> Vec<ReportedLap<'_>> {
    value
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|lap| {
            (
                lap[KEY_ATTRIBUTE].as_str(),
                lap[INDEX_KEY_ATTRIBUTE].as_str(),
                lap[TIME_ATTRIBUTE].as_i64(),
                lap[NOTE_ATTRIBUTE].as_str(),
            )
        })
        .collect()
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

/// The item the table holds for `rider`, through DynamoDB's own reader.
async fn stored_row(router: &MultiServiceRouter, rider: &str) -> Value {
    let read = dynamodb(
        router,
        "GetItem",
        json!({
            "TableName": TABLE,
            "Key": {KEY_ATTRIBUTE: {"S": rider}},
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

/// Mount the services, create the table with its three indexes, seed the laps, create the three
/// roles and the API that reaches the table through each of them.
async fn setup() -> Suite {
    let router = emulator();
    let table_arn = create_table(&router).await;
    seed(&router).await;
    let every_index = create_role_allowing(
        &router,
        "appsync-laps-every-index",
        &["dynamodb:Query"],
        &format!("{table_arn}/index/*"),
    )
    .await;
    let one_index = create_role_allowing(
        &router,
        "appsync-laps-one-index",
        &["dynamodb:Query"],
        &format!("{table_arn}/index/{KEYS_ONLY_INDEX}"),
    )
    .await;
    let table_only = create_role_allowing(
        &router,
        "appsync-laps-table-only",
        &["dynamodb:Query"],
        &table_arn,
    )
    .await;
    let api = create_api(&router, &[&every_index, &one_index, &table_only]).await;
    Suite { router, api }
}

/// Create the table with one index per projection type, and wait until the called service first
/// reports the table and every index of it `ACTIVE`.
async fn create_table(router: &MultiServiceRouter) -> String {
    let created = dynamodb(
        router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [{"AttributeName": KEY_ATTRIBUTE, "KeyType": "HASH"}],
            "AttributeDefinitions": [
                {"AttributeName": KEY_ATTRIBUTE, "AttributeType": "S"},
                {"AttributeName": INDEX_KEY_ATTRIBUTE, "AttributeType": "S"},
            ],
            "GlobalSecondaryIndexes": [
                {
                    "IndexName": KEYS_ONLY_INDEX,
                    "KeySchema": [{"AttributeName": INDEX_KEY_ATTRIBUTE, "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "KEYS_ONLY"},
                },
                {
                    "IndexName": INCLUDE_INDEX,
                    "KeySchema": [{"AttributeName": INDEX_KEY_ATTRIBUTE, "KeyType": "HASH"}],
                    "Projection": {
                        "ProjectionType": "INCLUDE",
                        "NonKeyAttributes": [TIME_ATTRIBUTE],
                    },
                },
                {
                    "IndexName": ALL_INDEX,
                    "KeySchema": [{"AttributeName": INDEX_KEY_ATTRIBUTE, "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "ALL"},
                },
            ],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    let arn = created["TableDescription"]["TableArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !arn.is_empty(),
        "setup: CreateTable must report the ARN the table is held under, got {created}"
    );
    // The wait is on the CONDITION the service itself reports, so nothing here depends on how
    // fast the host runs.
    let deadline = tokio::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = dynamodb(router, "DescribeTable", json!({"TableName": TABLE})).await;
        let table = &described["Table"];
        let indexes_active = table["GlobalSecondaryIndexes"]
            .as_array()
            .is_some_and(|indexes| {
                indexes.len() == 3
                    && indexes
                        .iter()
                        .all(|index| index["IndexStatus"].as_str() == Some("ACTIVE"))
            });
        if table["TableStatus"].as_str() == Some("ACTIVE") && indexes_active {
            return arn;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "setup: the table and its indexes must become ACTIVE, last read {described}"
        );
        tokio::time::sleep(POLL_SPACING).await;
    }
}

/// Put the laps the rows read, each carrying every attribute of the item.
async fn seed(router: &MultiServiceRouter) {
    for (at, (rider, time)) in RIDERS.iter().enumerate() {
        dynamodb(
            router,
            "PutItem",
            json!({
                "TableName": TABLE,
                "Item": {
                    KEY_ATTRIBUTE: {"S": rider},
                    INDEX_KEY_ATTRIBUTE: {"S": COURSE},
                    TIME_ATTRIBUTE: {"N": time.to_string()},
                    NOTE_ATTRIBUTE: {"S": NOTE_FOR[at]},
                },
            }),
        )
        .await;
    }
}

/// Create the `API_KEY` API with [`SCHEMA`], one data source per role and one resolver per data
/// source, and answer what a case drives it through.
async fn create_api(router: &MultiServiceRouter, roles: &[&str]) -> GraphqlApi {
    let (status, created) = appsync(
        router,
        "POST",
        "/v1/apis",
        Some(json!({"name": "laps", "authenticationType": "API_KEY"})),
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
    let bindings = [
        (EVERY_INDEX_SOURCE, EVERY_INDEX_FIELD, roles[0]),
        (ONE_INDEX_SOURCE, ONE_INDEX_FIELD, roles[1]),
        (TABLE_ONLY_SOURCE, TABLE_ONLY_FIELD, roles[2]),
    ];
    for (source, field, role_arn) in bindings {
        let (status, created) = appsync(
            router,
            "POST",
            &format!("/v1/apis/{api_id}/datasources"),
            Some(json!({
                "name": source,
                "type": "AMAZON_DYNAMODB",
                "serviceRoleArn": role_arn,
                "dynamodbConfig": {"tableName": TABLE, "awsRegion": REGION},
            })),
        )
        .await;
        assert_eq!(status, 200, "CreateDataSource must answer 200, got {created}");
        let (status, resolver) = appsync(
            router,
            "POST",
            &format!("/v1/apis/{api_id}/types/Query/resolvers"),
            Some(json!({
                "fieldName": field,
                "kind": "UNIT",
                "dataSourceName": source,
                "requestMappingTemplate": REQUEST_TEMPLATE,
                "responseMappingTemplate": RESPONSE_TEMPLATE,
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "CreateResolver for Query.{field} must answer 200, got {resolver}"
        );
    }
    GraphqlApi {
        api_id,
        graphql,
        api_key: key["apiKey"]["id"].as_str().unwrap_or_default().to_string(),
    }
}
