// SPDX-License-Identifier: CC0-1.0

//! What a `CREATE VIEW` whose body names a column its sources do not declare answers.
//!
//! The rule under test: a view is a QUERY the catalog holds, so the statement that defines one
//! has its body ANALYSED against the catalog entries that body reads — a projection naming a
//! column none of those entries declares resolves against nothing, so the statement FAILS as
//! the caller's own error, stating where it wrote that name
//! (`line <line>:<column>: Column '<name>' cannot be resolved`), and no view is registered:
//! `SHOW VIEWS` does not list it and a read of it is the not-found refusal for a relation. The
//! same statement SUCCEEDS once the catalog declares the column, which is what says the
//! analysis is against the catalog and not against the text.
//!
//! The suites are TABLES whose rows differ along what makes the name unresolvable (a column no
//! source declares, one that is only the view's own alias, a qualified reference to one) and
//! along what makes a body RESOLVABLE (a column of the storage descriptor, a partition key, a
//! wildcard, an expression carrying an alias, a subquery of its own) — the recorded case being
//! one row of the first table.
//!
//! Athena, Glue and Amazon S3 are mounted on ONE engine over the same wire the emulator boots,
//! so the catalog the analysis reads is the one Glue holds.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{QUERY_STATE_FAILED, QUERY_STATE_SUCCEEDED};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The bucket the suite's tables and results live in.
const BUCKET: &str = "athena-view-analysis";

/// Where the queries write their results.
const OUTPUT_LOCATION: &str = "s3://athena-view-analysis/results/";

/// The database every relation below is registered in.
const DATABASE: &str = "view_analysis";

/// The table the views read.
const BASE: &str = "base";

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
    crate::results_bucket::hold_results_bucket(&engine, OUTPUT_LOCATION);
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
async fn athena_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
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

/// Run `sql` and answer the execution it settled as.
async fn run(router: &MultiServiceRouter, case: &str, sql: &str) -> Value {
    let started = athena_ok(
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
    let id = started["QueryExecutionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected an execution id, got {started}"))
        .to_string();
    let waited = ::std::time::Instant::now();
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
            waited.elapsed() < SETTLE_DEADLINE,
            "case {case:?}: {sql} never settled, last saw {execution}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Run `sql` and require it SUCCEEDED.
async fn succeeds(router: &MultiServiceRouter, case: &str, sql: &str) {
    let execution = run(router, case, sql).await;
    assert_eq!(
        execution["Status"]["State"].as_str(),
        Some(QUERY_STATE_SUCCEEDED),
        "case {case:?}: {sql} must succeed, got {execution}"
    );
}

/// The views `SHOW VIEWS` lists in the suite's database, in the order it lists them.
async fn views(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let execution = run(router, case, &format!("SHOW VIEWS IN \"{DATABASE}\"")).await;
    assert_eq!(
        execution["Status"]["State"].as_str(),
        Some(QUERY_STATE_SUCCEEDED),
        "case {case:?}: the views must be listable, got {execution}"
    );
    let id = execution["QueryExecutionId"].as_str().unwrap_or_default();
    let results = athena_ok(
        router,
        case,
        "GetQueryResults",
        &json!({ "QueryExecutionId": id, "MaxResults": 100 }),
    )
    .await;
    results["ResultSet"]["Rows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|row| {
            row["Data"][0]["VarCharValue"]
                .as_str()
                .map(str::to_string)
        })
        .collect()
}

/// Bring the suite's database and its one table into being.
async fn seed(router: &MultiServiceRouter) {
    s3_put(router, "setup", &format!("/{BUCKET}"), "").await;
    succeeds(
        router,
        "setup",
        &format!("CREATE DATABASE \"{DATABASE}\" LOCATION 's3://{BUCKET}/db/'"),
    )
    .await;
    succeeds(
        router,
        "setup",
        &format!(
            "CREATE EXTERNAL TABLE \"{DATABASE}\".\"{BASE}\" (`uid` string) \
             PARTITIONED BY (`region` string) ROW FORMAT DELIMITED FIELDS TERMINATED BY ',' \
             STORED AS TEXTFILE LOCATION 's3://{BUCKET}/{BASE}/'"
        ),
    )
    .await;
}

/// A `CREATE VIEW` whose body names a column the catalog does not declare fails where it
/// named it, and registers nothing.
#[tokio::test]
async fn a_view_over_an_unresolvable_column_is_refused_where_it_named_it() {
    let router = emulator();
    seed(&router).await;

    // (case, the view's name, the statement, the column the refusal must name)
    let rows: Vec<(&str, &str, String, &str)> = vec![
        (
            "a column no source declares",
            "coded",
            format!("CREATE VIEW coded AS SELECT uid, region_code FROM {BASE}"),
            "region_code",
        ),
        (
            "the same column, projected under an alias of its own",
            "aliased",
            format!("CREATE VIEW aliased AS SELECT region_code AS code FROM {BASE}"),
            "region_code",
        ),
        (
            "a column named only in the view's own column list",
            "listed",
            format!("CREATE VIEW listed (code) AS SELECT missing_column FROM {BASE}"),
            "missing_column",
        ),
        (
            "a qualified reference to a column the source does not declare",
            "qualified",
            format!(
                "CREATE VIEW qualified AS SELECT {BASE}.uid, {BASE}.absent_one FROM {BASE}"
            ),
            "absent_one",
        ),
        (
            "a replacement of a view that does not exist yet",
            "replaced",
            format!("CREATE OR REPLACE VIEW replaced AS SELECT nowhere FROM {BASE}"),
            "nowhere",
        ),
    ];

    for (case, view, sql, column) in &rows {
        let execution = run(&router, case, sql).await;
        assert_eq!(
            execution["Status"]["State"].as_str(),
            Some(QUERY_STATE_FAILED),
            "case {case:?}: {sql} must fail, got {execution}"
        );
        let reason = execution["Status"]["StateChangeReason"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        // The position is the one the SUBMITTED statement wrote the name at, counted from
        // one, which is what the refusal states in front of the sentence.
        let at = sql
            .find(column)
            .map(|index| index + 1)
            .unwrap_or_else(|| panic!("case {case:?}: the statement must name {column}"));
        let expected = format!("line 1:{at}: Column '{column}' cannot be resolved");
        assert_eq!(
            reason, expected,
            "case {case:?}: expected {expected:?}, got {reason:?}"
        );

        // Nothing was registered: the view is listed nowhere and reading it is the
        // not-found refusal for a relation.
        let listed = views(&router, case).await;
        assert!(
            !listed.iter().any(|name| name == view),
            "case {case:?}: no view may be registered, got {listed:?}"
        );
        let read = run(
            &router,
            case,
            &format!("SELECT * FROM \"{DATABASE}\".\"{view}\""),
        )
        .await;
        assert_eq!(
            read["Status"]["State"].as_str(),
            Some(QUERY_STATE_FAILED),
            "case {case:?}: a view that was not registered cannot be read, got {read}"
        );
    }
}

/// A body every name of which the catalog resolves IS registered — and the statement the
/// analysis refused succeeds, unchanged, once the catalog declares the column.
#[tokio::test]
async fn a_view_whose_body_resolves_is_registered() {
    let router = emulator();
    seed(&router).await;

    // (case, the view's name, the statement)
    let rows: Vec<(&str, &str, String)> = vec![
        (
            "a column of the storage descriptor",
            "plain",
            format!("CREATE VIEW plain AS SELECT uid FROM {BASE}"),
        ),
        (
            "a PARTITION KEY, which is a column a statement reads the table by too",
            "by_region",
            format!("CREATE VIEW by_region AS SELECT uid, region FROM {BASE}"),
        ),
        (
            "every column the source holds",
            "everything",
            format!("CREATE VIEW everything AS SELECT * FROM {BASE}"),
        ),
        (
            "an expression carrying the name it is projected under",
            "counted",
            format!("CREATE VIEW counted AS SELECT count(*) AS rows_held FROM {BASE}"),
        ),
        (
            "a relation the body defines for itself",
            "derived",
            format!(
                "CREATE VIEW derived AS SELECT held FROM (SELECT uid AS held FROM {BASE}) t"
            ),
        ),
        (
            "a name the body defines in a WITH clause",
            "named",
            format!(
                "CREATE VIEW named AS WITH held AS (SELECT uid AS u FROM {BASE}) \
                 SELECT u FROM held"
            ),
        ),
    ];

    for (case, view, sql) in &rows {
        succeeds(&router, case, sql).await;
        let listed = views(&router, case).await;
        assert!(
            listed.iter().any(|name| name == view),
            "case {case:?}: the view must be registered, got {listed:?}"
        );
    }

    // The analysis is against the CATALOG: the refused statement is accepted, word for
    // word, once the table declares the column it named.
    let defining = format!("CREATE VIEW coded AS SELECT uid, region_code FROM {BASE}");
    let refused = run(&router, "before the column exists", &defining).await;
    assert_eq!(
        refused["Status"]["State"].as_str(),
        Some(QUERY_STATE_FAILED),
        "the view over a column the table lacks must fail first, got {refused}"
    );
    succeeds(
        &router,
        "declaring the column",
        &format!(
            "ALTER TABLE \"{DATABASE}\".\"{BASE}\" ADD COLUMNS (region_code string)"
        ),
    )
    .await;
    succeeds(&router, "after the column exists", &defining).await;
    let listed = views(&router, "after the column exists").await;
    assert!(
        listed.iter().any(|name| name == "coded"),
        "the view must be registered once its column exists, got {listed:?}"
    );
}
