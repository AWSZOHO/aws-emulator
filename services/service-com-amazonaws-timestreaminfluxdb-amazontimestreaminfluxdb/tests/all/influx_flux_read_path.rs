// SPDX-License-Identifier: CC0-1.0

//! The Flux read path of a DB instance's own InfluxDB v2 API.
//!
//! RULE: the address a DB instance publishes answers `POST /api/v2/query` by EVALUATING the
//! Flux read it carries over the points that instance holds, and reports the result as the
//! query API's annotated CSV — `from(bucket:)` selects the instance's bucket, `range()`
//! bounds the window, `filter(fn: (r) => …)` keeps the records its predicate holds for and
//! `limit(n:)` bounds each table — so every point `POST /api/v2/write` accepted can be read
//! back through the API a client of this service reads with. A query the language does not
//! admit is refused as invalid and one naming a function this endpoint does not evaluate is
//! refused naming it; neither is answered with a result.
//!
//! The rows span what the rule generalises over: which column the predicate reads
//! (`_measurement`, a tag, `_field`, `_value`), the type of the field values compared and
//! reported (integer, float), how many series and fields the result spans, the window (an
//! absolute one, a wider one that reaches an older point, and one named relative to the
//! instant the query is answered at) and how much of each table is reported.
//!
//! The paths, statuses and CSV dialect are InfluxDB's own v2 HTTP API; `endpoint` and
//! `port` are the control-plane members
//! `smithy_query(query="operation", operation="GetDbInstance")` describes as "the endpoint
//! used to connect to InfluxDB" and "the port number on which InfluxDB accepts
//! connections".

use std::collections::BTreeMap;

use serde_json::json;

use crate::db_instance_lifecycle::{call, ok, router_and_engine};
use crate::influx_data_plane_round_trip::{address, basic, exchange, poll_health};

/// The instance every case below reads from.
const USERNAME: &str = "fluxadmin";
/// See [`USERNAME`].
const PASSWORD: &str = "supersecret1";
/// See [`USERNAME`].
const ORGANIZATION: &str = "sim2real";
/// See [`USERNAME`].
const BUCKET: &str = "metrics";

/// The line protocol every case below reads back: two measurements, two hosts, an integer
/// and a float field, a point an hour before the rest, and one point carrying no timestamp
/// at all — which is stored at the instant the write is served.
const WRITTEN: &str = "cpu,host=a value=1i 1700000000000000000\n\
                       cpu,host=b value=2.5 1700000060000000000\n\
                       mem,host=a free=3i 1700000120000000000\n\
                       cpu,host=a value=9i 1699996400000000000\n\
                       latest,host=c value=7i";

/// The window the absolute cases read over: the twenty minutes the first three points fall
/// in, which the hour-earlier point falls outside of.
const WINDOW: &str = "range(start: 2023-11-14T22:00:00Z, stop: 2023-11-14T22:30:00Z)";

/// One data row of the result, as the columns a reader reads off it.
type ResultRow = (String, String, String, String);

#[tokio::test]
async fn a_flux_read_reports_the_points_the_instance_holds() {
    let (router, _engine) = router_and_engine();
    let case = "the instance the reads are served from";
    let created = ok(
        case,
        call(
            &router,
            "CreateDbInstance",
            json!({
                "name": "influx-flux",
                "username": USERNAME,
                "password": PASSWORD,
                "organization": ORGANIZATION,
                "bucket": BUCKET,
                "dbInstanceType": "db.influx.medium",
                "allocatedStorage": 20,
                "dbStorageType": "InfluxIOIncludedT1",
                "deploymentType": "SINGLE_AZ",
                "vpcSubnetIds": ["subnet-aaa"],
                "vpcSecurityGroupIds": ["sg-aaa"],
                "publiclyAccessible": false,
                "networkType": "IPV4",
            }),
        )
        .await,
    );
    let (host, port) = address(case, &created);
    poll_health(case, &host, port).await;

    let written = exchange(
        case,
        &host,
        port,
        "POST",
        &format!("/api/v2/write?org={ORGANIZATION}&bucket={BUCKET}&precision=ns"),
        &[
            ("authorization", basic(USERNAME, PASSWORD)),
            ("content-type", "text/plain; charset=utf-8".to_string()),
        ],
        WRITTEN,
    )
    .await;
    assert_eq!(
        written.status(),
        204,
        "case {case:?}: expected the write to answer 204, got {} with {:?}",
        written.status(),
        written.body()
    );

    for (case, source, expected) in reads() {
        let answer = exchange(
            case,
            &host,
            port,
            "POST",
            &format!("/api/v2/query?org={ORGANIZATION}"),
            &[
                ("authorization", basic(USERNAME, PASSWORD)),
                ("content-type", "application/vnd.flux".to_string()),
                ("accept", "application/csv".to_string()),
            ],
            &source,
        )
        .await;
        assert_eq!(
            answer.status(),
            200,
            "case {case:?}: expected 200, got {} with {:?}",
            answer.status(),
            answer.body()
        );
        let read = data_rows(case, answer.body());
        assert_eq!(
            read, expected,
            "case {case:?}: expected the rows {expected:?}, got {read:?} out of {:?}",
            answer.body()
        );
    }
}

/// The reads every case above asserts, each with the rows it must report as
/// `(_measurement, _field, _value, host)`.
fn reads() -> Vec<(&'static str, String, Vec<ResultRow>)> {
    vec![
        (
            "every series in the window",
            format!("from(bucket:\"{BUCKET}\") |> {WINDOW}"),
            rows(&[
                ("cpu", "value", "1", "a"),
                ("cpu", "value", "2.5", "b"),
                ("mem", "free", "3", "a"),
            ]),
        ),
        (
            "one measurement",
            format!(
                "from(bucket:\"{BUCKET}\") |> {WINDOW} \
                 |> filter(fn: (r) => r._measurement == \"cpu\")"
            ),
            rows(&[("cpu", "value", "1", "a"), ("cpu", "value", "2.5", "b")]),
        ),
        (
            "one tag value",
            format!(
                "from(bucket:\"{BUCKET}\") |> {WINDOW} |> filter(fn: (r) => r.host == \"a\")"
            ),
            rows(&[("cpu", "value", "1", "a"), ("mem", "free", "3", "a")]),
        ),
        (
            "one field",
            format!(
                "from(bucket:\"{BUCKET}\") |> {WINDOW} \
                 |> filter(fn: (r) => r[\"_field\"] == \"free\")"
            ),
            rows(&[("mem", "free", "3", "a")]),
        ),
        (
            "a bound on the value itself, across the field types written",
            format!("from(bucket:\"{BUCKET}\") |> {WINDOW} |> filter(fn: (r) => r._value > 2)"),
            rows(&[("cpu", "value", "2.5", "b"), ("mem", "free", "3", "a")]),
        ),
        (
            "a window that reaches the older point",
            format!(
                "from(bucket:\"{BUCKET}\") \
                 |> range(start: 2023-11-14T21:00:00Z, stop: 2023-11-14T22:30:00Z) \
                 |> filter(fn: (r) => r._measurement == \"cpu\" and r.host == \"a\")"
            ),
            rows(&[("cpu", "value", "9", "a"), ("cpu", "value", "1", "a")]),
        ),
        (
            "only the first row of each table",
            format!(
                "from(bucket:\"{BUCKET}\") \
                 |> range(start: 2023-11-14T21:00:00Z, stop: 2023-11-14T22:30:00Z) \
                 |> filter(fn: (r) => r._measurement == \"cpu\" and r.host == \"a\") \
                 |> limit(n: 1)"
            ),
            rows(&[("cpu", "value", "9", "a")]),
        ),
        (
            "a window named relative to the instant the query is answered at",
            format!(
                "from(bucket:\"{BUCKET}\") |> range(start: -5m) \
                 |> filter(fn: (r) => r._measurement == \"latest\")"
            ),
            rows(&[("latest", "value", "7", "c")]),
        ),
        (
            "a predicate nothing in the store satisfies",
            format!(
                "from(bucket:\"{BUCKET}\") |> {WINDOW} \
                 |> filter(fn: (r) => r._measurement == \"nothing-wrote-this\")"
            ),
            Vec::new(),
        ),
    ]
}

/// The expected rows of a case, as owned cells.
fn rows(expected: &[(&str, &str, &str, &str)]) -> Vec<ResultRow> {
    expected
        .iter()
        .map(|(measurement, field, value, host)| {
            (
                (*measurement).to_string(),
                (*field).to_string(),
                (*value).to_string(),
                (*host).to_string(),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_query_the_endpoint_cannot_answer_is_refused_rather_than_answered() {
    let (router, _engine) = router_and_engine();
    let case = "the instance the refusals are asked of";
    let created = ok(
        case,
        call(
            &router,
            "CreateDbInstance",
            json!({
                "name": "influx-flux-refusals",
                "username": USERNAME,
                "password": PASSWORD,
                "organization": ORGANIZATION,
                "bucket": BUCKET,
                "dbInstanceType": "db.influx.medium",
                "allocatedStorage": 20,
                "vpcSubnetIds": ["subnet-bbb"],
                "vpcSecurityGroupIds": ["sg-bbb"],
            }),
        )
        .await,
    );
    let (host, port) = address(case, &created);
    poll_health(case, &host, port).await;

    // Rows: a query of another language, a read the language admits but leaves unbounded,
    // a function of the language this endpoint does not evaluate, a bucket and an
    // organization this instance does not hold, and a request presenting no credential.
    for (case, source, credential, expected) in [
        ("a query of another language", "SELECT * FROM cpu", true, 400),
        ("an unbounded read", "from(bucket:\"metrics\")", true, 400),
        (
            "a function this endpoint does not evaluate",
            "from(bucket:\"metrics\") |> range(start: -5m) |> mean()",
            true,
            501,
        ),
        (
            "a bucket this instance does not hold",
            "from(bucket:\"elsewhere\") |> range(start: -5m)",
            true,
            404,
        ),
        (
            "a read presenting no credential",
            "from(bucket:\"metrics\") |> range(start: -5m)",
            false,
            401,
        ),
    ] {
        let mut headers = vec![("content-type", "application/vnd.flux".to_string())];
        if credential {
            headers.push(("authorization", basic(USERNAME, PASSWORD)));
        }
        let answer = exchange(
            case,
            &host,
            port,
            "POST",
            &format!("/api/v2/query?org={ORGANIZATION}"),
            &headers,
            source,
        )
        .await;
        assert_eq!(
            answer.status(),
            expected,
            "case {case:?}: expected {expected}, got {} with {:?}",
            answer.status(),
            answer.body()
        );
        assert!(
            !answer.body().contains("_measurement"),
            "case {case:?}: a refusal must carry no result, got {:?}",
            answer.body()
        );
    }

    // And an organization other than the instance's own is not read either, whatever the
    // query says.
    let elsewhere = exchange(
        "another organization",
        &host,
        port,
        "POST",
        "/api/v2/query?org=another-org",
        &[
            ("authorization", basic(USERNAME, PASSWORD)),
            ("content-type", "application/vnd.flux".to_string()),
        ],
        "from(bucket:\"metrics\") |> range(start: -5m)",
    )
    .await;
    assert_eq!(
        elsewhere.status(),
        404,
        "case \"another organization\": expected 404, got {} with {:?}",
        elsewhere.status(),
        elsewhere.body()
    );
}

/// The data rows of an annotated-CSV answer, as `(_measurement, _field, _value, host)`, in
/// the order of the tables the result reports them under.
///
/// The header of each annotation block names that block's columns, so the cells are read by
/// NAME rather than by position: a block whose series carries other tags, or whose field
/// values are of another type, is read just as the first one is, and the `table` column puts
/// the rows of every block back in the result's own order.
fn data_rows(case: &str, body: &str) -> Vec<ResultRow> {
    let mut header: Vec<String> = Vec::new();
    let mut read: Vec<(i64, ResultRow)> = Vec::new();
    for line in body.split("\r\n") {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cells: Vec<&str> = line.split(',').collect();
        if cells.get(1) == Some(&"result") {
            header = cells.iter().map(|cell| (*cell).to_string()).collect();
            continue;
        }
        assert!(
            !header.is_empty(),
            "case {case:?}: a data row must follow the header of its block, got {line:?}"
        );
        let columns: BTreeMap<&str, &str> = header
            .iter()
            .map(String::as_str)
            .zip(cells.iter().copied())
            .collect();
        let cell = |name: &str| columns.get(name).copied().unwrap_or_default().to_string();
        let table = cell("table").parse::<i64>().unwrap_or_else(|_| {
            panic!("case {case:?}: a data row carries its table's index, got {line:?}")
        });
        read.push((
            table,
            (
                cell("_measurement"),
                cell("_field"),
                cell("_value"),
                cell("host"),
            ),
        ));
    }
    read.sort_by_key(|(table, _)| *table);
    read.into_iter().map(|(_, row)| row).collect()
}
