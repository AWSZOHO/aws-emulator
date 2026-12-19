// SPDX-License-Identifier: CC0-1.0

//! The DOCUMENT client of the AWS SDK a `nodejs*` runtime bundles, end to end over the wire:
//! Lambda and Amazon DynamoDB on ONE engine, a `nodejs22.x` function that ships nothing of its
//! own, and every item it reads through that client compared with what the table really holds.
//!
//! RULE: a package the runtime itself supplies is a real directory of the execution
//! environment's filesystem — its manifest and the entry module that manifest names — so
//! resolving the package answers the entry FILE inside that directory and a handler reading the
//! bundled SDK's own metadata off the resolved path finds it; and the document client that
//! package exports translates EVERY item-bearing member of a command, whichever shape the
//! operation nests it in: a single item, a LIST of items, and a MAP from a table's name to that
//! table's items alike, so what the handler is handed for one is the plain JavaScript value of
//! every attribute and what it hands over is marshalled back.
//!
//! The rows differ along what the rule generalises over: WHICH command reads the items — one
//! item by key, a list of them from a query, and a map of a table's items from a batch get —
//! and WHICH JSON class each attribute carries (text, a number, a boolean, a list, a nested map
//! and a null), because the conversion is the value's and not the command's. The closing
//! assertions read the items back through DynamoDB's own `GetItem`, so an item the handler
//! wrote through the document client is compared with the attribute values the table holds.
//!
//! The suite RUNS a handler, so it takes this target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::dynamodb_stream_event_source_delivery::{dynamodb, emulator};
use crate::event_source_mappings::{await_function_active, call};
use crate::invoke_request_id::one_invocation_stream_at_a_time;
use crate::node_invoke_run::package;

/// Where `CreateFunction` is bound, and the prefix every function request below is built on.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The function this suite creates, and a well-formed execution role ARN for it.
const FUNCTION: &str = "document-client-reader";
/// See [`FUNCTION`].
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The `Runtime` the function carries: a managed Node release that bundles the SDK.
const RUNTIME: &str = "nodejs22.x";

/// The table every read below addresses, and the two attributes its key is made of.
const TABLE: &str = "document-client-items";
/// See [`TABLE`].
const PARTITION: &str = "pk";
/// See [`TABLE`].
const SORT: &str = "sk";

/// The partition every item below is written under, so one query reads them all.
const PARTITION_VALUE: &str = "order-1";

/// One item of the table: the case it stands for, its sort key, the attribute values the table
/// holds for it, and the PLAIN JavaScript value the document client must hand a handler for
/// those attributes.
struct Held {
    case: &'static str,
    sort: &'static str,
    stored: fn() -> Value,
    plain: fn() -> Value,
}

/// The items, spanning the JSON classes an attribute carries. The stored column is the wire
/// form (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#AttributeValue")`: `S`,
/// `N`, `BOOL`, `L`, `M` and `NULL`), and the plain column the value a document client hands
/// over for it.
const HELD: &[Held] = &[
    Held {
        case: "text and a number",
        sort: "a",
        stored: || json!({ "title": { "S": "first" }, "count": { "N": "3" } }),
        plain: || json!({ "title": "first", "count": 3 }),
    },
    Held {
        case: "a boolean and a list",
        sort: "b",
        stored: || {
            json!({
                "live": { "BOOL": true },
                "tags": { "L": [{ "S": "x" }, { "N": "7" }] },
            })
        },
        plain: || json!({ "live": true, "tags": ["x", 7] }),
    },
    Held {
        case: "a nested map and a null",
        sort: "c",
        stored: || {
            json!({
                "shipping": { "M": { "city": { "S": "Berlin" }, "zone": { "N": "2" } } },
                "cancelled": { "NULL": true },
            })
        },
        plain: || json!({ "shipping": { "city": "Berlin", "zone": 2 }, "cancelled": null }),
    },
];

/// The handler the function runs: it imports the bundled document client, reads the SDK's own
/// metadata the way a program that reports which copy of a dependency it is running reads one —
/// up from the file the package resolved to until a manifest is found — and then reads the
/// items three ways, returning what the client handed it for each.
const HANDLER_SOURCE: &str = r#"
const fs = require('fs');
const path = require('path');
const { DynamoDBClient } = require('@aws-sdk/client-dynamodb');
const {
    DynamoDBDocumentClient,
    GetCommand,
    QueryCommand,
    BatchGetCommand,
    PutCommand,
} = require('@aws-sdk/lib-dynamodb');

// Which copy of the SDK is running: the manifest above the module the specifier resolved to.
function manifestOf(specifier) {
    let at = path.dirname(require.resolve(specifier));
    for (;;) {
        const candidate = path.join(at, 'package.json');
        if (fs.existsSync(candidate)) {
            return JSON.parse(fs.readFileSync(candidate, 'utf8'));
        }
        if (at === '/') {
            throw new Error('no manifest above ' + specifier);
        }
        at = path.dirname(at);
    }
}

exports.handler = async (event) => {
    const document = DynamoDBDocumentClient.from(new DynamoDBClient({ region: event.region }));
    const got = {};
    for (const key of event.keys) {
        const read = await document.send(new GetCommand({
            TableName: event.table,
            Key: { pk: event.partition, sk: key },
        }));
        got[key] = read.Item;
    }
    const queried = await document.send(new QueryCommand({
        TableName: event.table,
        KeyConditionExpression: '#p = :partition',
        ExpressionAttributeNames: { '#p': 'pk' },
        ExpressionAttributeValues: { ':partition': event.partition },
    }));
    const batch = await document.send(new BatchGetCommand({
        RequestItems: {
            [event.table]: {
                Keys: event.keys.map((key) => ({ pk: event.partition, sk: key })),
            },
        },
    }));
    // And one write made through the same client, whose plain values the table has to hold
    // as the attribute values of each one.
    await document.send(new PutCommand({ TableName: event.table, Item: event.written }));
    return {
        sdk: manifestOf('@aws-sdk/lib-dynamodb').name,
        resolved: require.resolve('@aws-sdk/lib-dynamodb'),
        got,
        queried: queried.Items,
        batch: batch.Responses[event.table],
    };
};
"#;

/// The table this suite reads, keyed on a partition and a sort key, waited out to `ACTIVE`.
async fn given_table(router: &MultiServiceRouter, case: &str) {
    let (status, created) = dynamodb(
        router,
        "CreateTable",
        &json!({
            "TableName": TABLE,
            "AttributeDefinitions": [
                { "AttributeName": PARTITION, "AttributeType": "S" },
                { "AttributeName": SORT, "AttributeType": "S" },
            ],
            "KeySchema": [
                { "AttributeName": PARTITION, "KeyType": "HASH" },
                { "AttributeName": SORT, "KeyType": "RANGE" },
            ],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateTable answered {status} {created}"
    );
    // "You can perform read and write operations only on an ACTIVE table", so the reads wait
    // for the status the clock owes rather than racing it.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
    loop {
        let (status, read) =
            dynamodb(router, "DescribeTable", &json!({ "TableName": TABLE })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeTable answered {status} {read}"
        );
        if read["Table"]["TableStatus"] == json!("ACTIVE") {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the table never became ACTIVE: {read}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

/// The item the table holds for `held`: its key beside the attribute values of its row.
fn stored_item(held: &Held) -> Value {
    let mut item = json!({
        PARTITION: { "S": PARTITION_VALUE },
        SORT: { "S": held.sort },
    });
    if let Some(members) = (held.stored)().as_object() {
        for (name, value) in members {
            item[name] = value.clone();
        }
    }
    item
}

/// The plain value a document client hands over for that item: its key beside the plain value
/// of every attribute.
fn plain_item(held: &Held) -> Value {
    let mut item = json!({ PARTITION: PARTITION_VALUE, SORT: held.sort });
    if let Some(members) = (held.plain)().as_object() {
        for (name, value) in members {
            item[name] = value.clone();
        }
    }
    item
}

/// RULE, end to end: the bundled document client reads the SDK's own manifest off the path its
/// package resolved to, and hands the handler PLAIN values for every item-bearing member of
/// every answer — one item, a list of them and a table's map of them — with the write it makes
/// read back as the attribute values the table holds.
#[tokio::test]
async fn the_bundled_document_client_reads_and_writes_plain_values() {
    let _stream = one_invocation_stream_at_a_time().await;
    let case = "the bundled document client";
    let router = emulator();
    given_table(&router, case).await;
    for held in HELD {
        let (status, written) = dynamodb(
            &router,
            "PutItem",
            &json!({ "TableName": TABLE, "Item": stored_item(held) }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: PutItem answered {status} {written}",
            held.case
        );
    }

    let created = call(
        &router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": "index.handler",
            "Timeout": 30,
            "Code": { "ZipFile": base64_zip(&package(&[("index.js", HANDLER_SOURCE)])) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: expected CreateFunction to answer 201, got {} {}",
        created.status,
        created.text()
    );
    await_function_active(&router, case, FUNCTION).await;

    // The item the handler WRITES through the document client, whose plain values span the
    // same classes the stored rows do.
    let written = json!({
        PARTITION: PARTITION_VALUE,
        SORT: "written",
        "title": "handler",
        "count": 11,
        "live": false,
        "tags": ["one", 2],
        "shipping": { "city": "Lisbon", "zone": 4 },
        "cancelled": null,
    });
    let keys: Vec<&str> = HELD.iter().map(|held| held.sort).collect();
    let answered = call(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{FUNCTION}/invocations"),
        &json!({
            "region": "us-east-1",
            "table": TABLE,
            "partition": PARTITION_VALUE,
            "keys": keys,
            "written": written,
        }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: expected HTTP 200 from Invoke, got {} {}",
        answered.status,
        answered.text()
    );
    assert_eq!(
        answered.header("x-amz-function-error"),
        None,
        "case {case:?}: the handler must run to completion, got {}",
        answered.text()
    );
    let payload = answered.json();

    // The bundled SDK's own metadata, read off the path the package resolved to.
    assert_eq!(
        payload["sdk"],
        json!("@aws-sdk/lib-dynamodb"),
        "case {case:?}: expected the bundled package's own manifest to be found above the file \
         it resolved to, got {payload}"
    );
    assert_eq!(
        payload["resolved"],
        json!("/var/runtime/node_modules/@aws-sdk/lib-dynamodb/index.js"),
        "case {case:?}: expected the package to resolve to the entry file inside its own \
         directory, got {payload}"
    );

    // What the client handed the handler for each item, read three ways.
    for held in HELD {
        let row = held.case;
        assert_eq!(
            payload["got"][held.sort],
            plain_item(held),
            "case {row:?}: expected the item read by key to carry plain values, got {payload}"
        );
    }
    let queried: Vec<Value> = HELD.iter().map(plain_item).collect();
    assert_eq!(
        payload["queried"], json!(queried),
        "case {case:?}: expected every item of the query's own list to carry plain values, got \
         {payload}"
    );
    let batched = payload["batch"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the batch answered no items: {payload}"));
    for held in HELD {
        let row = held.case;
        let expected = plain_item(held);
        assert!(
            batched.contains(&expected),
            "case {row:?}: expected the batch's own map of this table's items to carry plain \
             values, got {payload}"
        );
    }

    // And what the table HOLDS for the write the handler made through the same client: the
    // attribute values of the plain item it sent.
    let (status, read) = dynamodb(
        &router,
        "GetItem",
        &json!({
            "TableName": TABLE,
            "Key": { PARTITION: { "S": PARTITION_VALUE }, SORT: { "S": "written" } },
            "ConsistentRead": true,
        }),
    )
    .await;
    assert_eq!(status, 200, "case {case:?}: GetItem answered {status} {read}");
    assert_eq!(
        read["Item"],
        json!({
            PARTITION: { "S": PARTITION_VALUE },
            SORT: { "S": "written" },
            "title": { "S": "handler" },
            "count": { "N": "11" },
            "live": { "BOOL": false },
            "tags": { "L": [{ "S": "one" }, { "N": "2" }] },
            "shipping": { "M": { "city": { "S": "Lisbon" }, "zone": { "N": "4" } } },
            "cancelled": { "NULL": true },
        }),
        "case {case:?}: expected the table to hold the attribute values of what the handler \
         wrote as plain values, got {read}"
    );
}

/// The archive as `Code.ZipFile` carries it.
fn base64_zip(zipped: &[u8]) -> String {
    use base64::Engine as _;

    base64::engine::general_purpose::STANDARD.encode(zipped)
}
