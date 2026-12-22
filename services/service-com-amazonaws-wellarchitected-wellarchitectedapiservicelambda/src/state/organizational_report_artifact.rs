// SPDX-License-Identifier: CC0-1.0

//! The ARTIFACT of an Organizational Report: where it is downloaded from, what a fetch of
//! that address answers, and the three formats it is written in.
//!
//! `GetAgentOrganizationalReportData` "Retrieves the data artifact for a completed
//! Organizational Report as a short-lived presigned S3 URL. The response contains the URL
//! in downloadUrl and its expiration in expiresAt" (`smithy_query(query="doc",
//! shape="GetAgentOrganizationalReportData")`), so the operation hands out a DOWNLOAD
//! LOCATION rather than the artifact itself, and the halves of that live here:
//!
//! * WHERE it is downloaded from ([`organizational_report_data_url`]): an address PRESIGNED
//!   against this emulator's own signer for
//!   [`ORGANIZATIONAL_REPORT_DOWNLOAD_VALIDITY`], so a caller that follows it reaches the
//!   emulator that answered rather than an address nothing serves, and the address stops
//!   working once that validity has passed — which is what `expiresAt` reports. It names
//!   the Region and the report it is the artifact of, and the format it is written in, so
//!   no two artifacts share one address and two reads of one report in one format hand out
//!   the same location.
//! * WHAT a fetch of that address answers ([`organizational_report_artifact_at_address`]):
//!   the rows the report's own snapshot captured, written in the format its address names
//!   — so what a client downloads is this emulator's own record of those recommendations
//!   and never a document invented for the download. An address naming a report this
//!   endpoint no longer holds answers nothing, and the route that serves it reports that as
//!   a location with nothing at it ([`crate::service::organizational_report_data`]).
//! * WHAT it is written in ([`organizational_report_artifact`]): the "CSV, JSON, or Parquet
//!   artifacts" the pipeline writes (`smithy_query(query="doc",
//!   shape="OrganizationalReportState")`), each produced by the format's own maintained
//!   writer over ONE set of rows and ONE set of columns, so the three encodings of a report
//!   carry the same values.
//!
//! Nothing here writes to the store: the artifact is a projection of the report's own
//! record, so handing out its address and serving it leave the store exactly as the next
//! caller would have found it.

use std::io::Write;

use super::*;

/// The path segment the artifacts of this service's Organizational Reports are served
/// under. It is what makes a request one of this plane's, rather than the report it names:
/// an address for a report this store no longer holds is still answered by this plane.
pub const ORGANIZATIONAL_REPORT_DATA_PATH_SEGMENT: &str = "agent-organizational-report-data";

/// How long an address this service hands out for a report's artifact stays valid.
///
/// A CHOSEN bound: the model calls the URL "short-lived" and publishes no duration for it,
/// so this is the span this emulator signs the location for — long enough for a caller to
/// follow the URL the call answered with, and short enough that one cached or shared stops
/// working rather than serving a report's data for ever.
pub const ORGANIZATIONAL_REPORT_DOWNLOAD_VALIDITY: Duration = Duration::from_secs(15 * 60);

/// `OrganizationalReportFormat$CSV` — the delimited encoding of the artifact.
pub const ORGANIZATIONAL_REPORT_FORMAT_CSV: &str = "CSV";

/// `OrganizationalReportFormat$JSON` — the object encoding of the artifact.
pub const ORGANIZATIONAL_REPORT_FORMAT_JSON: &str = "JSON";

/// `OrganizationalReportFormat$PARQUET` — the columnar encoding of the artifact.
pub const ORGANIZATIONAL_REPORT_FORMAT_PARQUET: &str = "PARQUET";

/// The columns one row of the artifact carries, in the order every encoding writes them.
///
/// Each one is a member `AgentRecommendationSummary` publishes for the recommendation the
/// row reports (`smithy_query(query="shape", shape="AgentRecommendationSummary")`), plus
/// the account of the profile it belongs to — which is what places a recommendation in the
/// organization the report is over. Spelled as the API spells the member, so a client that
/// reads the API can read the artifact.
pub const ORGANIZATIONAL_REPORT_COLUMNS: &[&str] = &[
    "recommendationArn",
    "profileArn",
    "accountId",
    "generationId",
    "pillar",
    "type",
    "status",
    "priority",
    "title",
    "createdAt",
    "lastModifiedAt",
];

/// The media type the artifact of `format` is served as, or `None` when `format` names no
/// published encoding.
pub fn organizational_report_media_type(format: &str) -> Option<&'static str> {
    match format {
        ORGANIZATIONAL_REPORT_FORMAT_CSV => Some("text/csv"),
        ORGANIZATIONAL_REPORT_FORMAT_JSON => Some("application/json"),
        ORGANIZATIONAL_REPORT_FORMAT_PARQUET => Some("application/vnd.apache.parquet"),
        _ => None,
    }
}

/// The extension the artifact of `format` is addressed under, or `None` when `format` names
/// no published encoding. It is the LAST part of the object's address, so the address names
/// which encoding is at it.
pub fn organizational_report_extension(format: &str) -> Option<&'static str> {
    match format {
        ORGANIZATIONAL_REPORT_FORMAT_CSV => Some("csv"),
        ORGANIZATIONAL_REPORT_FORMAT_JSON => Some("json"),
        ORGANIZATIONAL_REPORT_FORMAT_PARQUET => Some("parquet"),
        _ => None,
    }
}

/// The format an artifact extension names, the other way round from
/// [`organizational_report_extension`], so the address this service hands out and the
/// request it claims back cannot disagree about the encoding.
pub fn organizational_report_format_of(extension: &str) -> Option<&'static str> {
    [
        ORGANIZATIONAL_REPORT_FORMAT_CSV,
        ORGANIZATIONAL_REPORT_FORMAT_JSON,
        ORGANIZATIONAL_REPORT_FORMAT_PARQUET,
    ]
    .into_iter()
    .find(|format| organizational_report_extension(format) == Some(extension))
}

/// The path, on this emulator, the artifact of the report `report_id` of `region` is served
/// at in `format`. Decoded, as the signer takes it, and read back by the route that serves
/// it ([`organizational_report_data_in_path`]).
///
/// The Region is part of the path because it is part of a report's address: a report is
/// served only through the endpoint that created it, so two Regions may each hold a report
/// under one id and each of those has an artifact of its own. The format is the object's
/// extension, because the three encodings of one report are three objects.
///
/// `None` when `format` names no published encoding, which no caller of this reaches: the
/// operation refuses such a value before it addresses anything.
pub fn organizational_report_data_path(
    region: &str,
    report_id: &str,
    format: &str,
) -> Option<String> {
    let extension = organizational_report_extension(format)?;
    Some(format!(
        "/{ORGANIZATIONAL_REPORT_DATA_PATH_SEGMENT}/{region}/{account}/{report_id}.{extension}",
        account = ::engine::emulator_account_id(),
    ))
}

/// The Region, report id and format whose artifact `segments` are the path of, or `None`
/// when they are the path of no artifact of this service.
///
/// Read from the SAME parts [`organizational_report_data_path`] lays out — the published
/// segment, the Region, this emulator's account, and the report's id under the extension
/// naming the encoding — so an address this service minted resolves here and nothing else
/// does. Whether a report is HELD under that id is not decided here but where the reports
/// are, so an address for a report this store has dropped is answered exactly as one naming
/// a report that never existed.
pub fn organizational_report_data_in_path(
    segments: &[String],
) -> Option<(String, String, &'static str)> {
    match segments {
        [plane, region, account, object]
            if plane == ORGANIZATIONAL_REPORT_DATA_PATH_SEGMENT
                && !region.is_empty()
                && account == ::engine::emulator_account_id() =>
        {
            let (report_id, extension) = object.rsplit_once('.')?;
            let format = organizational_report_format_of(extension)?;
            (!report_id.is_empty()).then(|| (region.clone(), report_id.to_string(), format))
        }
        _ => None,
    }
}

/// The presigned address the artifact of the report `report_id` of `region` is downloaded
/// from in `format` — what `GetAgentOrganizationalReportDataResponse$downloadUrl` reports —
/// with the instant it stops verifying, which is what `expiresAt` reports.
///
/// Query-signed by this emulator's own signer: a caller that follows it reaches the
/// emulator that answered — the route that serves it is
/// [`crate::service::organizational_report_data`] — and the address carries the instant it
/// was signed and how long it stays valid, so it expires rather than serving a report for
/// ever.
///
/// `None` when the request cannot be signed, which the answering call reports as its
/// modelled server error rather than an address that verifies nowhere.
pub fn organizational_report_data_url(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    report_id: &str,
    format: &str,
) -> Option<(String, SystemTime)> {
    let path = organizational_report_data_path(region, report_id, format)?;
    let request = ::smithy_server_runtime::SignedUrlRequest::new(
        ::smithy_server_runtime::http::Method::GET,
        ctx.identity().signing_name(),
        &path,
    );
    match ctx
        .url_signer()
        .sign(request, ORGANIZATIONAL_REPORT_DOWNLOAD_VALIDITY)
    {
        Ok(signed) => Some((signed.as_str().to_string(), signed.expires_at())),
        Err(error) => {
            ::tracing::warn!(
                error = ?error,
                "an Organizational Report's artifact URL could not be presigned",
            );
            None
        }
    }
}

/// The artifact a fetch of the address of the report `report_id` of `region` answers in
/// `format` at `now`, or `None` where this emulator holds no such report ready to download.
///
/// Read out of the one store `GetAgentOrganizationalReportData` reads, so what a client
/// downloads cannot disagree with the report that call hands out the address of: the rows
/// are the snapshot the create captured, and a report whose retention the clock has run out
/// is gone from here exactly as it is gone from that call.
pub fn organizational_report_artifact_at_address<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    report_id: &str,
    format: &str,
    now: SystemTime,
) -> Option<Vec<u8>> {
    let state = super::region_state(engine, region)?;
    let rows = {
        let mut store = state.lock();
        store.purge_expired_organizational_reports(now);
        let record = store.organizational_report(report_id)?;
        // An artifact exists once the report is "ready to download": before that the
        // pipeline has not written one, so there is nothing at this address yet.
        record.is_ready(now).then(|| record.rows.clone())?
    };
    organizational_report_artifact(&rows, format)
}

/// The bytes of the artifact `rows` are written as in `format`, or `None` when `format`
/// names no published encoding or the format's own writer refused the rows.
///
/// One set of rows and one set of columns ([`ORGANIZATIONAL_REPORT_COLUMNS`]) feed all three
/// encodings, so a report downloaded as CSV, as JSON and as Parquet carries the same values
/// in the same order.
pub fn organizational_report_artifact(
    rows: &[OrganizationalReportRow],
    format: &str,
) -> Option<Vec<u8>> {
    match format {
        ORGANIZATIONAL_REPORT_FORMAT_CSV => csv_artifact(rows),
        ORGANIZATIONAL_REPORT_FORMAT_JSON => json_artifact(rows),
        ORGANIZATIONAL_REPORT_FORMAT_PARQUET => parquet_artifact(rows),
        _ => None,
    }
}

/// The value one row carries in one column, or `None` where the row carries none — which is
/// the only place an encoding has to decide how an absent value reads.
///
/// The ONE reading of a row, so the three encodings cannot disagree about a value. An
/// instant is rendered in the calendar form the agent API reports its instants in
/// (`@timestampFormat("date-time")`), so the artifact states an instant exactly as a read of
/// the recommendation does.
fn cell(row: &OrganizationalReportRow, column: &str) -> Option<String> {
    match column {
        "recommendationArn" => Some(row.recommendation_arn.clone()),
        "profileArn" => Some(row.profile_arn.clone()),
        "accountId" => Some(row.account_id.clone()),
        "generationId" => Some(row.generation_id.clone()),
        "pillar" => Some(row.pillar.clone()),
        "type" => Some(row.recommendation_type.clone()),
        "status" => Some(row.status.clone()),
        "priority" => Some(row.priority.clone()),
        "title" => Some(row.title.clone()),
        "createdAt" => Some(date_time_text(row.created_at)),
        "lastModifiedAt" => row.last_modified_at.map(date_time_text),
        _ => None,
    }
}

/// An instant as the artifact states it: the calendar form the agent API's own
/// `@timestampFormat("date-time")` members are reported in.
fn date_time_text(instant: SystemTime) -> String {
    ::aws_smithy_types::DateTime::from(instant)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_default()
}

/// The CSV encoding: a header row naming the columns, then one record per row, written by
/// the maintained CSV writer so quoting and escaping are the format's own.
///
/// A column a row carries no value for is written as the empty field, which is how a
/// delimited format carries an absent value.
fn csv_artifact(rows: &[OrganizationalReportRow]) -> Option<Vec<u8>> {
    let mut writer = ::csv::Writer::from_writer(Vec::new());
    writer.write_record(ORGANIZATIONAL_REPORT_COLUMNS).ok()?;
    for row in rows {
        let record: Vec<String> = ORGANIZATIONAL_REPORT_COLUMNS
            .iter()
            .map(|column| cell(row, column).unwrap_or_default())
            .collect();
        writer.write_record(&record).ok()?;
    }
    writer.into_inner().ok()
}

/// The JSON encoding: one array of objects, each keyed by the column names, with an absent
/// value carried as `null` — the way an object format carries one.
fn json_artifact(rows: &[OrganizationalReportRow]) -> Option<Vec<u8>> {
    let documents: Vec<::serde_json::Value> = rows
        .iter()
        .map(|row| {
            ORGANIZATIONAL_REPORT_COLUMNS
                .iter()
                .map(|column| {
                    (
                        (*column).to_string(),
                        cell(row, column).map_or(::serde_json::Value::Null, |value| {
                            ::serde_json::Value::String(value)
                        }),
                    )
                })
                .collect::<::serde_json::Map<String, ::serde_json::Value>>()
                .into()
        })
        .collect();
    ::serde_json::to_vec(&documents).ok()
}

/// The Apache Parquet encoding: one OPTIONAL UTF-8 leaf per column and one row group
/// holding every row, Snappy-compressed.
///
/// Written by the Apache implementation of the format through its file writer, so what a
/// caller downloads is a Parquet file any Parquet reader reads. A report holding no row is
/// still a complete file: the schema is written and the file carries no row group.
fn parquet_artifact(rows: &[OrganizationalReportRow]) -> Option<Vec<u8>> {
    use ::parquet::basic::{Compression, ConvertedType, Repetition, Type as PhysicalType};
    use ::parquet::data_type::{ByteArray, ByteArrayType};
    use ::parquet::file::properties::WriterProperties;
    use ::parquet::file::writer::SerializedFileWriter;
    use ::parquet::schema::types::Type as SchemaType;

    let mut fields = Vec::with_capacity(ORGANIZATIONAL_REPORT_COLUMNS.len());
    for column in ORGANIZATIONAL_REPORT_COLUMNS {
        let field = SchemaType::primitive_type_builder(column, PhysicalType::BYTE_ARRAY)
            // Every column is optional: a row need not carry a value for every one of them.
            .with_repetition(Repetition::OPTIONAL)
            .with_converted_type(ConvertedType::UTF8)
            .build()
            .ok()?;
        fields.push(::std::sync::Arc::new(field));
    }
    let schema = SchemaType::group_type_builder(PARQUET_SCHEMA_NAME)
        .with_fields(fields)
        .build()
        .ok()?;
    let properties = WriterProperties::builder()
        .set_compression(Compression::SNAPPY)
        .build();
    let mut writer = SerializedFileWriter::new(
        Vec::new(),
        ::std::sync::Arc::new(schema),
        ::std::sync::Arc::new(properties),
    )
    .ok()?;
    if !rows.is_empty() {
        let mut group = writer.next_row_group().ok()?;
        let mut index = 0usize;
        while let Some(mut column) = group.next_column().ok()? {
            let name = ORGANIZATIONAL_REPORT_COLUMNS.get(index).copied()?;
            let values: Vec<Option<String>> = rows.iter().map(|row| cell(row, name)).collect();
            // The definition level of a value an OPTIONAL leaf carries is 1 and of one it
            // does not 0, which is how a null is written; only the values that are there are
            // handed to the writer.
            let levels: Vec<i16> = values
                .iter()
                .map(|value| i16::from(value.is_some()))
                .collect();
            let written: Vec<ByteArray> = values
                .iter()
                .flatten()
                .map(|value| ByteArray::from(value.as_bytes()))
                .collect();
            column
                .typed::<ByteArrayType>()
                .write_batch(&written, Some(&levels), None)
                .ok()?;
            column.close().ok()?;
            index += 1;
        }
        group.close().ok()?;
    }
    // `into_inner` finalises the file — it writes the footer the schema is read back from.
    let mut buffer = writer.into_inner().ok()?;
    buffer.flush().ok()?;
    Some(buffer)
}

/// The name the written Parquet schema carries. A reader reads the columns out by their own
/// names rather than by this, so it names what the file holds: one report's rows.
const PARQUET_SCHEMA_NAME: &str = "organizational_report";

#[cfg(test)]
mod tests {
    use super::*;

    /// One row to encode, at an instant the columns can be read back against.
    fn row(last_modified_at: Option<SystemTime>) -> OrganizationalReportRow {
        OrganizationalReportRow {
            recommendation_arn:
                "arn:aws:wellarchitected:us-west-2:000000000000:agent-recommendation/0140c998-d495-4e63-8b16-6aedee07c22a"
                    .to_string(),
            profile_arn: "arn:aws:wellarchitected:us-west-2:000000000000:agent-profile/abc"
                .to_string(),
            account_id: "000000000000".to_string(),
            generation_id: "7f3c2a1e-9b4d-4e6f-8a0c-2d5e7b9f1a3c".to_string(),
            pillar: "SECURITY".to_string(),
            recommendation_type: "RESOURCE".to_string(),
            status: "ACTIVE".to_string(),
            priority: "HIGH".to_string(),
            title: "A finding, with a comma".to_string(),
            created_at: SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000),
            last_modified_at,
        }
    }

    /// The address a report's artifact is served at NAMES the report and the encoding, and
    /// the route that serves it reads back exactly the Region, report and format the signer
    /// wrote; a path that is no artifact address of this service resolves to nothing.
    ///
    /// The rows differ along what the rule generalises over: the Region and the format.
    #[test]
    fn the_address_of_an_artifact_names_the_report_and_the_format() {
        let cases: &[(&str, &str, &str)] = &[
            ("the signed Region", "us-west-2", ORGANIZATIONAL_REPORT_FORMAT_CSV),
            ("another Region", "eu-west-2", ORGANIZATIONAL_REPORT_FORMAT_JSON),
            (
                "the columnar encoding",
                "us-east-1",
                ORGANIZATIONAL_REPORT_FORMAT_PARQUET,
            ),
        ];
        let report_id = "0140c998-d495-4e63-8b16-6aedee07c22a";
        for (case, region, format) in cases {
            let path = organizational_report_data_path(region, report_id, format)
                .unwrap_or_else(|| panic!("case {case:?}: a published format has an address"));
            assert!(
                path.starts_with(&format!("/{ORGANIZATIONAL_REPORT_DATA_PATH_SEGMENT}/")),
                "case {case:?}: expected an address of this plane, got {path:?}"
            );
            let segments: Vec<String> = path
                .trim_start_matches('/')
                .split('/')
                .map(str::to_string)
                .collect();
            let resolved = organizational_report_data_in_path(&segments);
            assert_eq!(
                resolved,
                Some(((*region).to_string(), report_id.to_string(), *format)),
                "case {case:?}: expected the signer's own Region, report and format, got \
                 {resolved:?}"
            );
        }
        let not_an_artifact: Vec<Vec<String>> = vec![
            Vec::new(),
            // An encoding this service publishes no artifact in.
            vec![
                ORGANIZATIONAL_REPORT_DATA_PATH_SEGMENT,
                "us-west-2",
                ::engine::emulator_account_id(),
                "0140c998-d495-4e63-8b16-6aedee07c22a.xlsx",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            // Another account's object.
            vec![
                ORGANIZATIONAL_REPORT_DATA_PATH_SEGMENT,
                "us-west-2",
                "123456789012",
                "0140c998-d495-4e63-8b16-6aedee07c22a.csv",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            // Another plane of this emulator.
            vec![
                "lens-review-report",
                "us-west-2",
                ::engine::emulator_account_id(),
                "0140c998-d495-4e63-8b16-6aedee07c22a.csv",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
        ];
        for segments in not_an_artifact {
            let resolved = organizational_report_data_in_path(&segments);
            assert!(
                resolved.is_none(),
                "case {segments:?}: expected no artifact, got {resolved:?}"
            );
        }
    }

    /// Every encoding is written by its own format's writer over the SAME rows and columns:
    /// the CSV header and record name every column, the JSON array carries one object per
    /// row keyed by those columns, and the Parquet file is read back by a Parquet reader
    /// with the same column names. A value a row does not carry reads as that format's own
    /// absent value.
    #[test]
    fn the_three_encodings_carry_the_same_rows_and_columns() {
        let moved = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_500);
        let cases: &[(&str, Vec<OrganizationalReportRow>)] = &[
            ("a report with no row", Vec::new()),
            ("one row nothing has moved", vec![row(None)]),
            ("two rows, one of them moved", vec![row(None), row(Some(moved))]),
        ];
        for (case, rows) in cases {
            let csv = csv_artifact(rows)
                .unwrap_or_else(|| panic!("case {case:?}: the CSV encoding is written"));
            let text = String::from_utf8(csv)
                .unwrap_or_else(|_| panic!("case {case:?}: the CSV encoding is text"));
            let mut lines = text.lines();
            assert_eq!(
                lines.next().unwrap_or_default(),
                ORGANIZATIONAL_REPORT_COLUMNS.join(","),
                "case {case:?}: expected the header to name every column, got {text:?}"
            );
            assert_eq!(
                lines.count(),
                rows.len(),
                "case {case:?}: expected one record per row, got {text:?}"
            );

            let json = json_artifact(rows)
                .unwrap_or_else(|| panic!("case {case:?}: the JSON encoding is written"));
            let documents: Vec<::serde_json::Value> = ::serde_json::from_slice(&json)
                .unwrap_or_else(|_| panic!("case {case:?}: the JSON encoding parses"));
            assert_eq!(
                documents.len(),
                rows.len(),
                "case {case:?}: expected one object per row, got {documents:?}"
            );
            for (document, row) in documents.iter().zip(rows) {
                for column in ORGANIZATIONAL_REPORT_COLUMNS {
                    let reported = document.get(*column);
                    let expected = cell(row, column)
                        .map_or(::serde_json::Value::Null, ::serde_json::Value::String);
                    assert_eq!(
                        reported,
                        Some(&expected),
                        "case {case:?}: column {column:?} reports the row's own value, got \
                         {reported:?}"
                    );
                }
            }

            let parquet = parquet_artifact(rows)
                .unwrap_or_else(|| panic!("case {case:?}: the Parquet encoding is written"));
            let reader = ::parquet::file::reader::SerializedFileReader::new(
                ::bytes::Bytes::from(parquet),
            )
            .unwrap_or_else(|error| {
                panic!("case {case:?}: a Parquet reader reads the artifact, got {error}")
            });
            let metadata = ::parquet::file::reader::FileReader::metadata(&reader);
            let written: Vec<String> = metadata
                .file_metadata()
                .schema_descr()
                .columns()
                .iter()
                .map(|column| column.name().to_string())
                .collect();
            assert_eq!(
                written,
                ORGANIZATIONAL_REPORT_COLUMNS
                    .iter()
                    .map(|column| (*column).to_string())
                    .collect::<Vec<String>>(),
                "case {case:?}: expected the artifact's own columns, got {written:?}"
            );
            let rows_written: i64 = metadata
                .row_groups()
                .iter()
                .map(::parquet::file::metadata::RowGroupMetaData::num_rows)
                .sum();
            assert_eq!(
                rows_written,
                i64::try_from(rows.len()).unwrap_or_default(),
                "case {case:?}: expected one Parquet row per row, got {rows_written}"
            );
        }
    }
}
