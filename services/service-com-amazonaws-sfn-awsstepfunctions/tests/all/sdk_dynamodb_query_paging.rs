// SPDX-License-Identifier: CC0-1.0

//! A JSONata workflow that PAGES one service integration's read, driven over both
//! services' own wire protocols through the production `MultiServiceRouter` with Step
//! Functions and DynamoDB mounted on ONE engine — the shape `core/router/src/lib.rs`
//! mounts them in — so what is asserted is what a signed AWS SDK request observes.
//!
//! RULE: a variable a state ASSIGNS is read under its own name wherever the state
//! machine's expressions name it, whatever the query language's own function library
//! binds that name to — a variable and a function share one namespace in JSONata, and
//! the binding of a name shadows the one around it. So a workflow whose accumulator is
//! named for a function of the library (`$keys`, `$count`) accumulates into that
//! variable exactly as one named for nothing does, and an `Assign` that appends to it
//! produces the value it appended rather than failing the execution over a field the
//! definition wrote correctly.
//!
//! The recorded case this suite's issue was filed about — a `Task` whose `Resource` is
//! `arn:aws:states:::aws-sdk:dynamodb:query`, reading five items under one partition key
//! at `Limit` 2, feeding `LastEvaluatedKey` back as `ExclusiveStartKey` and appending
//! each page's sort keys to `$keys` — is ONE row of the table.
//!
//! The rows differ along what the rule generalises over: the NAME the accumulators are
//! assigned under (two names the library binds functions to, and two it binds nothing
//! to), how many items sit under the partition key, what page size the query asks
//! for — including a count the page size divides exactly, which pages once more for the
//! empty last page DynamoDB's own `LastEvaluatedKey` rule asks for, and a page size
//! larger than the whole partition, which pages once — and the DIRECTION the index is
//! walked in: "by default, the sort order is ascending. To reverse the order, set the
//! ScanIndexForward parameter to false" (`Query$ScanIndexForward`).
//!
//! Every row WRITES its items in an order that is neither of the two a page can report
//! ([`seeding_order`]), so the sequence the accumulator ends up holding is the one the
//! query walked rather than the one the partition happened to be filled in.

use std::sync::Arc;
use std::time::Instant;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::state_machine_lifecycle::{REGION, ROLE_ARN, SETTLE_DEADLINE, SETTLE_POLL};

/// How one service's requests are addressed on the wire, from each model's own
/// `service_info` (service shape, `sigv4Name` and the `awsJson` version its protocol
/// declares).
struct Wire {
    signing_name: &'static str,
    target_prefix: &'static str,
}

/// See [`Wire`].
const SFN: Wire = Wire {
    signing_name: "states",
    target_prefix: "AWSStepFunctions",
};
/// See [`Wire`].
const DYNAMODB: Wire = Wire {
    signing_name: "dynamodb",
    target_prefix: "DynamoDB_20120810",
};

/// The table every row reads, keyed (`pk` HASH, `sk` RANGE).
const TABLE: &str = "lines";

/// Step Functions and DynamoDB over ONE engine, so the call a task makes is served by the
/// same store this suite seeds through DynamoDB's own API.
struct Chain {
    router: MultiServiceRouter,
}

impl Chain {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_sfn_awsstepfunctions::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(
            service_com_amazonaws_dynamodb_dynamodb_20120810::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// Call one operation of one service and report `(status, body)`. The
    /// `Authorization` header's credential scope is what routes the request.
    async fn call(&self, wire: &Wire, operation: &str, body: &Value) -> (u16, Value) {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{}/aws4_request, \
             SignedHeaders=host;x-amz-target, Signature=0123456789abcdef",
            wire.signing_name
        );
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("{}.{REGION}.amazonaws.com", wire.signing_name))
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("{}.{operation}", wire.target_prefix))
            .header("authorization", authorization)
            .body(Bytes::from(body.to_string()))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                panic!(
                    "case {operation}: expected a JSON body, got {error} for {:?}",
                    String::from_utf8_lossy(&bytes)
                )
            })
        };
        (status, parsed)
    }

    /// One Step Functions call, requiring a 200.
    async fn sfn(&self, operation: &str, body: &Value) -> Value {
        let (status, parsed) = self.call(&SFN, operation, body).await;
        assert_eq!(
            status, 200,
            "case {operation}: expected 200 from Step Functions, got {status} with {parsed:?}"
        );
        parsed
    }

    /// One DynamoDB call, requiring a 200.
    async fn ddb(&self, operation: &str, body: &Value) -> Value {
        let (status, parsed) = self.call(&DYNAMODB, operation, body).await;
        assert_eq!(
            status, 200,
            "case {operation}: expected 200 from DynamoDB, got {status} with {parsed:?}"
        );
        parsed
    }

    /// The table every row reads, polled until it serves reads: "You can perform read and
    /// write operations only on an ACTIVE table".
    async fn sorted_table(&self) {
        self.ddb(
            "CreateTable",
            &json!({
                "TableName": TABLE,
                "KeySchema": [
                    { "AttributeName": "pk", "KeyType": "HASH" },
                    { "AttributeName": "sk", "KeyType": "RANGE" },
                ],
                "AttributeDefinitions": [
                    { "AttributeName": "pk", "AttributeType": "S" },
                    { "AttributeName": "sk", "AttributeType": "S" },
                ],
                "BillingMode": "PAY_PER_REQUEST",
            }),
        )
        .await;
        let began = Instant::now();
        loop {
            let described = self
                .ddb("DescribeTable", &json!({ "TableName": TABLE }))
                .await;
            if described["Table"]["TableStatus"].as_str() == Some("ACTIVE") {
                return;
            }
            assert!(
                began.elapsed() < SETTLE_DEADLINE,
                "case {TABLE:?}: the table was still not ACTIVE after the deadline, last seen as \
                 {described:?}"
            );
            std::thread::sleep(SETTLE_POLL);
        }
    }

    /// Create a state machine, start one execution of it and report the record of that
    /// execution once it has left `RUNNING`.
    async fn settled(&self, case: &str, name: &str, definition: &Value) -> Value {
        let created = self
            .sfn(
                "CreateStateMachine",
                &json!({
                    "name": name,
                    "definition": definition.to_string(),
                    "roleArn": ROLE_ARN,
                }),
            )
            .await;
        let machine = created["stateMachineArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a state machine ARN in {created}"))
            .to_string();
        let started = self
            .sfn(
                "StartExecution",
                &json!({ "stateMachineArn": machine, "name": "only", "input": "{}" }),
            )
            .await;
        let execution = started["executionArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected an execution ARN in {started}"))
            .to_string();
        let began = Instant::now();
        loop {
            let described = self
                .sfn("DescribeExecution", &json!({ "executionArn": execution }))
                .await;
            if described.get("status").and_then(Value::as_str) != Some("RUNNING") {
                return described;
            }
            assert!(
                began.elapsed() < SETTLE_DEADLINE,
                "case {case:?}: the execution was still RUNNING after the deadline, last seen as \
                 {described:?}"
            );
            std::thread::sleep(SETTLE_POLL);
        }
    }
}

/// One row: the case, the name the accumulators are assigned under, how many items sit
/// under the row's own partition key, the page size the query asks for, and whether the
/// index is walked forward.
struct Row {
    case: &'static str,
    accumulator: &'static str,
    items: usize,
    limit: usize,
    forward: bool,
}

/// The per-page `Count` sequence a partition of `items` read at `Limit` `limit` answers.
///
/// A page reports a `LastEvaluatedKey` whenever it stopped at the limit, whether or not a
/// row was left: "if LastEvaluatedKey is not empty, it does not necessarily mean that
/// there is more data in the result set. The only way to know when you have reached the
/// end of the result set is when LastEvaluatedKey is empty" (`Query$LastEvaluatedKey`).
/// So a workflow that pages until the key is absent reads one more, empty, page whenever
/// the page size divides the partition exactly.
fn page_counts(items: usize, limit: usize) -> Vec<usize> {
    let mut counts = Vec::new();
    let mut left = items;
    loop {
        let page = left.min(limit);
        counts.push(page);
        left -= page;
        if page < limit {
            return counts;
        }
    }
}

/// The sort keys seeded under one partition, in the ascending order a query reads them
/// in.
fn seeded_keys(items: usize) -> Vec<String> {
    (1..=items).map(|at| format!("line-{at:02}")).collect()
}

/// The sort keys of one partition in the order they are WRITTEN: the two ends of the
/// sequence interleaved, which is neither the ascending order a forward page reports nor
/// the descending order a reversed one does.
///
/// A partition filled in the order a page reports cannot tell a result ORDERED by the sort
/// key from one carrying the items in the order they were stored, so the keys go in
/// shuffled and every assertion below is about the order the query walked.
fn seeding_order(items: usize) -> Vec<String> {
    let keys = seeded_keys(items);
    let mut written = Vec::with_capacity(keys.len());
    let (mut front, mut back) = (0usize, keys.len());
    while front < back {
        back -= 1;
        written.push(keys[back].clone());
        if front < back {
            written.push(keys[front].clone());
            front += 1;
        }
    }
    written
}

/// The sort keys a partition of `items` reports when its index is walked in the direction
/// `forward`: "query results are always sorted by the sort key value" (`Query`), ascending
/// unless the request reverses it.
fn walked_keys(items: usize, forward: bool) -> Vec<String> {
    let mut keys = seeded_keys(items);
    if !forward {
        keys.reverse();
    }
    keys
}

/// A JSONata state machine that reads one partition of the table a page at a time,
/// appending each page's sort keys and its `Count` to variables named `<accumulator>`
/// and `<accumulator>_counts`, and feeding `LastEvaluatedKey` back as
/// `ExclusiveStartKey` until the answer carries none.
fn paging_definition(accumulator: &str, partition: &str, limit: usize, forward: bool) -> Value {
    let counts = format!("{accumulator}_counts");
    let request = format!(
        "{{% $merge([{{'TableName': '{TABLE}', 'KeyConditionExpression': 'pk = :pk', \
         'ExpressionAttributeValues': {{':pk': {{'S': '{partition}'}}}}, 'Limit': {limit}, \
         'ScanIndexForward': {forward}}}, $resume]) %}}"
    );
    // The two accumulators and the key the next page resumes from, which the state
    // machine seeds empty and the `Task` state assigns on every page.
    let seeded: Value = [
        (accumulator.to_string(), json!([])),
        (counts.clone(), json!([])),
        ("resume".to_string(), json!({})),
    ]
    .into_iter()
    .collect::<serde_json::Map<String, Value>>()
    .into();
    let assigned: Value = [
        (
            accumulator.to_string(),
            json!(format!(
                "{{% $append(${accumulator}, $states.result.Items.sk.S) %}}"
            )),
        ),
        (
            counts.clone(),
            json!(format!("{{% $append(${counts}, [$states.result.Count]) %}}")),
        ),
        (
            "resume".to_string(),
            json!(
                "{% $exists($states.result.LastEvaluatedKey) ? \
                 { 'ExclusiveStartKey': $states.result.LastEvaluatedKey } : {} %}"
            ),
        ),
    ]
    .into_iter()
    .collect::<serde_json::Map<String, Value>>()
    .into();
    json!({
        "QueryLanguage": "JSONata",
        "StartAt": "Seed",
        "States": {
            "Seed": {
                "Type": "Pass",
                "Assign": seeded,
                "Next": "Read",
            },
            "Read": {
                "Type": "Task",
                "Resource": "arn:aws:states:::aws-sdk:dynamodb:query",
                "Arguments": request,
                "Assign": assigned,
                "Next": "More",
            },
            "More": {
                "Type": "Choice",
                "Choices": [{ "Condition": "{% $exists($resume.ExclusiveStartKey) %}", "Next": "Read" }],
                "Default": "Done",
            },
            "Done": {
                "Type": "Pass",
                "Output": format!("{{% {{ 'keys': ${accumulator}, 'counts': ${counts} }} %}}"),
                "End": true,
            },
        }
    })
}

/// A paged `aws-sdk:dynamodb:query` workflow accumulates every item of the partition
/// exactly once, in the order the query walks it, whatever its accumulator is named.
#[tokio::test]
async fn a_paged_query_accumulates_each_item_once_under_any_variable_name() {
    let chain = Chain::new();
    chain.sorted_table().await;

    let rows = [
        Row {
            // The recorded case: five items read two at a time, accumulated into a
            // variable named for the library's own reader of an object's keys.
            case: "the library's own reader of an object's keys, five items at a time of two",
            accumulator: "keys",
            items: 5,
            limit: 2,
            forward: true,
        },
        Row {
            // The same partition and page size read the other way round, so the order the
            // accumulator holds is the one the query walked and not the partition's own.
            case: "the index walked backwards, five items at a time of two",
            accumulator: "keys",
            items: 5,
            limit: 2,
            forward: false,
        },
        Row {
            // A page size that divides the partition exactly, so the workflow asks for
            // one more page and is answered an empty one.
            case: "a name the library binds nothing to, four items at a time of two",
            accumulator: "gathered",
            items: 4,
            limit: 2,
            forward: true,
        },
        Row {
            // A page size that divides the partition exactly, walked backwards: the empty
            // last page is asked for whichever way the index is read.
            case: "the index walked backwards, four items at a time of two",
            accumulator: "gathered",
            items: 4,
            limit: 2,
            forward: false,
        },
        Row {
            case: "a second name the library binds a function to, three items at a time of one",
            accumulator: "count",
            items: 3,
            limit: 1,
            forward: true,
        },
        Row {
            case: "a page size larger than the whole partition",
            accumulator: "collected",
            items: 2,
            limit: 7,
            forward: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let partition = format!("order-{index}");
        for key in seeding_order(row.items) {
            chain
                .ddb(
                    "PutItem",
                    &json!({
                        "TableName": TABLE,
                        "Item": { "pk": { "S": &partition }, "sk": { "S": key } },
                    }),
                )
                .await;
        }
        let described = chain
            .settled(
                case,
                &format!("paged-{index}"),
                &paging_definition(row.accumulator, &partition, row.limit, row.forward),
            )
            .await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected SUCCEEDED, got {described:?}"
        );
        let output: Value = described
            .get("output")
            .and_then(Value::as_str)
            .map(|text| serde_json::from_str(text).expect("the output is JSON"))
            .unwrap_or_else(|| panic!("case {case:?}: expected an output in {described:?}"));
        let walked = walked_keys(row.items, row.forward);
        assert_eq!(
            output.get("keys"),
            Some(&json!(walked)),
            "case {case:?}: expected each seeded sort key once in the order the query walks \
             ({walked:?}), got {output}"
        );
        assert_eq!(
            output.get("counts"),
            Some(&json!(page_counts(row.items, row.limit))),
            "case {case:?}: expected the per-page counts of a partition of {} read at a limit of \
             {}, got {output}",
            row.items,
            row.limit
        );
    }
}
