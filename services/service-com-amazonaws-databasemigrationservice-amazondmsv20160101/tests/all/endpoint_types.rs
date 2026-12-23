// SPDX-License-Identifier: CC0-1.0

//! `DescribeEndpointTypes` over the real wire path (`POST /` with
//! `X-Amz-Target: AmazonDMSv20160101.DescribeEndpointTypes`).
//!
//! The rules under test:
//!
//! 1. The report lists the endpoint types the SERVICE runs: one entry per database engine and
//!    direction DMS migrates data in, carrying that engine's name and expanded name, the
//!    direction as `ReplicationEndpointTypeValue` models it, whether change data capture works
//!    for the pair, and the DMS engine version the engine's support was released in — reported
//!    only for an engine released late enough for DMS to publish one. The entries are
//!    published by the engine's expanded name, an engine's source entry before its target
//!    entry.
//! 2. Each published filter name narrows the report by the matching attribute
//!    (`engine-name`, `endpoint-type`), filters combine, and a value matching no entry is an
//!    empty answer rather than a failure: the operation models no error.
//! 3. Every engine an endpoint can be CREATED for is one the report lists, in the direction the
//!    endpoint was created in.
//! 4. A filter name the report does not publish is refused with the sentence DMS answers an
//!    unrecognized filter name with.
//! 5. `MaxRecords` is read as the member doc publishes it (default 100, minimum 20, maximum
//!    100), and a `Marker` walks the catalog once: no entry twice, none skipped, and the last
//!    page carries no marker.
//! 6. The report is a read: two calls in a row answer the same thing, and asking leaves the
//!    account holding nothing.
//! 7. An engine has ONE expanded name: the one the catalog publishes for it is the one a
//!    created endpoint of that engine reports.
//!
//! The rows span what the rules generalise over: which engine an entry is for (engines DMS
//! runs in both directions, as a source only, as a target only, and one it supports for a full
//! load only), which filter name narrows the report and which value it carries (a match, a
//! combination, a value naming nothing), and which page size a request asks for (each
//! published bound, one past each, and none).

use serde_json::{json, Value};

use crate::migration_task_slice::{error_code, text, Emulator};

/// The error code a value this service will not accept is refused with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The error code a request this service refuses on a rule the model cannot express carries.
const VALIDATION: &str = "ValidationException";

/// The entries `DescribeEndpointTypes` reports for `body`, asserting a 200.
async fn reported(emulator: &Emulator, case: &str, body: &Value) -> Vec<Value> {
    emulator
        .ok(case, "DescribeEndpointTypes", body)
        .await
        .pointer("/SupportedEndpointTypes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `(EngineName, EndpointType)` pair of every entry in `entries`, in report order.
fn pairs(entries: &[Value]) -> Vec<(String, String)> {
    entries
        .iter()
        .map(|entry| {
            (
                text(entry, "/EngineName"),
                text(entry, "/EndpointType"),
            )
        })
        .collect()
}

/// The entries of `entries` that are for `engine_name`.
fn of_engine(entries: &[Value], engine_name: &str) -> Vec<Value> {
    entries
        .iter()
        .filter(|entry| text(entry, "/EngineName") == engine_name)
        .cloned()
        .collect()
}

#[tokio::test]
async fn the_report_lists_an_entry_per_engine_and_direction_the_service_runs() {
    let emulator = Emulator::new();
    let all = reported(&emulator, "the whole catalog", &json!({ "MaxRecords": 100 })).await;

    // The rows are engines the model carries an endpoint for, spanning the directions DMS
    // runs an engine in and whether it can keep replicating changes there: an engine DMS
    // migrates both ways, one it only reads, one it only writes, ones it supports for a full
    // load only (Azure SQL Database as a source, Babelfish as a target), engines whose
    // published entry carries a minimum replication engine version, and engines whose entry
    // carries none because DMS ran them before it reported the member.
    for (engine_name, directions, display_name, supports_cdc, minimum_version) in [
        (
            "mysql",
            &["source", "target"][..],
            "MySQL",
            true,
            None::<&str>,
        ),
        ("s3", &["source", "target"][..], "Amazon S3", true, None),
        ("mongodb", &["source"][..], "MongoDB", true, None),
        (
            "dynamodb",
            &["target"][..],
            "Amazon DynamoDB",
            true,
            None,
        ),
        (
            "azuredb",
            &["source"][..],
            "Microsoft Azure SQL Database",
            false,
            None,
        ),
        (
            "kafka",
            &["target"][..],
            "Kafka",
            true,
            Some("3.3.1"),
        ),
        (
            "opensearch",
            &["target"][..],
            "Amazon OpenSearch Service (successor to Amazon Elasticsearch Service)",
            true,
            None,
        ),
        (
            "timestream",
            &["target"][..],
            "Amazon Timestream",
            true,
            Some("3.5.1"),
        ),
        (
            "dms-transfer",
            &["source"][..],
            "AWS DMS Transfer",
            true,
            None,
        ),
        (
            "babelfish",
            &["target"][..],
            "Babelfish",
            false,
            Some("3.4.7"),
        ),
        (
            "db2",
            &["source", "target"][..],
            "IBM Db2 LUW",
            true,
            None,
        ),
        (
            "sybase",
            &["source", "target"][..],
            "SAP Sybase ASE",
            true,
            None,
        ),
        (
            "neptune",
            &["target"][..],
            "Amazon Neptune",
            false,
            Some("3.3.2"),
        ),
        (
            "docdb",
            &["source", "target"][..],
            "Amazon DocumentDB (with MongoDB compatibility)",
            true,
            Some("3.1.1"),
        ),
        (
            "elasticsearch",
            &["target"][..],
            "Amazon Elasticsearch Service (Deprecated. Please use Amazon OpenSearch Service)",
            true,
            Some("3.1.1"),
        ),
        (
            "kinesis",
            &["target"][..],
            "Amazon Kinesis",
            true,
            Some("3.1.3"),
        ),
        (
            "db2-zos",
            &["source"][..],
            "IBM Db2 for z/OS",
            false,
            Some("3.4.7"),
        ),
    ] {
        let entries = of_engine(&all, engine_name);
        assert_eq!(
            entries
                .iter()
                .map(|entry| text(entry, "/EndpointType"))
                .collect::<Vec<String>>(),
            directions,
            "case {engine_name:?}: expected an entry per direction DMS runs the engine in, \
             got {entries:?}"
        );
        for entry in &entries {
            assert_eq!(
                (
                    entry.pointer("/EngineDisplayName").cloned(),
                    entry.pointer("/SupportsCDC").cloned(),
                    entry
                        .pointer("/ReplicationInstanceEngineMinimumVersion")
                        .and_then(Value::as_str),
                ),
                (
                    Some(json!(display_name)),
                    Some(json!(supports_cdc)),
                    minimum_version
                ),
                "case {engine_name:?}: expected the engine's expanded name, its change-data-\
                 capture support and its minimum engine version, got {entry:?}"
            );
        }
    }

    // Every entry names one of the two directions the enum models, and no pair is listed
    // twice.
    let listed = pairs(&all);
    for (engine_name, endpoint_type) in &listed {
        assert!(
            ["source", "target"].contains(&endpoint_type.as_str()),
            "case {engine_name:?}: expected a modelled endpoint type, got {endpoint_type:?}"
        );
        assert_eq!(
            listed
                .iter()
                .filter(|pair| pair == &&(engine_name.clone(), endpoint_type.clone()))
                .count(),
            1,
            "case {engine_name:?}: expected the {endpoint_type:?} entry once, got {listed:?}"
        );
    }

    // The entries are PUBLISHED by the engine's expanded name, an engine's source entry
    // before its target entry: the order a caller walking the report reads it in.
    let published: Vec<(String, String)> = all
        .iter()
        .map(|entry| {
            (
                text(entry, "/EngineDisplayName").to_lowercase(),
                text(entry, "/EndpointType"),
            )
        })
        .collect();
    let mut expected_order = published.clone();
    expected_order.sort();
    assert_eq!(
        published, expected_order,
        "case \"the published order\": expected the entries by expanded name with source \
         before target, got {published:?}"
    );
}

#[tokio::test]
async fn each_published_filter_name_narrows_the_report_and_filters_combine() {
    let emulator = Emulator::new();
    let all = reported(&emulator, "the whole catalog", &json!({ "MaxRecords": 100 })).await;

    // One filter name at a time, over values spanning the attribute: an engine DMS runs both
    // ways, one it runs one way, two engines at once, and each direction.
    for (case, filters) in [
        (
            "one engine",
            json!([{ "Name": "engine-name", "Values": ["postgres"] }]),
        ),
        (
            "a target-only engine",
            json!([{ "Name": "engine-name", "Values": ["kinesis"] }]),
        ),
        (
            "two engines at once",
            json!([{ "Name": "engine-name", "Values": ["oracle", "redshift"] }]),
        ),
        (
            "every source",
            json!([{ "Name": "endpoint-type", "Values": ["source"] }]),
        ),
        (
            "every target",
            json!([{ "Name": "endpoint-type", "Values": ["target"] }]),
        ),
    ] {
        let narrowed = reported(
            &emulator,
            case,
            &json!({ "Filters": filters, "MaxRecords": 100 }),
        )
        .await;
        let expected: Vec<Value> = all
            .iter()
            .filter(|entry| {
                filters.as_array().unwrap_or(&Vec::new()).iter().all(|filter| {
                    let member = match text(filter, "/Name").as_str() {
                        "engine-name" => text(entry, "/EngineName"),
                        _ => text(entry, "/EndpointType"),
                    };
                    filter
                        .pointer("/Values")
                        .and_then(Value::as_array)
                        .is_some_and(|values| values.contains(&json!(member)))
                })
            })
            .cloned()
            .collect();
        assert!(
            !narrowed.is_empty(),
            "case {case:?}: expected the filter to match part of the catalog, got nothing"
        );
        assert_eq!(
            narrowed, expected,
            "case {case:?}: expected the entries of the unnarrowed report that match the \
             filter, got {narrowed:?}"
        );
    }

    // Two filters narrow to the intersection: the one direction of the one engine.
    let both = reported(
        &emulator,
        "an engine in one direction",
        &json!({
            "Filters": [
                { "Name": "engine-name", "Values": ["sqlserver"] },
                { "Name": "endpoint-type", "Values": ["target"] },
            ],
        }),
    )
    .await;
    assert_eq!(
        pairs(&both),
        vec![("sqlserver".to_string(), "target".to_string())],
        "case \"an engine in one direction\": expected the one entry both filters match, got \
         {both:?}"
    );

    // A value that matches no entry is an empty answer, not a refusal: this operation models
    // no error. The rows span how a value can match nothing — text naming no engine, a
    // direction spelled as a stored endpoint reports it, an engine DMS runs only the other
    // way, and a blank.
    for (case, filters) in [
        (
            "an engine DMS does not run",
            json!([{ "Name": "engine-name", "Values": ["cockroachdb"] }]),
        ),
        (
            "a direction in the response casing of an endpoint",
            json!([{ "Name": "endpoint-type", "Values": ["SOURCE"] }]),
        ),
        (
            "an engine in the direction DMS does not run it",
            json!([
                { "Name": "engine-name", "Values": ["dynamodb"] },
                { "Name": "endpoint-type", "Values": ["source"] },
            ]),
        ),
        (
            "a blank engine name",
            json!([{ "Name": "engine-name", "Values": [""] }]),
        ),
    ] {
        let narrowed = reported(&emulator, case, &json!({ "Filters": filters })).await;
        assert!(
            narrowed.is_empty(),
            "case {case:?}: expected an empty report, got {narrowed:?}"
        );
    }
}

#[tokio::test]
async fn the_report_lists_the_engine_and_direction_an_endpoint_was_created_for() {
    let emulator = Emulator::new();

    // The rows span the directions an endpoint is created in and the engines behind them: a
    // relational engine DMS runs both ways, an object store, a stream target and a document
    // store source.
    for (identifier, endpoint_type, engine_name) in [
        ("et-mysql-source", "source", "mysql"),
        ("et-s3-target", "target", "s3"),
        ("et-kinesis-target", "target", "kinesis"),
        ("et-mongodb-source", "source", "mongodb"),
    ] {
        let arn = emulator
            .endpoint(identifier, endpoint_type, engine_name)
            .await;

        // What the endpoint was stored as, read back through the implemented describe: the
        // engine the filter below is built from is the stored one, not the request's text.
        let read_back = emulator
            .ok(
                identifier,
                "DescribeEndpoints",
                &json!({ "Filters": [{ "Name": "endpoint-arn", "Values": [arn] }] }),
            )
            .await;
        let stored_engine = text(&read_back, "/Endpoints/0/EngineName");
        let stored_type = text(&read_back, "/Endpoints/0/EndpointType");
        assert_eq!(
            (stored_engine.as_str(), stored_type.as_str()),
            (engine_name, endpoint_type.to_uppercase().as_str()),
            "case {identifier:?}: expected the endpoint to be stored for the engine and \
             direction it was created for, got {read_back}"
        );

        let narrowed = reported(
            &emulator,
            identifier,
            &json!({ "Filters": [{ "Name": "engine-name", "Values": [stored_engine] }] }),
        )
        .await;
        assert!(
            pairs(&narrowed).contains(&(engine_name.to_string(), endpoint_type.to_string())),
            "case {identifier:?}: expected the catalog to list the engine in the direction \
             the endpoint was created in, got {narrowed:?}"
        );
    }
}

#[tokio::test]
async fn a_created_endpoint_and_the_catalog_publish_one_expanded_engine_name() {
    let emulator = Emulator::new();

    // One expanded name per engine, wherever it is read: the rows span the forms the name
    // takes — the data store's own brand, a name DMS writes its own prefix into, one that
    // names the service it succeeded, one spelled as the vendor publishes the product, and
    // a control whose name is the engine itself.
    for (case, engine_name, endpoint_type) in [
        ("a streaming target", "kafka", "target"),
        ("a search target", "opensearch", "target"),
        ("a file-transfer source", "dms-transfer", "source"),
        ("a relational target", "db2", "target"),
        ("a time-series target", "timestream", "target"),
        ("a relational source", "mysql", "source"),
    ] {
        let identifier = format!("display-name-{engine_name}");
        let arn = emulator
            .endpoint(&identifier, endpoint_type, engine_name)
            .await;

        // What the created endpoint reports, read back through the implemented describe.
        let read_back = emulator
            .ok(
                case,
                "DescribeEndpoints",
                &json!({ "Filters": [{ "Name": "endpoint-arn", "Values": [arn] }] }),
            )
            .await;
        let on_the_endpoint = text(&read_back, "/Endpoints/0/EngineDisplayName");

        // What the catalog publishes for the same engine and direction.
        let narrowed = reported(
            &emulator,
            case,
            &json!({
                "Filters": [
                    { "Name": "engine-name", "Values": [engine_name] },
                    { "Name": "endpoint-type", "Values": [endpoint_type] },
                ],
            }),
        )
        .await;
        assert_eq!(
            narrowed.len(),
            1,
            "case {case:?}: expected the catalog to list {engine_name} as a {endpoint_type}, \
             got {narrowed:?}"
        );
        let in_the_catalog = text(&narrowed[0], "/EngineDisplayName");
        assert!(
            !in_the_catalog.is_empty() && in_the_catalog != engine_name,
            "case {case:?}: expected the catalog to carry the engine's EXPANDED name, got \
             {in_the_catalog:?}"
        );
        assert_eq!(
            on_the_endpoint, in_the_catalog,
            "case {case:?}: expected the endpoint and the catalog to publish one expanded \
             name, got {on_the_endpoint:?} and {in_the_catalog:?}"
        );
    }
}

#[tokio::test]
async fn a_filter_name_the_report_does_not_publish_is_refused() {
    let emulator = Emulator::new();

    // The rows span where a caller could have got the name from: a name another DMS report
    // publishes, one shaped like a member of this report's own output, and text that names
    // nothing.
    for (case, name) in [
        ("a name another report publishes", "endpoint-id"),
        ("a name shaped like an output member", "supports-cdc"),
        ("text that names nothing", "not-a-filter"),
    ] {
        let (status, response) = emulator
            .call(
                "DescribeEndpointTypes",
                &json!({ "Filters": [{ "Name": name, "Values": ["mysql"] }] }),
            )
            .await;
        assert_eq!(
            (status, error_code(&response), text(&response, "/message")),
            (
                400,
                INVALID_PARAMETER_VALUE.to_string(),
                format!("Unrecognized filter name: {name}")
            ),
            "case {case:?}: expected the filter name to be refused, got {status} {response}"
        );
    }
}

#[tokio::test]
async fn max_records_is_read_as_published_and_a_marker_walks_the_catalog_once() {
    let emulator = Emulator::new();
    let all = reported(&emulator, "the whole catalog", &json!({ "MaxRecords": 100 })).await;

    // "Default: 100" — a request naming no page size is answered with the same first page as
    // one naming the maximum.
    let defaulted = reported(&emulator, "no page size", &json!({})).await;
    assert_eq!(
        defaulted, all,
        "case \"no page size\": expected the default page size to be the published maximum, \
         got {defaulted:?}"
    );

    // Each published bound is accepted; one past each is refused with the fixed sentence
    // naming the range, which carries nothing of the request.
    for (case, requested, accepted) in [
        ("the published minimum", 20, true),
        ("the published maximum", 100, true),
        ("one below the minimum", 19, false),
        ("one above the maximum", 101, false),
    ] {
        let (status, response) = emulator
            .call(
                "DescribeEndpointTypes",
                &json!({ "MaxRecords": requested }),
            )
            .await;
        if accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected {requested} to be accepted, got {status} {response}"
            );
        } else {
            assert_eq!(
                (status, error_code(&response), text(&response, "/message")),
                (
                    400,
                    INVALID_PARAMETER_VALUE.to_string(),
                    "Invalid value for max records. Must be between 20 and 100".to_string()
                ),
                "case {case:?}: expected {requested} to be refused, got {status} {response}"
            );
        }
    }

    // The smallest page the member doc allows walks the whole catalog: every entry once, in
    // the order the unpaged report lists them, and the last page carries no marker.
    let size = 20usize;
    let mut walked: Vec<Value> = Vec::new();
    let mut marker: Option<String> = None;
    for page in 0..10 {
        let body = match &marker {
            Some(marker) => json!({ "MaxRecords": size, "Marker": marker }),
            None => json!({ "MaxRecords": size }),
        };
        let case = format!("page {page}");
        let response = emulator.ok(&case, "DescribeEndpointTypes", &body).await;
        let entries = response
            .pointer("/SupportedEndpointTypes")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert!(
            entries.len() <= size,
            "case {case:?}: expected at most {size} entries, got {entries:?}"
        );
        walked.extend(entries);
        marker = response
            .pointer("/Marker")
            .and_then(Value::as_str)
            .map(str::to_string);
        if marker.is_none() {
            break;
        }
    }
    assert_eq!(
        marker, None,
        "case \"the last page\": expected the walk to end without a marker, got {marker:?}"
    );
    assert_eq!(
        walked, all,
        "case \"the walk\": expected the paged walk to cover the catalog exactly once, got \
         {} entries",
        walked.len()
    );

    // A marker this emulator did not mint names no entry to resume at.
    let (status, response) = emulator
        .call("DescribeEndpointTypes", &json!({ "Marker": "not-a-marker" }))
        .await;
    assert_eq!(
        (status, error_code(&response)),
        (400, VALIDATION.to_string()),
        "case \"a marker the service did not mint\": expected a refusal, got {status} \
         {response}"
    );
}

#[tokio::test]
async fn asking_for_the_catalog_changes_nothing() {
    let emulator = Emulator::new();

    let first = reported(&emulator, "a first reading", &json!({ "MaxRecords": 100 })).await;
    let again = reported(&emulator, "a second reading", &json!({ "MaxRecords": 100 })).await;
    assert_eq!(
        again, first,
        "case \"a second reading\": expected the catalog to read the same twice, got {again:?}"
    );

    // Asking what endpoint types exist creates no endpoint.
    let (status, response) = emulator.call("DescribeEndpoints", &json!({})).await;
    assert_eq!(
        (status, response.pointer("/Endpoints").cloned()),
        (200, Some(json!([]))),
        "case \"a second reading\": expected the account to hold no endpoint, got {status} \
         {response}"
    );
}
