// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a CRAWL publishes about itself and what it writes into the Data
//! Catalog: the CloudWatch Logs binding every report of a crawl carries, the change document a
//! finished crawl summarises its writes in, and the properties of the table a crawl wrote.
//!
//! The rules under test:
//!
//! * every crawl is bound to the crawler surface's CloudWatch Logs group, with the crawler's
//!   own name as the log stream and the crawl's id as the prefix its messages carry — the same
//!   binding whichever surface reports the crawl (`LastCrawlInfo$LogGroup`/`LogStream`/
//!   `MessagePrefix`, `CrawlerHistory$LogGroup`/`LogStream`/`MessagePrefix`);
//! * a crawl's discovery reaches the catalog when the crawl COMES TO REST, so a crawl stopped
//!   before then writes nothing and is reported as the run that was cut short, and a crawl's
//!   `Summary` is the per-entity change document of what its own writes changed
//!   (`CrawlerHistory$Summary`: "a run summary for the specific crawl in JSON. Contains the
//!   catalog tables and partitions that were added, updated, or deleted");
//! * the table a crawl writes carries the properties the crawl read off the data — what it
//!   classified the data as, how a reader has to read it, how many objects and records sit
//!   behind it and how big a record is, which crawler wrote it and in which crawl — mirrored in
//!   the storage descriptor that describes the same data, which declares no bucketing.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, and the objects a
//! crawl reads are staged through Amazon S3's own `PutObject`. The due instant an owed finish
//! falls at is moved THROUGH THE STORE rather than slept for
//! ([`crate::crawler_runs::set_due_instant`]), so nothing here waits on the wall clock.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    CLASSIFICATION_CSV, CLASSIFICATION_JSON, CRAWLED_TABLE_OWNER, CRAWLER_HISTORY_STATE_COMPLETED,
    CRAWLER_HISTORY_STATE_FAILED, CRAWLER_HISTORY_STATE_STOPPED, CRAWLER_SCHEMA_VERSION,
    CRAWL_LOG_GROUP, FIRST_TABLE_VERSION_ID, LAST_CRAWL_STATUS_FAILED, LAST_CRAWL_STATUS_SUCCEEDED,
    UNCOMPRESSED,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::crawler_runs::{
    already_past, emulator_with_s3, far_future, given_crawler_over, given_database,
    set_due_instant, stage, DATABASE, ROLE,
};
use crate::wire::{ok, table_names};

/// The folder every crawler here crawls, which is also the name of the table its crawl writes:
/// a dataset is named after the last folder level of the include path.
const DATASET: &str = "rows";

/// Create one crawler over the `DATASET` folder of `bucket`.
async fn given_crawler(router: &MultiServiceRouter, name: &str, bucket: &str) {
    given_crawler_over(
        router,
        name,
        json!([{ "Path": format!("s3://{bucket}/{DATASET}/") }]),
        json!({}),
    )
    .await;
}

/// The `Crawler` structure `GetCrawler` reports for `name`.
async fn crawler_of(router: &MultiServiceRouter, name: &str) -> Value {
    ok(router, "GetCrawler", &json!({ "Name": name })).await["Crawler"].clone()
}

/// The crawls `ListCrawls` reports for `name`, newest first.
async fn crawls_of(router: &MultiServiceRouter, name: &str) -> Vec<Value> {
    ok(router, "ListCrawls", &json!({ "CrawlerName": name })).await["Crawls"]
        .as_array()
        .unwrap_or_else(|| panic!("ListCrawls must report a Crawls list for {name}"))
        .clone()
}

/// The `Table` structure `GetTable` reports, or `None` when the catalog holds no such table.
async fn table_of(router: &MultiServiceRouter, table: &str) -> Option<Value> {
    let (status, body) = crate::wire::call(
        router,
        "GetTable",
        &json!({ "DatabaseName": DATABASE, "Name": table }),
    )
    .await;
    (status == 200).then(|| body["Table"].clone())
}

/// One table parameter of a reported table, or `None` when it carries none.
fn parameter(table: &Value, name: &str) -> Option<String> {
    table
        .pointer(&format!("/Parameters/{name}"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Start the crawl of `name`, bring it to rest and answer the crawler as it then stands: the
/// finish the clock owes is made due and materialised by a read, which is where a crawl writes
/// what it found.
async fn crawl_to_the_end(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
) -> Value {
    ok(router, "StartCrawler", &json!({ "Name": name })).await;
    set_due_instant(engine, already_past());
    crawler_of(router, name).await
}

/// Start the crawl of `name` and STOP it while it is still under way, then bring it to rest.
async fn crawl_and_stop(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
) -> Value {
    ok(router, "StartCrawler", &json!({ "Name": name })).await;
    // Held open, so there is a crawl under way for the stop to end.
    set_due_instant(engine, far_future());
    ok(router, "StopCrawler", &json!({ "Name": name })).await;
    set_due_instant(engine, already_past());
    crawler_of(router, name).await
}

/// One dataset staged for a crawl: what the objects hold, and what the crawl must read off
/// them.
struct Dataset {
    /// What this row is, named in every assertion it makes.
    case: &'static str,
    /// The bucket the objects are staged in, one per row so no two rows share a dataset.
    bucket: &'static str,
    /// The body EVERY object of the dataset holds — the same bytes in each, so the records
    /// behind the whole dataset are exactly the lines of one object times the objects.
    body: &'static str,
    /// How many objects hold it.
    objects: usize,
    /// The `classification` the crawl must record.
    classification: &'static str,
    /// The field delimiter the crawl must record, or `None` for a layout that has none.
    delimiter: Option<&'static str>,
    /// The `skip.header.line.count` the crawl must record, or `None` for data whose first line
    /// is not a header.
    header_lines: Option<&'static str>,
    /// The `areColumnsQuoted` the crawl must record, or `None` for a layout that is not
    /// delimited and so has no quoting of its own.
    columns_quoted: Option<&'static str>,
}

impl Dataset {
    /// The keys and bodies this dataset is staged as.
    fn objects(&self) -> Vec<(String, String)> {
        (0..self.objects)
            .map(|index| {
                (
                    format!("{DATASET}/part-{index}.data"),
                    self.body.to_string(),
                )
            })
            .collect()
    }

    /// How many RECORDS the crawl must report behind the dataset: the lines one object holds,
    /// times the objects — the estimate is exact for a dataset the crawl's sample covers.
    fn records(&self) -> usize {
        self.body
            .lines()
            .filter(|line| !line.trim().is_empty())
            .count()
            * self.objects
    }

    /// How many bytes they hold together.
    fn size(&self) -> usize {
        self.body.len() * self.objects
    }
}

/// The table a crawl writes carries the properties the crawl read off the data, the storage
/// descriptor mirrors them, and the descriptor declares the bucketing of a crawled dataset:
/// none.
///
/// The rows differ along what the rule generalises over: what the data is classified as (
/// delimited text, one JSON document per line), the field delimiter (comma, tab), whether the
/// first line is a header, whether the cells are quoted, how many records sit behind the
/// dataset and how many objects hold them.
#[tokio::test]
async fn a_crawl_writes_the_properties_it_read_off_the_data() {
    let rows: Vec<Dataset> = vec![
        Dataset {
            case: "a delimited object with a header",
            bucket: "crawled-csv-header",
            body: "id,name\n1,ada\n2,bob\n",
            objects: 1,
            classification: CLASSIFICATION_CSV,
            delimiter: Some(","),
            header_lines: Some("1"),
            columns_quoted: Some("false"),
        },
        Dataset {
            case: "the same dataset held by several objects",
            bucket: "crawled-csv-many-objects",
            body: "id,name\n1,ada\n2,bob\n",
            objects: 3,
            classification: CLASSIFICATION_CSV,
            delimiter: Some(","),
            header_lines: Some("1"),
            columns_quoted: Some("false"),
        },
        Dataset {
            case: "a delimited object whose first line is data",
            bucket: "crawled-csv-headerless",
            body: "1,ada\n2,bob\n3,cy\n",
            objects: 1,
            classification: CLASSIFICATION_CSV,
            delimiter: Some(","),
            header_lines: None,
            columns_quoted: Some("false"),
        },
        Dataset {
            case: "a delimited object whose cells are quoted",
            bucket: "crawled-csv-quoted",
            body: "\"id\",\"name\"\n\"1\",\"ada\"\n",
            objects: 1,
            classification: CLASSIFICATION_CSV,
            delimiter: Some(","),
            header_lines: Some("1"),
            columns_quoted: Some("true"),
        },
        Dataset {
            case: "another delimiter of the classifier's own set",
            bucket: "crawled-tsv",
            body: "id\tname\n1\tada\n",
            objects: 1,
            classification: CLASSIFICATION_CSV,
            delimiter: Some("\t"),
            header_lines: Some("1"),
            columns_quoted: Some("false"),
        },
        Dataset {
            case: "one JSON document per line",
            bucket: "crawled-json",
            body: "{\"id\": 1, \"name\": \"ada\"}\n{\"id\": 2, \"name\": \"bob\"}\n",
            objects: 1,
            classification: CLASSIFICATION_JSON,
            // A JSON document names its own members, so the layout has no field delimiter, no
            // header line and no quoting of cells to report.
            delimiter: None,
            header_lines: None,
            columns_quoted: None,
        },
    ];

    for row in &rows {
        let case = row.case;
        let (router, engine) = emulator_with_s3();
        let staged = row.objects();
        let objects: Vec<(&str, &str)> = staged
            .iter()
            .map(|(key, body)| (key.as_str(), body.as_str()))
            .collect();
        stage(&router, row.bucket, &objects).await;
        given_database(&router, DATABASE).await;
        given_crawler(&router, "crawler", row.bucket).await;

        let crawler = crawl_to_the_end(&router, &engine, "crawler").await;
        let crawl_id = crawler
            .pointer("/LastCrawl/MessagePrefix")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the crawl reports its own id, got {crawler}"))
            .to_string();

        let table = table_of(&router, DATASET)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the crawl must write the table {DATASET}"));

        // The table is the crawler's own, written once: no principal of the caller's owns it,
        // the crawl read the data it describes, and the only version of it is the one the
        // create made.
        assert_eq!(
            table.get("Owner").and_then(Value::as_str),
            Some(CRAWLED_TABLE_OWNER),
            "case {case:?}: expected the owner {CRAWLED_TABLE_OWNER}, got {table}"
        );
        assert!(
            table.get("LastAccessTime").and_then(Value::as_f64).is_some(),
            "case {case:?}: the crawl read the data, so the table reports a last access, got \
             {table}"
        );
        assert_eq!(
            table.get("VersionId").and_then(Value::as_str),
            Some(FIRST_TABLE_VERSION_ID),
            "case {case:?}: expected the first version {FIRST_TABLE_VERSION_ID}, got {table}"
        );

        // What the crawl read off the data, parameter by parameter.
        let records = row.records();
        let size = row.size();
        let expected: Vec<(&str, Option<String>)> = vec![
            ("classification", Some(row.classification.to_string())),
            ("UPDATED_BY_CRAWLER", Some("crawler".to_string())),
            ("CRAWL_RUN_ID", Some(crawl_id.clone())),
            ("compressionType", Some(UNCOMPRESSED.to_string())),
            ("typeOfData", Some("file".to_string())),
            ("objectCount", Some(row.objects.to_string())),
            ("sizeKey", Some(size.to_string())),
            ("recordCount", Some(records.to_string())),
            (
                "averageRecordSize",
                Some((size / records.max(1)).to_string()),
            ),
            ("delimiter", row.delimiter.map(str::to_string)),
            ("skip.header.line.count", row.header_lines.map(str::to_string)),
            (
                "columnsOrdered",
                row.delimiter.map(|_| "true".to_string()),
            ),
            ("areColumnsQuoted", row.columns_quoted.map(str::to_string)),
            (
                "CrawlerSchemaSerializerVersion",
                Some(CRAWLER_SCHEMA_VERSION.to_string()),
            ),
            (
                "CrawlerSchemaDeserializerVersion",
                Some(CRAWLER_SCHEMA_VERSION.to_string()),
            ),
        ];
        for (name, held) in &expected {
            assert_eq!(
                parameter(&table, name).as_ref(),
                held.as_ref(),
                "case {case:?}: expected the parameter {name} to be {held:?}, got {table}"
            );
        }

        // The storage descriptor describes the SAME data, so it carries the same properties,
        // and it declares the bucketing of a crawled dataset: none at all.
        assert_eq!(
            table.pointer("/StorageDescriptor/Parameters"),
            table.get("Parameters"),
            "case {case:?}: the descriptor's properties are the table's, got {table}"
        );
        assert_eq!(
            table
                .pointer("/StorageDescriptor/NumberOfBuckets")
                .and_then(Value::as_i64),
            Some(-1),
            "case {case:?}: a crawled dataset declares no bucketing, got {table}"
        );
        assert_eq!(
            table.pointer("/StorageDescriptor/BucketColumns"),
            Some(&json!([])),
            "case {case:?}: no column buckets a crawled dataset, got {table}"
        );
    }
}

/// One crawl of the table below: how it ran, and what the two surfaces that report a crawl must
/// then say about it.
struct Outcome {
    /// What this row is, named in every assertion it makes.
    case: &'static str,
    /// Whether the crawl is STOPPED while it is still under way.
    stopped: bool,
    /// Whether the crawler names the database its output goes to: a crawler that names none has
    /// nowhere to write what it found, so its crawl fails.
    writes_to_a_database: bool,
    /// The `LastCrawlStatus` the crawl must come to rest with.
    status: &'static str,
    /// The `CrawlerHistoryState` it must be listed in.
    history: &'static str,
    /// The tables the catalog must hold once the crawl has come to rest.
    tables: &'static [&'static str],
}

/// Every crawl carries the same CloudWatch Logs binding on both surfaces that report it, and
/// what it wrote — the tables, and the change document it summarises them in — is what IT did:
/// a crawl that ran to its end wrote the dataset's table, one that was stopped first wrote
/// nothing, and one that could not be carried out wrote nothing and says why.
///
/// The rows differ along what became of the crawl, which is what the rule generalises over.
#[tokio::test]
async fn every_crawl_reports_its_log_binding_and_what_it_wrote() {
    let rows = [
        Outcome {
            case: "a crawl that ran to its end",
            stopped: false,
            writes_to_a_database: true,
            status: LAST_CRAWL_STATUS_SUCCEEDED,
            history: CRAWLER_HISTORY_STATE_COMPLETED,
            tables: &[DATASET],
        },
        Outcome {
            case: "a crawl stopped before it came to rest",
            stopped: true,
            writes_to_a_database: true,
            status: LAST_CRAWL_STATUS_SUCCEEDED,
            history: CRAWLER_HISTORY_STATE_STOPPED,
            tables: &[],
        },
        Outcome {
            case: "a crawl with nowhere to write what it found",
            stopped: false,
            writes_to_a_database: false,
            status: LAST_CRAWL_STATUS_FAILED,
            history: CRAWLER_HISTORY_STATE_FAILED,
            tables: &[],
        },
    ];

    for row in &rows {
        let case = row.case;
        let (router, engine) = emulator_with_s3();
        stage(
            &router,
            "crawled-outcomes",
            &[(
                &format!("{DATASET}/part-0.csv"),
                "id,name\n1,ada\n",
            )],
        )
        .await;
        given_database(&router, DATABASE).await;
        let mut body = json!({
            "Name": "crawler",
            "Role": ROLE,
            "Targets": { "S3Targets": [{ "Path": "s3://crawled-outcomes/rows/" }] },
        });
        if row.writes_to_a_database {
            body["DatabaseName"] = json!(DATABASE);
        }
        ok(&router, "CreateCrawler", &body).await;

        let crawler = if row.stopped {
            crawl_and_stop(&router, &engine, "crawler").await
        } else {
            crawl_to_the_end(&router, &engine, "crawler").await
        };

        // The crawl's own report: the status it came to rest with, and the log stream a client
        // following it reads — the crawler surface's group, the crawler's own stream, and this
        // crawl's id as the prefix of its messages.
        assert_eq!(
            crawler.pointer("/LastCrawl/Status").and_then(Value::as_str),
            Some(row.status),
            "case {case:?}: expected the status {}, got {crawler}",
            row.status
        );
        let crawl_id = crawler
            .pointer("/LastCrawl/MessagePrefix")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the crawl reports its own id, got {crawler}"))
            .to_string();
        assert_eq!(
            crawler.pointer("/LastCrawl/LogGroup").and_then(Value::as_str),
            Some(CRAWL_LOG_GROUP),
            "case {case:?}: expected the log group {CRAWL_LOG_GROUP}, got {crawler}"
        );
        assert_eq!(
            crawler
                .pointer("/LastCrawl/LogStream")
                .and_then(Value::as_str),
            Some("crawler"),
            "case {case:?}: the crawler's own name is its log stream, got {crawler}"
        );

        // The listing of the same crawl: one record, read two ways — the same id, the same
        // binding, and the state the RUN came to.
        let listed = crawls_of(&router, "crawler").await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: the crawler ran one crawl, got {listed:?}"
        );
        let crawl = &listed[0];
        assert_eq!(
            (
                crawl.get("CrawlId").and_then(Value::as_str),
                crawl.get("LogGroup").and_then(Value::as_str),
                crawl.get("LogStream").and_then(Value::as_str),
                crawl.get("MessagePrefix").and_then(Value::as_str),
                crawl.get("State").and_then(Value::as_str),
            ),
            (
                Some(crawl_id.as_str()),
                Some(CRAWL_LOG_GROUP),
                Some("crawler"),
                Some(crawl_id.as_str()),
                Some(row.history),
            ),
            "case {case:?}: expected the crawl {crawl_id} bound to its log and listed {}, got \
             {crawl}",
            row.history
        );

        // What the crawl WROTE: the tables are the ones its own writes made, and the summary is
        // the change document of those writes — a crawl that changed no catalog entity has no
        // change to report.
        let held = ok(&router, "GetTables", &json!({ "DatabaseName": DATABASE })).await;
        let written = table_names(&held);
        let expected: Vec<String> = row.tables.iter().map(|table| (*table).to_string()).collect();
        assert_eq!(
            written, expected,
            "case {case:?}: expected the tables {expected:?}, got {written:?}"
        );
        let summary = crawl.get("Summary").and_then(Value::as_str);
        if expected.is_empty() {
            assert_eq!(
                summary, None,
                "case {case:?}: a crawl that changed nothing reports no summary, got {crawl}"
            );
        } else {
            let document: Value = serde_json::from_str(summary.unwrap_or_default())
                .unwrap_or_else(|error| panic!("case {case:?}: the summary is JSON ({error})"));
            let added: Value = serde_json::from_str(
                document
                    .pointer("/TABLE/ADD")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected a TABLE/ADD change, got {document}")
                    }),
            )
            .unwrap_or_else(|error| panic!("case {case:?}: a change is JSON ({error})"));
            assert_eq!(
                added,
                json!({ "Details": { "names": [DATASET] }, "Count": 1 }),
                "case {case:?}: expected the table the crawl added to be named, got {added}"
            );
        }
    }
}

/// A SECOND crawl of the same data rewrites the table the first one added, which its own
/// summary states as the change it made: the document reports what THAT crawl did, not what the
/// catalog holds.
#[tokio::test]
async fn a_second_crawl_summarises_the_table_it_rewrote() {
    let (router, engine) = emulator_with_s3();
    stage(
        &router,
        "crawled-twice",
        &[("rows/part-0.csv", "id,name\n1,ada\n")],
    )
    .await;
    given_database(&router, DATABASE).await;
    given_crawler(&router, "crawler", "crawled-twice").await;

    crawl_to_the_end(&router, &engine, "crawler").await;
    crawl_to_the_end(&router, &engine, "crawler").await;

    let listed = crawls_of(&router, "crawler").await;
    assert_eq!(
        listed.len(),
        2,
        "case \"two crawls\": both crawls are recorded, got {listed:?}"
    );
    for (case, crawl, action) in [
        ("the second crawl", &listed[0], "UPDATE"),
        ("the first crawl", &listed[1], "ADD"),
    ] {
        let summary: Value = serde_json::from_str(
            crawl
                .get("Summary")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: a finished crawl summarises its writes, got {crawl}")),
        )
        .unwrap_or_else(|error| panic!("case {case:?}: the summary is JSON ({error})"));
        let change: Value = serde_json::from_str(
            summary
                .pointer(&format!("/TABLE/{action}"))
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a TABLE/{action} change, got {summary}")
                }),
        )
        .unwrap_or_else(|error| panic!("case {case:?}: a change is JSON ({error})"));
        assert_eq!(
            change,
            json!({ "Details": { "names": [DATASET] }, "Count": 1 }),
            "case {case:?}: expected the one table of the dataset named, got {change}"
        );
        // The crawl states the one change it made and no other.
        assert_eq!(
            summary
                .pointer("/TABLE")
                .and_then(Value::as_object)
                .map(serde_json::Map::len),
            Some(1),
            "case {case:?}: expected exactly the {action} change, got {summary}"
        );
    }
}
