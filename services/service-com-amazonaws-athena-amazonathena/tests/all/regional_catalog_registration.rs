// SPDX-License-Identifier: CC0-1.0

//! WHICH Region's Data Catalog a Hive DDL statement registers a relation in, driven end to
//! end over the wire with Lake Formation mounted beside Athena, Glue and Amazon S3.
//!
//! THE RULE UNDER TEST: the AWS Glue Data Catalog is REGIONAL, so the database and the
//! relation a DDL statement registers are records of the catalog of the Region the
//! SUBMISSION was served in — the catalog the caller's own Glue endpoint in that Region
//! reads, and the one Lake Formation renders that Region's grants over. That holds for the
//! `default` database a Data Catalog HAS in every Region before any create has written one
//! exactly as it holds for a database a statement created: a relation registered in it has
//! to land in the catalog of the submission's own Region, not in the catalog of whatever
//! Region an in-process writer with no Region of its own would fall back to.
//!
//! WHY LAKE FORMATION IS MOUNTED: a Data Catalog table is a Lake Formation resource, and
//! the grants it is created carrying — its creator's, and the defaults its parent database
//! hands the tables created in it — are rendered from the tables of THAT Region's catalog.
//! So a relation registered in another Region's catalog is one no grant of the caller's
//! reaches, and the query over it settles FAILED reporting the relation as absent. That is
//! the end-to-end consequence each row asserts, beside Glue's own regional read of the
//! record.
//!
//! The rows differ along what the rule generalises over: the Region the submission is
//! served in (including the Region an unsigned call is served in and three others), whether
//! the database is the one the catalog HAS or one the statement created, and whether the
//! relation under test is an external table or a view over one.
//!
//! Each row runs against an emulator of its own, so what one row's Region wrote cannot
//! answer another's. Nothing here asserts on the wall clock: a started execution is polled
//! until it is terminal.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    QUERY_STATE_QUEUED, QUERY_STATE_RUNNING, QUERY_STATE_SUCCEEDED,
};
use smithy_server_runtime::MultiServiceRouter;

/// The access key id every request here signs with: the account's own published
/// credential, which is the principal the Data Catalog records as the creator of what a
/// statement registers.
const ACCESS_KEY_ID: &str = "AKIDEXAMPLE";

/// The database a Data Catalog HAS in every Region, which no create wrote.
const CATALOG_DEFAULT_DATABASE: &str = "default";

/// The columns every table here declares, and the object its rows come from.
const DATA: &str = "1,alpha\n2,beta\n";

/// The rows a read of such a table serves, in `id` order.
fn expected_rows() -> Vec<Vec<String>> {
    vec![
        vec!["1".to_string(), "alpha".to_string()],
        vec!["2".to_string(), "beta".to_string()],
    ]
}

/// How long a poll waits for a started query to settle. Generous: what is asserted is that
/// the execution reaches a terminal state, never how fast the host got there.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How long one poll sleeps before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// A SigV4 `Authorization` header naming `service` in `region`'s credential scope — the
/// routing key the router claims a request by, and the Region it is served in. Nothing is
/// verified: this harness turns request authentication off.
fn authorization(service: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={ACCESS_KEY_ID}/20260101/{region}/{service}/aws4_request, \
         SignedHeaders=host;x-amz-target, Signature=not-verified"
    )
}

/// Athena, Glue, Amazon S3 and Lake Formation mounted on ONE shared engine, the way the
/// router mounts every service: the catalog Glue holds is the catalog Athena resolves
/// against, the objects Amazon S3 holds are the data it reads, and Lake Formation is what
/// governs a read of a Data Catalog table.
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
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_lakeformation_awslakeformation::EmulatedService::new(engine),
    );
    router
}

/// One Amazon S3 path-style write, served in `region`.
async fn s3_put(router: &MultiServiceRouter, case: &str, region: &str, path: &str, body: &str) {
    let request = http::Request::builder()
        .method("PUT")
        .uri(path)
        .header("host", format!("s3.{region}.amazonaws.com"))
        .header("authorization", authorization("s3", region))
        .body(bytes::Bytes::from(body.as_bytes().to_vec()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    assert!(
        (200..300).contains(&status),
        "case {case:?}: writing s3:/{path} in {region} must succeed, got {status} with {:?}",
        String::from_utf8_lossy(response.body())
    );
}

/// One Glue call (`awsJson1_1` under the target prefix `AWSGlue`) addressed to `region`'s
/// endpoint, as its status and body.
async fn glue(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("glue.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSGlue.{operation}"))
        .header("authorization", authorization("glue", region))
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One Athena call on this service's own `restJson1` routes, addressed to `region`'s
/// endpoint, which must answer 200.
async fn athena_ok(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let request = crate::harness::athena_request_in(region, ACCESS_KEY_ID, operation, body);
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "case {case:?}: Athena {operation} in {region} must answer 200, got {status} with \
         {parsed}"
    );
    parsed
}

/// Submit `sql` in `region`, with `database` as the statement's `QueryExecutionContext`,
/// and answer the `QueryExecution` once it is terminal.
///
/// The CONDITION is what is waited on: every look asks the service what state the execution
/// is in, and the deadline is far above the span a completion falls due after.
async fn settled(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    database: &str,
    sql: &str,
) -> (String, Value) {
    let started = athena_ok(
        router,
        case,
        region,
        "StartQueryExecution",
        &json!({
            "QueryString": sql,
            "QueryExecutionContext": { "Database": database, "Catalog": "AwsDataCatalog" },
            "ResultConfiguration": { "OutputLocation": results_location(region) },
        }),
    )
    .await;
    let id = started["QueryExecutionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected an execution id, got {started}"))
        .to_string();
    let began = Instant::now();
    loop {
        let read = athena_ok(
            router,
            case,
            region,
            "GetQueryExecution",
            &json!({ "QueryExecutionId": id }),
        )
        .await;
        let execution = read["QueryExecution"].clone();
        let state = execution["Status"]["State"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if state != QUERY_STATE_QUEUED && state != QUERY_STATE_RUNNING {
            return (id, execution);
        }
        assert!(
            began.elapsed() < SETTLE_DEADLINE,
            "case {case:?}: expected {sql:?} to settle, got {execution}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Run `sql` and require that it SUCCEEDED, answering the execution's id.
async fn succeeds(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    database: &str,
    sql: &str,
) -> String {
    let (id, execution) = settled(router, case, region, database, sql).await;
    assert_eq!(
        execution["Status"]["State"].as_str(),
        Some(QUERY_STATE_SUCCEEDED),
        "case {case:?}: expected {sql:?} to succeed in {region}, got {}",
        execution["Status"]
    );
    id
}

/// The data rows the execution `id` answered with, without the label row a DML result set
/// opens with.
async fn rows_of(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    id: &str,
) -> Vec<Vec<String>> {
    let body = athena_ok(
        router,
        case,
        region,
        "GetQueryResults",
        &json!({ "QueryExecutionId": id, "MaxResults": 100 }),
    )
    .await;
    body["ResultSet"]["Rows"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .skip(1)
        .map(|row| {
            row["Data"]
                .as_array()
                .unwrap_or(&Vec::new())
                .iter()
                .map(|datum| datum["VarCharValue"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .collect()
}

/// The bucket a row's Region keeps its data and its results in.
fn bucket(region: &str) -> String {
    format!("athena-regional-catalog-{region}")
}

/// Where a row's queries write their results.
fn results_location(region: &str) -> String {
    format!("s3://{}/results/", bucket(region))
}

/// Where a row's table keeps its data.
fn data_location(region: &str) -> String {
    format!("s3://{}/data/", bucket(region))
}

/// One row: the Region the submission is served in, the database the statement registers the
/// relation in, and whether the relation under test is a view over the table.
struct Row {
    case: &'static str,
    region: &'static str,
    /// The database a `CREATE DATABASE` registers for this row, or `None` for the database
    /// the Data Catalog HAS in every Region.
    created_database: Option<&'static str>,
    /// Whether the relation read back and queried is a VIEW over the table rather than the
    /// table itself.
    view: bool,
}

/// The rows: the same rule over four Regions, both kinds of database, and both kinds of
/// relation.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the catalog's own database, in the Region an unsigned call is served in",
            region: "us-east-1",
            created_database: None,
            view: false,
        },
        Row {
            case: "the catalog's own database, in another Region",
            region: "us-west-2",
            created_database: None,
            view: false,
        },
        Row {
            case: "a view in the catalog's own database, in a third Region",
            region: "eu-central-1",
            created_database: None,
            view: true,
        },
        Row {
            case: "a database the statement created, in a fourth Region",
            region: "ap-southeast-2",
            created_database: Some("regional_catalog_lake"),
            view: false,
        },
    ]
}

/// The body a bucket create carries: a Region other than the one an unconstrained create is
/// served in has to be named, which is the constraint Amazon S3 states for it.
fn create_bucket_body(region: &str) -> String {
    if region == "us-east-1" {
        return String::new();
    }
    format!(
        "<CreateBucketConfiguration><LocationConstraint>{region}</LocationConstraint>\
         </CreateBucketConfiguration>"
    )
}

/// The relation a DDL statement registers is a record of the catalog of the Region the
/// submission was served in — the `default` database the catalog HAS included — so Glue's
/// own endpoint in that Region reads it back and a query over it is served the rows at its
/// location.
#[tokio::test]
async fn a_ddl_relation_is_registered_in_the_catalog_of_the_submissions_region() {
    for row in rows() {
        let case = row.case;
        let region = row.region;
        let router = emulator();
        let held = bucket(region);
        s3_put(
            &router,
            case,
            region,
            &format!("/{held}"),
            &create_bucket_body(region),
        )
        .await;
        s3_put(
            &router,
            case,
            region,
            &format!("/{held}/data/rows.csv"),
            DATA,
        )
        .await;

        let database = row.created_database.unwrap_or(CATALOG_DEFAULT_DATABASE);
        if let Some(created) = row.created_database {
            succeeds(
                &router,
                case,
                region,
                CATALOG_DEFAULT_DATABASE,
                &format!("CREATE DATABASE `{created}`"),
            )
            .await;
        }

        let table = "regional_events";
        succeeds(
            &router,
            case,
            region,
            database,
            &format!(
                "CREATE EXTERNAL TABLE `{table}` (`id` int, `name` string) ROW FORMAT \
                 DELIMITED FIELDS TERMINATED BY ',' LOCATION '{}'",
                data_location(region)
            ),
        )
        .await;

        // The relation this row reads back and queries: the table, or a view over it.
        let relation = if row.view {
            let view = "regional_events_view";
            succeeds(
                &router,
                case,
                region,
                database,
                &format!("CREATE VIEW `{view}` AS SELECT `id`, `name` FROM `{table}`"),
            )
            .await;
            view
        } else {
            table
        };

        // The catalog of THAT Region holds it: Glue's own endpoint there reads it back.
        let (status, read) = glue(
            &router,
            region,
            "GetTable",
            &json!({ "DatabaseName": database, "Name": relation }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the catalog of {region} must hold {database}.{relation}, got \
             {status} with {read}"
        );
        assert_eq!(
            read["Table"]["DatabaseName"].as_str(),
            Some(database),
            "case {case:?}: expected the relation to belong to {database}, got {read}"
        );

        // And a query over it is served the rows at the table's location: the relation is
        // one the caller's Lake Formation grants in that Region's catalog reach.
        let id = succeeds(
            &router,
            case,
            region,
            database,
            &format!("SELECT `id`, `name` FROM `{relation}` ORDER BY `id`"),
        )
        .await;
        let served = rows_of(&router, case, region, &id).await;
        assert_eq!(
            served,
            expected_rows(),
            "case {case:?}: expected the rows at the table's location {:?}, got {served:?}",
            expected_rows()
        );
    }
}

/// The same rule under the shape the Data Catalog's own `default` database makes observable:
/// an aggregate over a freshly registered delimited-text external table of that database
/// SUCCEEDS, and the submission that asked for result reuse reports that it reused nothing
/// on the first run and reused a previous result on the second.
#[tokio::test]
async fn a_read_of_the_catalogs_own_database_succeeds_and_reports_its_reuse() {
    let case = "an aggregate over the catalog's own database, in another Region";
    let region = "us-west-2";
    let router = emulator();
    let held = bucket(region);
    s3_put(
        &router,
        case,
        region,
        &format!("/{held}"),
        &create_bucket_body(region),
    )
    .await;
    s3_put(
        &router,
        case,
        region,
        &format!("/{held}/data/rows.csv"),
        DATA,
    )
    .await;

    let table = "reuse_events";
    succeeds(
        &router,
        case,
        region,
        CATALOG_DEFAULT_DATABASE,
        &format!(
            "CREATE EXTERNAL TABLE `{table}` (`id` int, `val` string) ROW FORMAT DELIMITED \
             FIELDS TERMINATED BY ',' LOCATION '{}'",
            data_location(region)
        ),
    )
    .await;

    // Each row: whether this submission is the first of the statement, and whether a
    // previous result must answer it.
    let sql = format!("SELECT count(*) AS marker FROM `{table}`");
    for (submission, reused_expected) in [("the first submission", false), ("the next one", true)] {
        let started = athena_ok(
            &router,
            case,
            region,
            "StartQueryExecution",
            &json!({
                "QueryString": sql,
                "QueryExecutionContext": {
                    "Database": CATALOG_DEFAULT_DATABASE,
                    "Catalog": "AwsDataCatalog",
                },
                "ResultConfiguration": { "OutputLocation": results_location(region) },
                "ResultReuseConfiguration": {
                    "ResultReuseByAgeConfiguration": { "Enabled": true, "MaxAgeInMinutes": 60 },
                },
            }),
        )
        .await;
        let id = started["QueryExecutionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected an execution id, got {started}"))
            .to_string();
        let began = Instant::now();
        let execution = loop {
            let read = athena_ok(
                &router,
                case,
                region,
                "GetQueryExecution",
                &json!({ "QueryExecutionId": id }),
            )
            .await;
            let execution = read["QueryExecution"].clone();
            let state = execution["Status"]["State"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            if state != QUERY_STATE_QUEUED && state != QUERY_STATE_RUNNING {
                break execution;
            }
            assert!(
                began.elapsed() < SETTLE_DEADLINE,
                "case {case:?} / {submission}: expected the aggregate to settle, got {execution}"
            );
            ::tokio::time::sleep(POLL_INTERVAL).await;
        };
        assert_eq!(
            execution["Status"]["State"].as_str(),
            Some(QUERY_STATE_SUCCEEDED),
            "case {case:?} / {submission}: expected the aggregate to succeed, got {}",
            execution["Status"]
        );
        assert_eq!(
            execution["Status"]["StateChangeReason"],
            Value::Null,
            "case {case:?} / {submission}: a succeeded query carries no state change reason, \
             got {}",
            execution["Status"]
        );
        assert_eq!(
            execution["Status"]["AthenaError"],
            Value::Null,
            "case {case:?} / {submission}: a succeeded query carries no error, got {}",
            execution["Status"]
        );
        assert_eq!(
            execution["Statistics"]["ResultReuseInformation"]["ReusedPreviousResult"].as_bool(),
            Some(reused_expected),
            "case {case:?} / {submission}: expected ReusedPreviousResult {reused_expected}, got \
             {}",
            execution["Statistics"]
        );
        let served = rows_of(&router, case, region, &id).await;
        assert_eq!(
            served,
            vec![vec!["2".to_string()]],
            "case {case:?} / {submission}: expected the count of the rows at the table's \
             location, got {served:?}"
        );
    }
}
