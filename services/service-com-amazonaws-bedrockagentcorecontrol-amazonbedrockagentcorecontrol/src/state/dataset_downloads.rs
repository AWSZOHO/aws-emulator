// SPDX-License-Identifier: CC0-1.0

//! WHERE the consolidated file of one dataset VERSION is downloaded from: the
//! address a dataset read announces for it, the file that address serves, and
//! the reading of that address back.
//!
//! `GetDataset` reports "presigned Amazon S3 URL to download the consolidated
//! dataset file for the resolved version. Expires after 5 minutes" beside the
//! instant it stops working (`smithy_query doc shape=GetDatasetResponse
//! member=downloadUrl,downloadUrlExpiresAt`), so the URL is an address the
//! CALLER follows. AWS serves it from Amazon S3, a host this emulator neither
//! owns nor answers on, so the announced address is this emulator's OWN,
//! query-presigned through the framework's signer
//! ([`dataset_download`]) and served by `crate::service::dataset_download` from
//! the examples the resolved version holds. A caller that follows the URL
//! therefore reads the very examples the dataset reports, and a caller that
//! holds no signature of this emulator's reads nothing: the front door verifies
//! the signature in the URL's query, its expiry and the path it was minted for
//! before anything is served.
//!
//! The FILE is the examples themselves, one JSON document per line — the shape
//! an ingestion of a dataset file reads (`crate::state::ingest_dataset_source`),
//! so a file downloaded from one dataset is a file another dataset can be
//! created from. Nothing is stored for it: the consolidation is computed from
//! the examples the version holds at the instant it is read, so a download
//! cannot disagree with what `ListDatasetExamples` reports.

use std::time::{Duration, SystemTime};

use ::aws_smithy_types::Document;
use ::serde_json::Value;

use super::datasets::{DatasetExampleRecord, MAX_EXAMPLE_DEPTH};

/// How long an announced download URL stays valid: the model documents the
/// URL as one that "expires after 5 minutes" (`smithy_query doc
/// shape=GetDatasetResponse member=downloadUrl`), so the signature's own
/// lifetime and the `downloadUrlExpiresAt` a read reports are that span.
pub const DATASET_DOWNLOAD_URL_EXPIRY: Duration = Duration::from_secs(5 * 60);

/// The segment that names this service's DATASET DOWNLOAD plane, behind the
/// reserved namespace segment every plane this emulator serves at its own front
/// door is addressed under
/// (`service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE`):
/// `/_aws/bedrock-agentcore-dataset-download/{datasetId}/{datasetVersion}`.
///
/// Shared by the URL a read announces and by the route that answers there, so
/// the address this service publishes is the address it serves.
pub const DATASET_DOWNLOAD_PLANE_SEGMENT: &str = "bedrock-agentcore-dataset-download";

/// The media type the consolidated file is served as: JSON documents one per
/// line, which is the form a dataset file carries.
pub const DATASET_DOWNLOAD_MEDIA_TYPE: &str = "application/x-ndjson";

/// The request path the consolidated file of `dataset_version` of `dataset_id`
/// is served at.
///
/// A `DatasetId` is `^[a-zA-Z0-9_-]{1,110}$` and a `DatasetVersion` is
/// `^(DRAFT|[0-9]+)$` (`smithy_query shape=DatasetId,DatasetVersion`), so every
/// character either can carry is already a path character and neither needs
/// escaping.
pub fn dataset_download_path(dataset_id: &str, dataset_version: &str) -> String {
    format!(
        "/{}/{DATASET_DOWNLOAD_PLANE_SEGMENT}/{dataset_id}/{dataset_version}",
        ::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE
    )
}

/// The dataset and the version a request `uri` addresses the consolidated file
/// of, for a path of the form [`dataset_download_path`] mints, and `None` for
/// every other path.
///
/// The inverse of the minting above, read through the shared addressing module,
/// so a URL this service published resolves back to the version behind it.
/// Nothing below the version's own segment is this route: a version's file is
/// one object, not a path space.
pub fn dataset_download_route(uri: &str) -> Option<(&str, &str)> {
    use ::service_common::data_plane_addressing::{first_segment, EMULATOR_PATH_NAMESPACE};

    let (namespace, rest) = first_segment(::service_common::uri_path(uri))?;
    if namespace != EMULATOR_PATH_NAMESPACE {
        return None;
    }
    let (plane, rest) = first_segment(rest)?;
    if plane != DATASET_DOWNLOAD_PLANE_SEGMENT {
        return None;
    }
    let (dataset_id, rest) = first_segment(rest)?;
    let (dataset_version, below) = first_segment(rest)?;
    (!dataset_id.is_empty() && !dataset_version.is_empty() && below == "/")
        .then_some((dataset_id, dataset_version))
}

/// One announced download: the URL a read reports and the instant it stops
/// working, which is what `downloadUrlExpiresAt` reports.
#[derive(Debug, Clone)]
pub struct DatasetDownload {
    /// The presigned URL itself.
    pub url: String,
    /// When the signature in it stops verifying — the signer's own answer, so
    /// the instant reported is the instant the URL really expires rather than a
    /// second one computed beside it.
    pub expires_at: SystemTime,
}

/// The download a read of `dataset_version` of `dataset_id` announces: the
/// plane's path for that version, query-presigned against the endpoint THIS
/// emulator is reached on, valid for [`DATASET_DOWNLOAD_URL_EXPIRY`].
///
/// `None` only when the request cannot be signed at all, which nothing about a
/// stored identifier makes true; a read then reports no URL rather than an
/// address that would verify for nobody.
pub fn dataset_download(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    dataset_id: &str,
    dataset_version: &str,
) -> Option<DatasetDownload> {
    let path = dataset_download_path(dataset_id, dataset_version);
    let request = ::smithy_server_runtime::SignedUrlRequest::new(
        ::smithy_server_runtime::http::Method::GET,
        ctx.identity().signing_name(),
        &path,
    );
    let signed = ctx
        .url_signer()
        .sign(request, DATASET_DOWNLOAD_URL_EXPIRY)
        .ok()?;
    Some(DatasetDownload {
        url: signed.as_str().to_string(),
        expires_at: signed.expires_at(),
    })
}

/// The consolidated file of one version: each example it holds as a JSON
/// document on a line of its own, in the order the version holds them.
///
/// The same layout a dataset FILE carries, so what a download yields is what an
/// ingestion reads back ([`super::datasets::ingest_dataset_source`]): the
/// example's own content, which is where an example's source identity lives, and
/// nothing wrapped around it.
pub fn consolidated_dataset_file(examples: &[DatasetExampleRecord]) -> String {
    examples
        .iter()
        .map(|example| format!("{}\n", example_line(&example.content)))
        .collect()
}

/// One example as the line it occupies in the consolidated file: the document
/// written compactly, so a line holds exactly one example.
fn example_line(content: &Document) -> String {
    example_json(content, 1).to_string()
}

/// One example document as the JSON value it writes out as.
///
/// `depth` is how deep this node sits, so the walk is bounded by the same
/// ceiling an ingested example is bounded by ([`MAX_EXAMPLE_DEPTH`]): a document
/// nested deeper than that is written as `null` at that point rather than
/// driving this walk as deep as the value goes.
fn example_json(content: &Document, depth: usize) -> Value {
    if depth > MAX_EXAMPLE_DEPTH {
        return Value::Null;
    }
    match content {
        Document::Null => Value::Null,
        Document::Bool(flag) => Value::Bool(*flag),
        Document::Number(number) => document_number(number),
        Document::String(text) => Value::String(text.clone()),
        Document::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| example_json(item, depth + 1))
                .collect(),
        ),
        // Written in SORTED member order. `Document::Object` is a hash map,
        // whose iteration order differs between two values holding the same
        // members, and the JSON map this is written into keeps INSERTION order
        // whenever anything in the workspace resolves `serde_json`'s additive
        // `preserve_order` feature — so without the sort two downloads of one
        // unchanged version could differ byte for byte.
        Document::Object(members) => {
            let mut sorted: Vec<(&String, &Document)> = members.iter().collect();
            sorted.sort_by_key(|(name, _)| *name);
            Value::Object(
                sorted
                    .into_iter()
                    .map(|(name, member)| (name.clone(), example_json(member, depth + 1)))
                    .collect(),
            )
        }
    }
}

/// One document number as the JSON number that holds it, keeping an integer an
/// integer: a value no JSON number can hold (an infinity, a NaN) is written as
/// `null`, which is the only JSON spelling for it.
fn document_number(number: &::aws_smithy_types::Number) -> Value {
    use ::aws_smithy_types::Number;

    match number {
        Number::PosInt(value) => Value::from(*value),
        Number::NegInt(value) => Value::from(*value),
        Number::Float(value) => {
            ::serde_json::Number::from_f64(*value).map_or(Value::Null, Value::Number)
        }
    }
}

#[cfg(test)]
mod tests {
    //! What the address and the file have to be true of, read off the minting
    //! itself rather than off a request.

    use super::*;

    /// Every address the plane mints resolves back to the dataset and the
    /// version it was minted for, whichever spelling the version takes.
    #[test]
    fn a_minted_address_resolves_back_to_its_version() {
        let rows = [
            ("d-0123456789", "DRAFT"),
            ("d-0123456789", "1"),
            ("A_dataset-id_0", "42"),
            ("d", "0"),
        ];
        for (dataset_id, dataset_version) in rows {
            let path = dataset_download_path(dataset_id, dataset_version);
            assert_eq!(
                dataset_download_route(&path),
                Some((dataset_id, dataset_version)),
                "case {dataset_id}/{dataset_version}: expected the address to resolve back, \
                 got {:?}",
                dataset_download_route(&path)
            );
            // The same address with a query string, which is how a presigned URL
            // carries its credential, names the same object.
            let presigned = format!("https://localhost:9297{path}?X-Amz-Signature=abc");
            assert_eq!(
                dataset_download_route(&presigned),
                Some((dataset_id, dataset_version)),
                "case {dataset_id}/{dataset_version}: expected a presigned address to resolve \
                 back, got {:?}",
                dataset_download_route(&presigned)
            );
        }
    }

    /// No other path of this endpoint is read as a download address — a
    /// modelled dataset route least of all.
    #[test]
    fn nothing_else_is_read_as_a_download_address() {
        let rows = [
            "/datasets/d-1",
            "/datasets/d-1/versions",
            "/_aws/bedrock-agentcore-consent-portal/p-1",
            "/_aws/bedrock-agentcore-dataset-download",
            "/_aws/bedrock-agentcore-dataset-download/d-1",
            "/_aws/bedrock-agentcore-dataset-download/d-1/DRAFT/extra",
        ];
        for path in rows {
            assert_eq!(
                dataset_download_route(path),
                None,
                "case {path}: must address no download, got {:?}",
                dataset_download_route(path)
            );
        }
    }

    /// An example occupies ONE line of the file, whatever JSON it is: the
    /// document written compactly, with its members in a fixed order, so the
    /// line count of a file is the example count of the version it holds.
    ///
    /// The rows span the document forms an example can take — the object every
    /// schema of this service defines, a bare value, a nested array, each number
    /// form, and a string carrying the characters that would otherwise break a
    /// line.
    #[test]
    fn every_example_is_written_as_one_line_of_json() {
        let rows: [(&str, Document, &str); 6] = [
            (
                "a scenario object",
                Document::Object(
                    [
                        (
                            "scenarioId".to_string(),
                            Document::String("s-1".to_string()),
                        ),
                        (
                            "turns".to_string(),
                            Document::Array(vec![Document::Number(
                                ::aws_smithy_types::Number::PosInt(1),
                            )]),
                        ),
                    ]
                    .into_iter()
                    .collect(),
                ),
                "{\"scenarioId\":\"s-1\",\"turns\":[1]}",
            ),
            (
                "a bare string",
                Document::String("plain".to_string()),
                "\"plain\"",
            ),
            (
                "a string holding a newline",
                Document::String("one\ntwo".to_string()),
                "\"one\\ntwo\"",
            ),
            (
                "a negative number",
                Document::Number(::aws_smithy_types::Number::NegInt(-7)),
                "-7",
            ),
            (
                "a fractional number",
                Document::Number(::aws_smithy_types::Number::Float(1.5)),
                "1.5",
            ),
            (
                "a nested array",
                Document::Array(vec![
                    Document::Array(vec![Document::Bool(true), Document::Null]),
                ]),
                "[[true,null]]",
            ),
        ];
        for (case, content, expected) in rows {
            let line = example_line(&content);
            assert_eq!(
                line, expected,
                "case {case:?}: expected {expected}, got {line}"
            );
            assert_eq!(
                line.lines().count(),
                1,
                "case {case:?}: expected one line, got {line:?}"
            );
        }
    }
}
