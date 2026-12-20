// SPDX-License-Identifier: CC0-1.0

//! The Hive catalog statements that address a partition the Data Catalog ALREADY holds:
//! the one that removes its record, the one that moves the directory its objects are read
//! from, and the refusal a second registration of it answers with.
//!
//! The rules under test:
//!
//! * `ALTER TABLE <table> ADD PARTITION (<spec>)` for a partition the table already holds,
//!   written without `IF NOT EXISTS`, fails with the service's own sentence for that
//!   condition — entirely fixed text, naming neither the spec nor the table — in the caller's
//!   error category and the type the catalog layer publishes;
//! * `ALTER TABLE <table> DROP [IF EXISTS] PARTITION (<spec>), …` removes the catalog records
//!   its specs name and succeeds whether or not the table holds them, leaving every other
//!   partition and every object in the store exactly as it was: what the statement removes is
//!   the RECORD a read resolves a directory from, so the table stops reading the dropped
//!   prefix while its objects stay;
//! * `ALTER TABLE <table> PARTITION (<spec>) SET LOCATION '<uri>'` writes that record's
//!   location, so later reads of the partition come from the new prefix and the objects at the
//!   old one are left in place.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the form of
//! the partition's values, how many specs one statement states, whether it tolerates a miss,
//! and whether the table holds the partition the spec addresses at all.
//!
//! Every table and object is created over the real wire of the service that owns it, and every
//! call goes through the same `MultiServiceRouter` the emulator boots.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{QUERY_STATE_FAILED, QUERY_STATE_SUCCEEDED};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The bucket the table below keeps its data in.
const BUCKET: &str = "athena-partition-ddl";

/// Where the queries write their results.
const OUTPUT_LOCATION: &str = "s3://athena-partition-ddl/results/";

/// The database the table below is registered in.
const DATABASE: &str = "partition_ddl_db";

/// The partitioned table every suite here addresses.
const TABLE: &str = "trees";

/// The `AthenaError$ErrorCategory` of a failure the caller's own statement caused.
const USER_ERROR_CATEGORY: i64 = 2;

/// The `AthenaError$ErrorType` Athena publishes for a failure the data-catalog LAYER raises,
/// which is the class a second registration of one partition belongs to.
const CATALOG_LAYER_ERROR_TYPE: i64 = 1006;

/// The service's own sentence for a partition that is already there: entirely fixed text.
const PARTITION_ALREADY_EXISTS: &str = "Partition already exists.";

/// How long a poll waits for a started query to settle. Generous: what is asserted is the
/// state the execution reaches, never how fast the host reached it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How long one poll sleeps before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// A SigV4 `Authorization` header naming `service` in its credential scope — the routing key
/// the router claims a request by. Nothing is verified: this harness turns request
/// authentication off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host;x-amz-target, Signature=not-verified"
    )
}

/// Athena, Glue and Amazon S3 mounted on ONE shared engine, the way the router mounts every
/// service.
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

/// One call to `service`, and the status and body it answered.
async fn call(
    router: &MultiServiceRouter,
    service: &str,
    target: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = if service == "athena" {
        crate::harness::athena_request(crate::harness::ACCOUNT_ACCESS_KEY_ID, operation, body)
    } else {
        crate::harness::aws_json_request(service, target, operation, body)
    };
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One Athena call that must answer 200.
async fn athena_ok(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, parsed) = call(router, "athena", "AmazonAthena", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Athena {operation} must answer 200, got {status} with {parsed}"
    );
    parsed
}

/// One Glue call, and the status and body it answered.
async fn glue(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    call(router, "glue", "AWSGlue", operation, body).await
}

/// Write one object at `path`, which for a bare bucket name creates the bucket.
async fn s3_put(router: &MultiServiceRouter, case: &str, path: &str, body: &str) {
    let request = http::Request::builder()
        .method("PUT")
        .uri(path)
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", authorization("s3"))
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    assert!(
        response.status().is_success(),
        "case {case:?}: writing s3://{path} must succeed, got {}",
        response.status()
    );
}

/// Whether the object at `path` is served, which is what says it is still in the store.
async fn s3_holds(router: &MultiServiceRouter, path: &str) -> bool {
    let request = http::Request::builder()
        .method("GET")
        .uri(path)
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", authorization("s3"))
        .body(bytes::Bytes::new())
        .expect("a well-formed request");
    router.dispatch(request).await.status().is_success()
}

/// Start one query and answer the `QueryExecutionId` it minted.
async fn start(router: &MultiServiceRouter, case: &str, sql: &str) -> String {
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
    answer["QueryExecutionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a query execution id, got {answer}"))
        .to_string()
}

/// The `QueryExecution` of `id` once it is TERMINAL, polled until it is or
/// [`SETTLE_DEADLINE`] passes — the completion is owed a span after the submit, so what is
/// waited for is the condition and never a fixed time.
async fn settled(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let started = Instant::now();
    loop {
        let body = athena_ok(
            router,
            case,
            "GetQueryExecution",
            &json!({ "QueryExecutionId": id }),
        )
        .await;
        let execution = body["QueryExecution"].clone();
        let state = execution["Status"]["State"].as_str().unwrap_or_default();
        if state == QUERY_STATE_SUCCEEDED || state == QUERY_STATE_FAILED {
            return execution;
        }
        assert!(
            started.elapsed() < SETTLE_DEADLINE,
            "case {case:?}: the execution never reached a terminal state, last saw {execution}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Run `sql` to a terminal state and answer the execution it settled as, with the id on it.
async fn run(router: &MultiServiceRouter, case: &str, sql: &str) -> Value {
    let id = start(router, case, sql).await;
    let mut execution = settled(router, case, &id).await;
    execution["QueryExecutionId"] = json!(id);
    execution
}

/// Run `sql`, require it SUCCEEDED, and answer the execution.
async fn run_ok(router: &MultiServiceRouter, case: &str, sql: &str) -> Value {
    let execution = run(router, case, sql).await;
    assert_eq!(
        execution["Status"]["State"].as_str(),
        Some(QUERY_STATE_SUCCEEDED),
        "case {case:?}: {sql} must succeed, got {execution}"
    );
    execution
}

/// One row of a result set, as the text each of its values carries.
type ResultRow = Vec<Option<String>>;

/// The DATA rows one read reports, as the text of each value.
async fn read_rows(router: &MultiServiceRouter, case: &str, sql: &str) -> Vec<ResultRow> {
    let execution = run_ok(router, case, sql).await;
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
        .map(|row| {
            row["Data"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|datum| datum["VarCharValue"].as_str().map(str::to_string))
                .collect()
        })
        .collect()
}

/// The partition values Glue holds for the suite's table, in the catalog's own order.
async fn held_partitions(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, listed) = glue(
        router,
        "GetPartitions",
        &json!({ "DatabaseName": DATABASE, "TableName": TABLE }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetPartitions must answer 200, got {status} with {listed}"
    );
    listed["Partitions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|partition| {
            partition["Values"]
                .as_array()
                .and_then(|values| values.first())
                .and_then(|value| value.as_str())
                .map(str::to_string)
        })
        .collect()
}

/// Where Glue holds the partition `value` of the suite's table, or `None` for one it holds no
/// record of.
async fn partition_location(router: &MultiServiceRouter, value: &str) -> Option<String> {
    let (status, held) = glue(
        router,
        "GetPartition",
        &json!({
            "DatabaseName": DATABASE,
            "TableName": TABLE,
            "PartitionValues": [value],
        }),
    )
    .await;
    if status != 200 {
        return None;
    }
    held["Partition"]["StorageDescriptor"]["Location"]
        .as_str()
        .map(str::to_string)
}

/// The objects the suite's table holds, as the prefix they sit under and the delimited text
/// under it. The last is at a prefix NO partition of the table is registered under, which is
/// where the relocation suite moves a partition to.
const OBJECTS: [(&str, &str); 4] = [
    ("data/trees/dt=1", "1,alder\n"),
    ("data/trees/dt=3", "3,birch\n"),
    ("data/trees/dt=7", "7,cedar\n"),
    ("elsewhere/dt=1", "11,dogwood\n"),
];

/// Stand the suite's database, objects and table up, with the partitions `registered`
/// recorded, each over the wire of the service that owns it.
async fn seeded(registered: &[&str]) -> MultiServiceRouter {
    let router = emulator();
    s3_put(&router, "setup", &format!("/{BUCKET}"), "").await;
    for (prefix, body) in OBJECTS {
        s3_put(&router, "setup", &format!("/{BUCKET}/{prefix}/rows.csv"), body).await;
    }
    run_ok(
        &router,
        "setup",
        &format!("CREATE DATABASE `{DATABASE}` LOCATION 's3://{BUCKET}/db/'"),
    )
    .await;
    run_ok(
        &router,
        "setup",
        &format!(
            "CREATE EXTERNAL TABLE `{DATABASE}`.`{TABLE}` (`id` int, `name` string) \
             PARTITIONED BY (`dt` string) ROW FORMAT DELIMITED FIELDS TERMINATED BY ',' \
             STORED AS TEXTFILE LOCATION 's3://{BUCKET}/data/{TABLE}/'"
        ),
    )
    .await;
    for value in registered {
        run_ok(
            &router,
            "setup",
            &format!(
                "ALTER TABLE `{DATABASE}`.`{TABLE}` ADD PARTITION (dt = '{value}')"
            ),
        )
        .await;
    }
    router
}

/// RULE: a registration of a partition the table ALREADY holds, written without
/// `IF NOT EXISTS`, fails with the service's own sentence for that condition — entirely fixed
/// text, naming neither the spec nor the table — in the caller's error category and the type
/// the catalog layer publishes.
///
/// The rows differ along the form of the partition's value and how the statement writes the
/// table's name, which is what the message must NOT carry anything of.
#[tokio::test]
async fn a_second_registration_of_one_partition_states_the_fixed_sentence() {
    let router = seeded(&["1", "3"]).await;

    // (case, the statement's own table name, the spec it states)
    let cases: Vec<(&str, String, &str)> = vec![
        (
            "a quoted, qualified name and a quoted value",
            format!("`{DATABASE}`.`{TABLE}`"),
            "dt = '1'",
        ),
        (
            "the bare table name, resolved against the query's database",
            TABLE.to_string(),
            "dt = '3'",
        ),
        (
            "a value written with no quotes at all",
            format!("`{DATABASE}`.`{TABLE}`"),
            "dt = 1",
        ),
    ];

    for (case, name, spec) in cases {
        let execution = run(
            &router,
            case,
            &format!("ALTER TABLE {name} ADD PARTITION ({spec})"),
        )
        .await;
        assert_eq!(
            execution["Status"]["State"].as_str(),
            Some(QUERY_STATE_FAILED),
            "case {case:?}: a second registration must fail, got {execution}"
        );
        let error = execution["Status"]["AthenaError"].clone();
        assert_eq!(
            (
                error["ErrorMessage"].as_str(),
                error["ErrorCategory"].as_i64(),
                error["ErrorType"].as_i64(),
            ),
            (
                Some(PARTITION_ALREADY_EXISTS),
                Some(USER_ERROR_CATEGORY),
                Some(CATALOG_LAYER_ERROR_TYPE),
            ),
            "case {case:?}: expected {PARTITION_ALREADY_EXISTS:?} in the catalog-layer class, \
             got {error}"
        );
    }

    // Nothing was removed or rewritten by a refused registration.
    let held = held_partitions(&router, "the partitions after the refusals").await;
    assert_eq!(
        held,
        vec!["1".to_string(), "3".to_string()],
        "case the partitions after the refusals: got {held:?}"
    );
}

/// One row of the removal table: the statement's `DROP` clauses, and the partitions the table
/// must hold once it ran.
struct Removal {
    /// What the row is.
    case: &'static str,
    /// The clauses the statement states after `DROP`.
    clauses: &'static str,
    /// The partition values the catalog must hold afterwards, in its own order.
    left: &'static [&'static str],
}

/// RULE: `ALTER TABLE … DROP PARTITION` removes the catalog records its specs name and
/// succeeds whether or not the table holds them, leaving every other partition where it was.
///
/// The rows differ along whether the table holds the partition the spec addresses, how many
/// specs one statement states, whether it tolerates a miss (`IF EXISTS`), the form of the
/// value, and whether the statement closes with `PURGE`.
#[tokio::test]
async fn a_removal_drops_the_records_it_names_and_succeeds_whatever_the_table_holds() {
    let router = seeded(&["1", "3", "7"]).await;

    let rows: Vec<Removal> = vec![
        Removal {
            case: "a value the table does not have at all",
            clauses: "PARTITION (dt = '9')",
            left: &["1", "3", "7"],
        },
        Removal {
            case: "a value the table does not have, tolerated",
            clauses: "IF EXISTS PARTITION (dt = '9')",
            left: &["1", "3", "7"],
        },
        Removal {
            case: "a partition the table holds",
            clauses: "PARTITION (dt = '7')",
            left: &["1", "3"],
        },
        Removal {
            case: "two specs in one statement, one of them a miss, purged",
            clauses: "PARTITION (dt = 3), PARTITION (dt = '9') PURGE",
            left: &["1"],
        },
    ];

    for row in &rows {
        let execution = run(
            &router,
            row.case,
            &format!(
                "ALTER TABLE `{DATABASE}`.`{TABLE}` DROP {}",
                row.clauses
            ),
        )
        .await;
        assert_eq!(
            (
                execution["Status"]["State"].as_str(),
                execution["Status"]["AthenaError"].clone(),
            ),
            (Some(QUERY_STATE_SUCCEEDED), Value::Null),
            "case {:?}: the removal must succeed carrying no error, got {execution}",
            row.case
        );
        // The statement DEFINES catalog objects, which is the class Athena puts its form in.
        assert_eq!(
            execution["StatementType"].as_str(),
            Some("DDL"),
            "case {:?}: expected a DDL statement, got {execution}",
            row.case
        );
        let held = held_partitions(&router, row.case).await;
        let expected: Vec<String> = row.left.iter().map(|value| (*value).to_string()).collect();
        assert_eq!(
            held, expected,
            "case {:?}: expected the catalog to hold {expected:?}, got {held:?}",
            row.case
        );
    }

    // The DATA of a dropped partition is left exactly where it was: the statement removes the
    // record a read resolves a directory from, so the table stops reading there and the
    // objects stay for whoever else reads them.
    for (prefix, _) in OBJECTS {
        let path = format!("/{BUCKET}/{prefix}/rows.csv");
        assert!(
            s3_holds(&router, &path).await,
            "case the objects after the removals: s3:/{path} must still be served"
        );
    }
    let read = read_rows(
        &router,
        "the table after the removals",
        &format!("SELECT id, name, dt FROM `{DATABASE}`.`{TABLE}` ORDER BY id"),
    )
    .await;
    assert_eq!(
        read,
        vec![vec![
            Some("1".to_string()),
            Some("alder".to_string()),
            Some("1".to_string()),
        ]],
        "case the table after the removals: only the partition still registered may be read, \
         got {read:?}"
    );

    // And with every record gone the table reads nothing at all, though its objects are all
    // still there: a partition of such a table IS its catalog record.
    run_ok(
        &router,
        "the last partition dropped",
        &format!("ALTER TABLE `{DATABASE}`.`{TABLE}` DROP PARTITION (dt = '1')"),
    )
    .await;
    let empty = read_rows(
        &router,
        "the table with no partition left",
        &format!("SELECT id, name, dt FROM `{DATABASE}`.`{TABLE}` ORDER BY id"),
    )
    .await;
    assert!(
        empty.is_empty(),
        "case the table with no partition left: expected no row, got {empty:?}"
    );
}

/// RULE: `ALTER TABLE … PARTITION … SET LOCATION` writes that partition's own location, so
/// later reads of it come from the new prefix while the objects at the old one stay in place;
/// a spec the table holds no partition for addresses no record to move.
#[tokio::test]
async fn setting_a_partitions_location_moves_its_reads_and_keeps_the_old_objects() {
    let router = seeded(&["1", "3"]).await;

    let moved = format!("s3://{BUCKET}/elsewhere/dt=1/");
    run_ok(
        &router,
        "the partition moved to another prefix",
        &format!(
            "ALTER TABLE `{DATABASE}`.`{TABLE}` PARTITION (dt = '1') SET LOCATION '{moved}'"
        ),
    )
    .await;

    // The record the catalog holds is the one every reader resolves the directory from.
    let held = partition_location(&router, "1").await;
    assert_eq!(
        held.as_deref(),
        Some(format!("s3://{BUCKET}/elsewhere/dt=1").as_str()),
        "case the moved partition: expected the record to name the new prefix, got {held:?}"
    );

    // The read comes from the NEW prefix, and the partition that was not moved still reads
    // from its own directory.
    let read = read_rows(
        &router,
        "the table after the move",
        &format!("SELECT id, name, dt FROM `{DATABASE}`.`{TABLE}` ORDER BY id"),
    )
    .await;
    assert_eq!(
        read,
        vec![
            vec![
                Some("3".to_string()),
                Some("birch".to_string()),
                Some("3".to_string()),
            ],
            vec![
                Some("11".to_string()),
                Some("dogwood".to_string()),
                Some("1".to_string()),
            ],
        ],
        "case the table after the move: expected the new prefix's rows under dt=1, got {read:?}"
    );

    // The objects at the OLD prefix are untouched: the statement moved a pointer and no data.
    let path = format!("/{BUCKET}/data/{TABLE}/dt=1/rows.csv");
    assert!(
        s3_holds(&router, &path).await,
        "case the old prefix: s3:/{path} must still be served"
    );

    // A spec the table holds no partition for addresses no record to move.
    let refused = run(
        &router,
        "a spec the table holds no partition for",
        &format!(
            "ALTER TABLE `{DATABASE}`.`{TABLE}` PARTITION (dt = '9') \
             SET LOCATION 's3://{BUCKET}/elsewhere/dt=1/'"
        ),
    )
    .await;
    assert_eq!(
        (
            refused["Status"]["State"].as_str(),
            refused["Status"]["AthenaError"]["ErrorMessage"].as_str(),
        ),
        (Some(QUERY_STATE_FAILED), Some("Partition [9] not found")),
        "case a spec the table holds no partition for: expected the catalog's not-found \
         sentence, got {refused}"
    );
}
