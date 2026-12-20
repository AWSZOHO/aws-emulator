// SPDX-License-Identifier: CC0-1.0

//! WHICH objects at a table's location a query reads: the ones the object store can serve.
//!
//! The rule under test: an object whose storage class holds no copy a read can reach is one
//! Amazon S3 itself refuses to read — "the storage class of the object can't be `GLACIER` or
//! `DEEP_ARCHIVE` unless you first restore a copy of the object", the condition `GetObject`
//! answers `InvalidObjectState` for — so a query over the table SKIPS it instead of answering
//! with rows nothing could retrieve, and reads every object of a class the store serves
//! directly. A restore makes the archived copy available for as long as it lasts, and a query
//! then reads it like any other object.
//!
//! The suite is a TABLE over the storage classes `StorageClass` declares
//! (`smithy_query(query="shape",shape="StorageClass")` on the Amazon S3 model): the two
//! archive classes, the instant-retrieval class next to the first of them, and the other
//! classes a write may name — including the ones the reported issue never cited.
//!
//! Athena, Glue and Amazon S3 are mounted on ONE shared engine and driven over the wire the
//! production front door uses.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{QUERY_STATE_FAILED, QUERY_STATE_SUCCEEDED};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The bucket the table below keeps its data in.
const BUCKET: &str = "athena-archived-objects";

/// Where the queries write their results.
const OUTPUT_LOCATION: &str = "s3://athena-archived-objects/results/";

/// The database the table below is registered in.
const DATABASE: &str = "archived_db";

/// The table every row of the suite writes one object under.
const TABLE: &str = "readings";

/// How long a poll waits for a started query to settle, and for a restore to fall due.
/// Generous: what is asserted is the CONDITION, never how fast the host reached it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How long one poll sleeps before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// A SigV4 `Authorization` header naming `service` in its credential scope. Nothing is
/// verified: this harness turns request authentication off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host;x-amz-target, Signature=not-verified"
    )
}

/// Athena, Glue and Amazon S3 mounted on ONE shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_athena_amazonathena::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// One Athena call that must answer 200.
async fn athena_ok(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let request =
        crate::harness::athena_request(crate::harness::ACCOUNT_ACCESS_KEY_ID, operation, body);
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "case {case:?}: Athena {operation} must answer 200, got {status} with {parsed}"
    );
    parsed
}

/// One Amazon S3 request, and the status it answered.
async fn s3(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> u16 {
    let mut request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", authorization("s3"));
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    router.dispatch(request).await.status().as_u16()
}

/// Run `sql` to a terminal state and answer the execution it settled as, with its id on it.
async fn run(router: &MultiServiceRouter, case: &str, sql: &str) -> Value {
    let answer = athena_ok(
        router,
        case,
        "StartQueryExecution",
        &json!({
            "QueryString": sql,
            "QueryExecutionContext": { "Database": DATABASE },
            "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
        }),
    )
    .await;
    let id = answer["QueryExecutionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a query execution id, got {answer}"))
        .to_string();
    let started = Instant::now();
    loop {
        let body = athena_ok(
            router,
            case,
            "GetQueryExecution",
            &json!({ "QueryExecutionId": &id }),
        )
        .await;
        let mut execution = body["QueryExecution"].clone();
        let state = execution["Status"]["State"].as_str().unwrap_or_default();
        if state == QUERY_STATE_SUCCEEDED || state == QUERY_STATE_FAILED {
            execution["QueryExecutionId"] = json!(id);
            return execution;
        }
        assert!(
            started.elapsed() < SETTLE_DEADLINE,
            "case {case:?}: the execution never reached a terminal state, last saw {execution}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The ids the table reads, in order, for a statement that must SUCCEED.
async fn read_ids(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let execution = run(
        router,
        case,
        &format!("SELECT id FROM `{DATABASE}`.`{TABLE}` ORDER BY id"),
    )
    .await;
    assert_eq!(
        execution["Status"]["State"].as_str(),
        Some(QUERY_STATE_SUCCEEDED),
        "case {case:?}: the read must succeed, got {execution}"
    );
    let id = execution["QueryExecutionId"].as_str().unwrap_or_default();
    let body = athena_ok(
        router,
        case,
        "GetQueryResults",
        &json!({ "QueryExecutionId": id, "MaxResults": 200 }),
    )
    .await;
    body["ResultSet"]["Rows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        // A statement whose results are ROWS reports the column labels in front of them.
        .skip(1)
        .filter_map(|row| {
            row["Data"]
                .as_array()
                .and_then(|data| data.first())
                .and_then(|datum| datum["VarCharValue"].as_str())
                .map(str::to_string)
        })
        .collect()
}

/// One object of the table: the id its single row carries, the storage class it is stored in,
/// and whether a read of the table can reach it.
struct Stored {
    /// The id the object's one row carries, which is also the key it is stored under.
    id: &'static str,
    /// The `StorageClass` the write names.
    storage_class: &'static str,
    /// Whether a query over the table answers with that row.
    readable: bool,
}

/// RULE: a query reads the objects at a table's location whose bytes the object store can
/// serve, and skips the ones held in a class that keeps no such copy.
#[tokio::test]
async fn a_read_skips_the_objects_whose_storage_class_serves_no_copy() {
    let router = emulator();
    assert!(
        (200..300).contains(&s3(&router, "PUT", &format!("/{BUCKET}"), &[], "").await),
        "setup: the bucket must be created"
    );

    // Every value `StorageClass` declares that a write of a general-purpose bucket may name,
    // with the two archive classes among them. The classes of the other bucket types
    // (`EXPRESS_ONEZONE`, `OUTPOSTS`, `SNOW`, the backup and file-system ones) name no class a
    // write here is stored in.
    let objects: Vec<Stored> = vec![
        Stored {
            id: "1",
            storage_class: "STANDARD",
            readable: true,
        },
        Stored {
            id: "2",
            storage_class: "GLACIER",
            readable: false,
        },
        Stored {
            id: "3",
            storage_class: "GLACIER_IR",
            readable: true,
        },
        Stored {
            id: "4",
            storage_class: "DEEP_ARCHIVE",
            readable: false,
        },
        Stored {
            id: "5",
            storage_class: "STANDARD_IA",
            readable: true,
        },
        Stored {
            id: "6",
            storage_class: "ONEZONE_IA",
            readable: true,
        },
        Stored {
            id: "7",
            storage_class: "INTELLIGENT_TIERING",
            readable: true,
        },
        Stored {
            id: "8",
            storage_class: "REDUCED_REDUNDANCY",
            readable: true,
        },
    ];

    for object in &objects {
        let status = s3(
            &router,
            "PUT",
            &format!("/{BUCKET}/data/{TABLE}/part-{}.csv", object.id),
            &[("x-amz-storage-class", object.storage_class)],
            &format!("{},{}\n", object.id, object.storage_class),
        )
        .await;
        assert!(
            (200..300).contains(&status),
            "setup: the {} object must be stored, got {status}",
            object.storage_class
        );
    }

    let setup = run(
        &router,
        "setup",
        &format!("CREATE DATABASE `{DATABASE}` LOCATION 's3://{BUCKET}/db/'"),
    )
    .await;
    assert_eq!(
        setup["Status"]["State"].as_str(),
        Some(QUERY_STATE_SUCCEEDED),
        "setup: the database must be created, got {setup}"
    );
    let setup = run(
        &router,
        "setup",
        &format!(
            "CREATE EXTERNAL TABLE `{DATABASE}`.`{TABLE}` (`id` int, `tier` string) \
             ROW FORMAT DELIMITED FIELDS TERMINATED BY ',' STORED AS TEXTFILE \
             LOCATION 's3://{BUCKET}/data/{TABLE}/'"
        ),
    )
    .await;
    assert_eq!(
        setup["Status"]["State"].as_str(),
        Some(QUERY_STATE_SUCCEEDED),
        "setup: the table must be registered, got {setup}"
    );

    let read = read_ids(&router, "the objects the store can serve").await;
    let expected: Vec<String> = objects
        .iter()
        .filter(|object| object.readable)
        .map(|object| object.id.to_string())
        .collect();
    assert_eq!(
        read, expected,
        "case \"the objects the store can serve\": expected the rows {expected:?}, got {read:?}"
    );

    // A RESTORE makes the archived copy available, and a read then goes through it like any
    // other object: the restore is due a span after the call, so what is waited on is the
    // condition — the row turning up — and never a span.
    let status = s3(
        &router,
        "POST",
        &format!("/{BUCKET}/data/{TABLE}/part-2.csv?restore"),
        &[("content-type", "application/xml")],
        "<RestoreRequest><Days>2</Days></RestoreRequest>",
    )
    .await;
    assert!(
        (200..300).contains(&status),
        "case \"a restored archived object\": the restore must be accepted, got {status}"
    );
    let mut restored = expected.clone();
    restored.push("2".to_string());
    restored.sort();
    let started = Instant::now();
    loop {
        let read = read_ids(&router, "a restored archived object").await;
        if read == restored {
            break;
        }
        assert!(
            started.elapsed() < SETTLE_DEADLINE,
            "case \"a restored archived object\": expected the rows {restored:?}, last read \
             {read:?}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}
