// SPDX-License-Identifier: CC0-1.0

//! What an `UNLOAD` WRITES, and what the statement itself reports about having
//! written it — driven end-to-end against the Data API mounted beside Amazon S3
//! and IAM, so the objects asserted on are the ones Amazon S3 itself serves.
//!
//! The rules under test, each over a TABLE of exports rather than one recorded
//! statement:
//!
//! 1. an export writes its data object under the destination prefix, named
//!    `<slice>_part_<file>` with the extension of the FORMAT it writes
//!    (`.parquet` for the columnar one, none for the text ones) unless
//!    `EXTENSION` names one, and the object really carries the query's rows in
//!    that format — a Parquet object being read back here by a Parquet reader;
//! 2. the statement reports no rows: an `UNLOAD` FINISHES with no result set,
//!    `ResultRows` 0 and `ResultSize` 0, because the rows it wrote to Amazon S3
//!    are neither rows it returned nor rows it affected;
//! 3. a destination that already holds objects is refused, in the engine's own
//!    words and naming the path prefix the export would have written under,
//!    unless `ALLOWOVERWRITE` says otherwise — and a refused export leaves what
//!    is there untouched.

use ::parquet::file::reader::{FileReader, SerializedFileReader};
use ::parquet::record::Field;
use serde_json::json;

use crate::warehouse_data_plane::Harness;

/// The bucket every export of this suite writes into.
const BUCKET: &str = "unload-formats";

/// The query every export unloads, and the rows it produces: two rows of a whole
/// number, a character value and a value that is NULL in one of them — so what
/// the written object has to carry spans the kinds a column can hold.
const QUERY: &str = "SELECT id, name, note FROM unloaded ORDER BY id";

/// The name of the ONE data object an export writes, after its destination
/// prefix: one slice writes one file.
const DATA_OBJECT: &str = "0000_part_00";

/// One export: the format it names, the extension its object's name must end
/// with, and the body that object must carry when the format is a text one.
struct Format {
    case: &'static str,
    /// The destination prefix this export writes under.
    prefix: &'static str,
    /// The format options the statement carries, as written.
    options: &'static str,
    /// The extension the written object's name ends with.
    extension: &'static str,
    /// The text the object must carry, or `None` for the columnar format, whose
    /// object is read back with a Parquet reader instead.
    text: Option<&'static str>,
}

/// The formats an `UNLOAD` writes, as the *UNLOAD* reference lists them —
/// `[ FORMAT [ AS ] ] { CSV | PARQUET | JSON }` beside the default
/// character-delimited form — plus the extension override that applies to all of
/// them.
const FORMATS: &[Format] = &[
    Format {
        case: "the default character-delimited form",
        prefix: "delimited/",
        options: "",
        extension: "",
        text: Some("1|one|first\n2|two|\n"),
    },
    Format {
        case: "CSV",
        prefix: "csv/",
        options: "FORMAT AS CSV",
        extension: "",
        text: Some("1,one,first\n2,two,\n"),
    },
    Format {
        case: "JSON",
        prefix: "json/",
        options: "FORMAT AS JSON",
        extension: "",
        text: Some(
            "{\"id\":\"1\",\"name\":\"one\",\"note\":\"first\"}\n\
             {\"id\":\"2\",\"name\":\"two\",\"note\":null}\n",
        ),
    },
    Format {
        case: "PARQUET, named after FORMAT AS",
        prefix: "parquet-format-as/",
        options: "FORMAT AS PARQUET",
        extension: ".parquet",
        text: None,
    },
    Format {
        case: "PARQUET, named on its own",
        prefix: "parquet-bare/",
        options: "PARQUET",
        extension: ".parquet",
        text: None,
    },
    Format {
        case: "PARQUET with an extension the statement names itself",
        prefix: "parquet-extension/",
        options: "PARQUET EXTENSION '.parq'",
        extension: ".parq",
        text: None,
    },
];

/// The rows `QUERY` produces, as each written object has to carry them: the
/// whole number, the character value, and the note that is NULL in the second
/// row.
const ROWS: [(i64, &str, Option<&str>); 2] = [(1, "one", Some("first")), (2, "two", None)];

/// Create the cluster, the bucket and the table every case of this suite
/// unloads, and answer the harness they live on.
async fn fixture(cluster: &str) -> Harness {
    let harness = Harness::new();
    harness.create_cluster(cluster).await;
    harness.create_bucket(BUCKET).await;
    harness
        .run_ok(
            "fixture",
            cluster,
            "CREATE TABLE unloaded (id INTEGER, name VARCHAR(16), note VARCHAR(16))",
        )
        .await;
    harness
        .run_ok(
            "fixture",
            cluster,
            "INSERT INTO unloaded VALUES (1, 'one', 'first'), (2, 'two', NULL)",
        )
        .await;
    harness
}

/// The bytes Amazon S3 serves for one object, or `None` when it holds none
/// under that key.
async fn object_bytes(harness: &Harness, key: &str) -> Option<Vec<u8>> {
    let (status, body) = harness
        .s3("GET", &format!("/{BUCKET}/{key}"), Vec::new())
        .await;
    (status == 200).then_some(body)
}

/// The rows a Parquet object carries, read back with the Apache reader of that
/// format: one list of `<column>=<value>` per row, in the order the file holds
/// them.
fn parquet_rows(case: &str, body: &[u8]) -> Vec<Vec<String>> {
    let reader = SerializedFileReader::new(::bytes::Bytes::copy_from_slice(body))
        .unwrap_or_else(|reason| {
            panic!("case {case:?}: the written object must be a Parquet file: {reason}")
        });
    let records = reader
        .get_row_iter(None)
        .unwrap_or_else(|reason| panic!("case {case:?}: its records must be readable: {reason}"));
    records
        .map(|record| {
            let record = record
                .unwrap_or_else(|reason| panic!("case {case:?}: a record must decode: {reason}"));
            record
                .get_column_iter()
                .map(|(name, field)| {
                    let value = match field {
                        Field::Null => "NULL".to_string(),
                        Field::Bytes(bytes) => {
                            String::from_utf8_lossy(bytes.data()).into_owned()
                        }
                        Field::Str(text) => text.clone(),
                        other => other.to_string(),
                    };
                    format!("{name}={value}")
                })
                .collect()
        })
        .collect()
}

/// The rows `QUERY` produces as [`parquet_rows`] reports them.
fn expected_parquet_rows() -> Vec<Vec<String>> {
    ROWS.iter()
        .map(|(id, name, note)| {
            vec![
                format!("id={id}"),
                format!("name={name}"),
                format!("note={}", note.unwrap_or("NULL")),
            ]
        })
        .collect()
}

/// RULE: an export writes its data object under the destination prefix with the
/// extension of the format it writes, that object really carries the query's
/// rows in that format, and the statement itself reports no rows at all.
#[tokio::test]
async fn an_unload_writes_its_objects_in_the_format_it_names() {
    let cluster = "unload-formats";
    let harness = fixture(cluster).await;

    for format in FORMATS {
        let prefix = format!("exports/{}", format.prefix);
        let described = harness
            .run_ok(
                format.case,
                cluster,
                &format!(
                    "UNLOAD ('{QUERY}') TO 's3://{BUCKET}/{prefix}' IAM_ROLE default {}",
                    format.options
                ),
            )
            .await;

        // The rows went to Amazon S3, so they are neither rows the statement
        // returned nor rows it affected.
        assert_eq!(
            (
                described["HasResultSet"].clone(),
                described["ResultRows"].clone(),
                described["ResultSize"].clone(),
            ),
            (json!(false), json!(0), json!(0)),
            "case {:?}: an export reports no result set and no rows, got {described}",
            format.case
        );
        assert!(
            described["Error"].is_null(),
            "case {:?}: an export that wrote its objects reports no error, got {described}",
            format.case
        );

        let key = format!("{prefix}{DATA_OBJECT}{}", format.extension);
        let body = object_bytes(&harness, &key).await.unwrap_or_else(|| {
            panic!(
                "case {:?}: the export must write {key}, which a reader can fetch",
                format.case
            )
        });
        match format.text {
            Some(expected) => assert_eq!(
                String::from_utf8_lossy(&body),
                expected,
                "case {:?}: the written object must carry the query's rows",
                format.case
            ),
            None => {
                let read = parquet_rows(format.case, &body);
                assert_eq!(
                    read,
                    expected_parquet_rows(),
                    "case {:?}: the Parquet object must carry the query's rows",
                    format.case
                );
            }
        }
    }
}

/// RULE: "by default, UNLOAD fails if it finds files that it would possibly
/// overwrite" — the refusal is the engine's own sentence followed by the path
/// prefix the export would have written under, nothing is written, and
/// `ALLOWOVERWRITE` is what lets the same statement through.
///
/// The rows are the destinations a prefix can be non-empty in: the export's own
/// data object, and an unrelated object a caller staged under the same prefix.
#[tokio::test]
async fn an_unload_refuses_a_destination_that_already_holds_objects() {
    let cluster = "unload-overwrite";
    let harness = fixture(cluster).await;

    // (case, prefix, what already sits under it)
    let rows: [(&str, &str, Option<&str>); 2] = [
        ("an export's own object from an earlier run", "taken/", None),
        (
            "an object a caller staged under the prefix",
            "staged/",
            Some("staged/notes.txt"),
        ),
    ];

    for (case, prefix, staged) in rows {
        let unload = format!(
            "UNLOAD ('{QUERY}') TO 's3://{BUCKET}/{prefix}' IAM_ROLE default FORMAT AS PARQUET"
        );
        let held = match staged {
            Some(key) => {
                harness.put_object(BUCKET, key, "staged").await;
                key.to_string()
            }
            None => {
                harness.run_ok(case, cluster, &unload).await;
                format!("{prefix}{DATA_OBJECT}.parquet")
            }
        };
        let before = object_bytes(&harness, &held)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the destination must hold {held}"));

        let refused = harness.run_failing(case, cluster, &unload).await;
        let mut lines = refused.lines();
        assert_eq!(
            lines.next(),
            Some(
                "ERROR: Specified unload destination on S3 is not empty. Consider using a \
                 different bucket / prefix, manually removing the target files in S3, or using \
                 the ALLOWOVERWRITE option."
            ),
            "case {case:?}: expected the engine's own refusal, got {refused:?}"
        );
        assert!(
            refused.contains(&format!("Path prefix: s3://{BUCKET}/{prefix}")),
            "case {case:?}: the refusal must name the destination the statement gave, got \
             {refused:?}"
        );
        assert_eq!(
            object_bytes(&harness, &held).await,
            Some(before),
            "case {case:?}: a refused export leaves the objects at the destination untouched"
        );

        // The same statement with ALLOWOVERWRITE writes into the non-empty
        // prefix.
        harness
            .run_ok(case, cluster, &format!("{unload} ALLOWOVERWRITE"))
            .await;
        let written = object_bytes(&harness, &format!("{prefix}{DATA_OBJECT}.parquet"))
            .await
            .unwrap_or_else(|| {
                panic!("case {case:?}: ALLOWOVERWRITE must let the export write its object")
            });
        assert_eq!(
            parquet_rows(case, &written),
            expected_parquet_rows(),
            "case {case:?}: the overwriting export must write the query's rows"
        );
    }
}
