// SPDX-License-Identifier: CC0-1.0

//! Where a read of a table whose partitions are PROJECTED looks for their objects.
//!
//! The rule under test: a table whose `projection.enabled` property is on has its partitions
//! COMPUTED from its properties rather than registered in the catalog, and the property
//! `storage.location.template` says WHERE each projected partition's objects live — the
//! template's `${<key>}` placeholders standing for that partition's values. So a read of such a
//! table lists under that template, the partition an object belongs to is the one its own path
//! names under it, and an object whose path the template does not name, or whose values the
//! projection does not admit, is no part of the table's data: its rows are not answered with
//! and its bytes are not counted in `QueryExecutionStatistics.DataScannedInBytes` ("the number
//! of bytes in the data that was queried"). A table that declares no template keeps the Hive
//! layout under its own location, which is the default the property replaces.
//!
//! The suite is a TABLE whose rows differ along the template: a path of three integer keys with
//! their digits padded (the recorded layout), a template under a prefix of its own rather than
//! the table's location, two keys written inside ONE path component, and a table with no
//! template at all. Each row holds an object inside what it declares and one outside it, so
//! each asserts the three readings the rule makes: the rows and bytes of an unfiltered scan,
//! the rows of a predicate that fixes a key, and nothing at all for a predicate naming a value
//! no partition carries. The partitions are the properties' own, so `SHOW PARTITIONS` lists
//! none of them.
//!
//! Every table and object is created over the real wire of the service that owns it, and every
//! Athena call goes through the same `MultiServiceRouter` the emulator boots.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{QUERY_STATE_FAILED, QUERY_STATE_SUCCEEDED};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The bucket every table below keeps its data in.
const BUCKET: &str = "athena-projected-templates";

/// Where the queries write their results.
const OUTPUT_LOCATION: &str = "s3://athena-projected-templates/results/";

/// The database every table below is registered in.
const DATABASE: &str = "projected_templates";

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
/// [`SETTLE_DEADLINE`] passes — what is waited for is the condition and never a fixed time.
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

/// What one read reported: the bytes it scanned and the data rows it answered with.
struct Read {
    /// `DataScannedInBytes`, the stored data the read went through.
    scanned: i64,
    /// The rows it answered with, the column-label row dropped.
    rows: Vec<Vec<Option<String>>>,
}

/// Run `sql`, require it SUCCEEDED, and answer what it scanned and the rows it reported.
async fn read_of(router: &MultiServiceRouter, case: &str, sql: &str) -> Read {
    let id = start(router, case, sql).await;
    let execution = settled(router, case, &id).await;
    assert_eq!(
        execution["Status"]["State"].as_str(),
        Some(QUERY_STATE_SUCCEEDED),
        "case {case:?}: {sql} must succeed, got {execution}"
    );
    let scanned = execution["Statistics"]["DataScannedInBytes"]
        .as_i64()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the execution must report the data it scanned, got {execution}")
        });
    let results = athena_ok(
        router,
        case,
        "GetQueryResults",
        &json!({ "QueryExecutionId": id, "MaxResults": 100 }),
    )
    .await;
    let rows = results["ResultSet"]["Rows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        // The first row of a DML result set's first page is the column labels.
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
        .collect();
    Read { scanned, rows }
}

/// One object the suite writes under a table, and which partition it belongs to.
struct Stored {
    /// Its key under the bucket.
    key: &'static str,
    /// Its bytes, one `uid` per line.
    body: &'static str,
    /// The partition values a read must carry for its rows, in key order, or `None` for an
    /// object that is no part of the table's data.
    partition: Option<&'static [&'static str]>,
}

/// One projected table under test: how its partitions are declared and located, and what lies
/// under it.
struct Projected {
    /// What the row is.
    case: &'static str,
    /// The table's name.
    table: &'static str,
    /// Its partition keys, in the order they address a partition.
    keys: &'static [&'static str],
    /// The `LOCATION` its catalog entry records.
    location: &'static str,
    /// The projection properties it declares, as `('<name>' = '<value>', …)` entries.
    properties: &'static [(&'static str, &'static str)],
    /// The objects written under the bucket for it.
    objects: &'static [Stored],
    /// A predicate on the FIRST partition key naming a value no object of this table carries,
    /// which must read nothing at all.
    absent_value: &'static str,
}

/// The tables: one per layout a projection states.
///
/// Property names from Athena's own partition-projection properties — `projection.enabled`,
/// `projection.<key>.type`, `.range`, `.digits`, `.values` and `storage.location.template`.
fn cases() -> Vec<Projected> {
    vec![
        Projected {
            case: "integer keys with their digits padded, under a path template",
            table: "events",
            keys: &["year", "month", "day"],
            location: "s3://athena-projected-templates/proj/",
            properties: &[
                ("projection.enabled", "true"),
                ("projection.year.type", "integer"),
                ("projection.year.range", "2026,2026"),
                ("projection.month.type", "integer"),
                ("projection.month.range", "1,12"),
                ("projection.month.digits", "2"),
                ("projection.day.type", "integer"),
                ("projection.day.range", "1,31"),
                ("projection.day.digits", "2"),
                (
                    "storage.location.template",
                    "s3://athena-projected-templates/proj/${year}/${month}/${day}/",
                ),
            ],
            objects: &[
                Stored {
                    key: "proj/2026/12/08/rows.csv",
                    body: "proj-row-1\n",
                    partition: Some(&["2026", "12", "08"]),
                },
                Stored {
                    // A month outside the declared range is no partition of the table.
                    key: "proj/2026/13/08/rows.csv",
                    body: "outside-the-range\n",
                    partition: None,
                },
                Stored {
                    // A path naming no value for the last key names no partition at all.
                    key: "proj/2026/12/rows.csv",
                    body: "no-day-at-all\n",
                    partition: None,
                },
            ],
            absent_value: "2025",
        },
        Projected {
            case: "a template under a prefix of its own, not the table's location",
            table: "by_region",
            keys: &["region"],
            location: "s3://athena-projected-templates/region-table/",
            properties: &[
                ("projection.enabled", "true"),
                ("projection.region.type", "enum"),
                ("projection.region.values", "eu,us"),
                (
                    "storage.location.template",
                    "s3://athena-projected-templates/elsewhere/${region}/",
                ),
            ],
            objects: &[
                Stored {
                    key: "elsewhere/eu/rows.csv",
                    body: "eu-row\n",
                    partition: Some(&["eu"]),
                },
                Stored {
                    key: "elsewhere/ap/rows.csv",
                    body: "ap-row-outside\n",
                    partition: None,
                },
                Stored {
                    // Under the table's OWN location, which the template replaced.
                    key: "region-table/region=eu/rows.csv",
                    body: "hive-laid-out\n",
                    partition: None,
                },
            ],
            absent_value: "us",
        },
        Projected {
            case: "two keys written inside one path component",
            table: "joined",
            keys: &["year", "month"],
            location: "s3://athena-projected-templates/joined/",
            properties: &[
                ("projection.enabled", "true"),
                ("projection.year.type", "integer"),
                ("projection.year.range", "2025,2026"),
                ("projection.month.type", "integer"),
                ("projection.month.range", "1,12"),
                ("projection.month.digits", "2"),
                (
                    "storage.location.template",
                    "s3://athena-projected-templates/joined/${year}-${month}/",
                ),
            ],
            objects: &[
                Stored {
                    key: "joined/2026-12/rows.csv",
                    body: "joined-row\n",
                    partition: Some(&["2026", "12"]),
                },
                Stored {
                    key: "joined/2024-12/rows.csv",
                    body: "joined-outside\n",
                    partition: None,
                },
            ],
            absent_value: "2025",
        },
        Projected {
            case: "no template at all, which is the Hive layout under the table's location",
            table: "hive_shards",
            keys: &["shard"],
            location: "s3://athena-projected-templates/hive_shards/",
            properties: &[
                ("projection.enabled", "true"),
                ("projection.shard.type", "integer"),
                ("projection.shard.range", "1,2"),
            ],
            objects: &[
                Stored {
                    key: "hive_shards/shard=1/rows.csv",
                    body: "shard-one\n",
                    partition: Some(&["1"]),
                },
                Stored {
                    key: "hive_shards/shard=9/rows.csv",
                    body: "shard-outside\n",
                    partition: None,
                },
            ],
            absent_value: "2",
        },
    ]
}

/// The rows an unfiltered read of `case` must answer with, in `uid` order: one per line of
/// every object that IS part of the table's data, carrying that object's partition values.
fn expected_rows(case: &Projected) -> Vec<Vec<Option<String>>> {
    let mut rows: Vec<Vec<Option<String>>> = case
        .objects
        .iter()
        .filter_map(|stored| stored.partition.map(|partition| (stored, partition)))
        .flat_map(|(stored, partition)| {
            stored.body.lines().map(move |uid| {
                let mut row = vec![Some(uid.to_string())];
                row.extend(partition.iter().map(|value| Some((*value).to_string())));
                row
            })
        })
        .collect();
    rows.sort();
    rows
}

/// How many bytes the objects that are part of `case`'s data hold.
fn expected_bytes(case: &Projected) -> i64 {
    i64::try_from(
        case.objects
            .iter()
            .filter(|stored| stored.partition.is_some())
            .map(|stored| stored.body.len())
            .sum::<usize>(),
    )
    .unwrap_or(i64::MAX)
}

/// The projection of this suite's reads: the data column and then the partition keys.
fn projected_columns(case: &Projected) -> String {
    let mut columns = vec!["uid".to_string()];
    columns.extend(case.keys.iter().map(|key| (*key).to_string()));
    columns.join(", ")
}

/// A read of a projected table goes through the objects the template and the projection
/// address, and through nothing else.
#[tokio::test]
async fn a_projected_read_goes_through_the_objects_its_template_addresses() {
    let cases = cases();
    let router = emulator();
    s3_put(&router, "setup", &format!("/{BUCKET}"), "").await;
    for case in &cases {
        for stored in case.objects {
            s3_put(
                &router,
                case.case,
                &format!("/{BUCKET}/{}", stored.key),
                stored.body,
            )
            .await;
        }
    }

    let id = start(
        &router,
        "setup",
        &format!("CREATE DATABASE `{DATABASE}` LOCATION 's3://{BUCKET}/db/'"),
    )
    .await;
    let created = settled(&router, "setup", &id).await;
    assert_eq!(
        created["Status"]["State"].as_str(),
        Some(QUERY_STATE_SUCCEEDED),
        "setup: the database must be created, got {created}"
    );
    for case in &cases {
        let properties: Vec<String> = case
            .properties
            .iter()
            .map(|(name, value)| format!("'{name}' = '{value}'"))
            .collect();
        let keys: Vec<String> = case
            .keys
            .iter()
            .map(|key| format!("`{key}` string"))
            .collect();
        let sql = format!(
            "CREATE EXTERNAL TABLE `{DATABASE}`.`{}` (`uid` string) PARTITIONED BY ({}) \
             ROW FORMAT DELIMITED FIELDS TERMINATED BY ',' STORED AS TEXTFILE \
             LOCATION '{}' TBLPROPERTIES ({})",
            case.table,
            keys.join(", "),
            case.location,
            properties.join(", ")
        );
        let id = start(&router, case.case, &sql).await;
        let declared = settled(&router, case.case, &id).await;
        assert_eq!(
            declared["Status"]["State"].as_str(),
            Some(QUERY_STATE_SUCCEEDED),
            "case {:?}: the table must be declared, got {declared}",
            case.case
        );
    }

    for case in &cases {
        let columns = projected_columns(case);

        // With NO predicate: the rows of every object the template and the projection
        // address, and the bytes of exactly those objects.
        let every = read_of(
            &router,
            case.case,
            &format!(
                "SELECT {columns} FROM \"{DATABASE}\".\"{}\" ORDER BY uid",
                case.table
            ),
        )
        .await;
        let expected = expected_rows(case);
        assert_eq!(
            every.rows, expected,
            "case {:?}: expected the rows {expected:?}, got {:?}",
            case.case, every.rows
        );
        let bytes = expected_bytes(case);
        assert_eq!(
            every.scanned, bytes,
            "case {:?}: an unpredicated scan must read the {bytes} bytes of the projected \
             objects, got {}",
            case.case, every.scanned
        );

        // A predicate that FIXES the first partition key reads the objects carrying that
        // value and no other.
        let first_key = case.keys.first().copied().unwrap_or_default();
        let held = case
            .objects
            .iter()
            .filter_map(|stored| stored.partition)
            .filter_map(|partition| partition.first().copied())
            .next()
            .unwrap_or_default();
        let one = read_of(
            &router,
            case.case,
            &format!(
                "SELECT {columns} FROM \"{DATABASE}\".\"{}\" WHERE {first_key} = '{held}' \
                 ORDER BY uid",
                case.table
            ),
        )
        .await;
        let kept: Vec<Vec<Option<String>>> = expected
            .iter()
            .filter(|row| row.get(1).and_then(Option::as_deref) == Some(held))
            .cloned()
            .collect();
        assert_eq!(
            one.rows, kept,
            "case {:?}: expected the rows of {first_key}={held}, got {:?}",
            case.case, one.rows
        );

        // And a predicate naming a value no partition of the table carries reads nothing at
        // all, though objects are physically there.
        let none = read_of(
            &router,
            case.case,
            &format!(
                "SELECT count(*) FROM \"{DATABASE}\".\"{}\" WHERE {first_key} = '{}'",
                case.table, case.absent_value
            ),
        )
        .await;
        assert_eq!(
            none.scanned, 0,
            "case {:?}: a value no projected partition carries addresses no object, got {} \
             bytes scanned",
            case.case, none.scanned
        );
        assert_eq!(
            none.rows,
            vec![vec![Some("0".to_string())]],
            "case {:?}: expected no row for that value, got {:?}",
            case.case,
            none.rows
        );

        // The partitions are the PROPERTIES' own, so the catalog holds no record of them.
        let id = start(
            &router,
            case.case,
            &format!("SHOW PARTITIONS \"{DATABASE}\".\"{}\"", case.table),
        )
        .await;
        let listed = settled(&router, case.case, &id).await;
        assert_eq!(
            listed["Status"]["State"].as_str(),
            Some(QUERY_STATE_SUCCEEDED),
            "case {:?}: the partitions must be listable, got {listed}",
            case.case
        );
        let results = athena_ok(
            &router,
            case.case,
            "GetQueryResults",
            &json!({ "QueryExecutionId": id, "MaxResults": 100 }),
        )
        .await;
        let reported = results["ResultSet"]["Rows"].clone();
        assert_eq!(
            reported,
            json!([]),
            "case {:?}: a projected table has no partition records, got {reported}",
            case.case
        );
    }
}
