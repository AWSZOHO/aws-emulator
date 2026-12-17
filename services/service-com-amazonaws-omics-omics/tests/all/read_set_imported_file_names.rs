// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the NAME an imported read set file is addressed by inside the
//! sequence store that holds it.
//!
//! Every case drives the real wire path — the production router, restJson1 serialization and
//! the handlers — and stages each source object through Amazon S3's own `PutObject`, so what
//! is asserted is what a signed SDK request observes of a read set imported from objects a
//! client really staged.
//!
//! The rule under test: a read set file is addressed by the name of the FILE it holds, so
//! the last segment of the `s3Access.s3Uri` `GetReadSetMetadata` reports for a file an
//! import read out of Amazon S3 is the base name of that object — whatever the read set is
//! called, and whichever `ReadSetPartSource` the file is — which is the only link from the
//! stored object back to the source file the import read.
//!
//! The rows differ along what the rule generalises over: how deep the staged key is, how the
//! object's base name relates to the read set's name and to the format (a different
//! extension, several extensions, no extension, an upper-case one), the source format,
//! whether the read set carries a name at all, whether the source is paired-end with
//! differently named mates, and whether the staged bytes are a gzip stream.

use serde_json::{json, Value};

use crate::read_set_imports::{
    create_store, emulator_with_bucket, settled_job, stage, start_import, BUCKET, ROLE_ARN,
};
use crate::run_output_objects::Emulator;

/// Every `ReadSetFiles` member an imported read set can report a SOURCE file under.
/// Source: `smithy_query(query="shape",shape="ReadSetFiles")` -> source1, source2, index.
/// `index` is left out deliberately: this emulator builds no index file for a read set, so
/// no member of it is ever reported and there is no imported object to name it after.
const SOURCE_MEMBERS: &[&str] = &["source1", "source2"];

/// One row: a source to import, and the base name each of its files must be addressed by.
struct NameCase {
    /// How the row is reported in a failure, and what its ids are derived from.
    case: &'static str,
    /// The read set name the source names, or `None` for a source that names none (the
    /// member is optional, so an imported read set can carry no name at all).
    name: Option<&'static str>,
    /// The modelled `FileType` the source declares.
    /// Source: `smithy_query(query="shape",shape="FileType")` -> FASTQ | BAM | CRAM | UBAM.
    file_type: &'static str,
    /// Whether the staged objects are the content inside a gzip frame.
    gzip: bool,
    /// The object key `sourceFiles.source1` names, and the base name the file it forms must
    /// be addressed by.
    source1: (&'static str, &'static str),
    /// The same for the second mate, for a paired-end row.
    source2: Option<(&'static str, &'static str)>,
}

/// The table: one row per way a staged object's name can relate to the read set and the
/// format it is imported as.
fn name_cases() -> Vec<NameCase> {
    vec![
        NameCase {
            case: "a gzip FASTQ under a prefix, named nothing like its read set",
            name: Some("sim2real-probe-omics-fc9"),
            file_type: "FASTQ",
            gzip: true,
            source1: ("runs/2026/flowcell9.fastq.gz", "flowcell9.fastq.gz"),
            source2: None,
        },
        NameCase {
            case: "a paired-end source whose mates carry their own names",
            name: Some("paired-reads"),
            file_type: "FASTQ",
            gzip: false,
            source1: ("lane3/sample_R1.fastq", "sample_R1.fastq"),
            source2: Some(("lane3/sample_R2.fastq", "sample_R2.fastq")),
        },
        NameCase {
            case: "an object at the bucket root whose name carries no extension",
            name: Some("extensionless"),
            file_type: "FASTQ",
            gzip: false,
            source1: ("flowcell9", "flowcell9"),
            source2: None,
        },
        NameCase {
            case: "an object whose extension is not the format's own spelling",
            name: Some("upper-case-extension"),
            file_type: "FASTQ",
            gzip: false,
            source1: ("staged/run7.FASTQ", "run7.FASTQ"),
            source2: None,
        },
        NameCase {
            case: "an aligned source, under the object's own name",
            name: Some("aligned-reads"),
            file_type: "BAM",
            gzip: false,
            source1: ("alignments/run7.bam", "run7.bam"),
            source2: None,
        },
        NameCase {
            case: "a source naming no read set name, still addressed by its object's name",
            name: None,
            file_type: "UBAM",
            gzip: false,
            source1: ("unaligned/cohort-a.ubam", "cohort-a.ubam"),
            source2: None,
        },
    ]
}

impl NameCase {
    /// Every object this row stages: the key, and the bytes to put there.
    fn staged(&self) -> Vec<(&'static str, Vec<u8>)> {
        let content = format!("@read-{}\nACGTACGT\n+\n!!!!!!!!\n", self.case);
        let bytes = if self.gzip {
            gzipped(content.as_bytes())
        } else {
            content.into_bytes()
        };
        let mut staged = vec![(self.source1.0, bytes.clone())];
        if let Some((key, _)) = self.source2 {
            staged.push((key, bytes));
        }
        staged
    }

    /// The `sources` entry of the `StartReadSetImportJob` body.
    fn request(&self, bucket: &str) -> Value {
        let mut source_files = json!({ "source1": format!("s3://{bucket}/{}", self.source1.0) });
        if let Some((key, _)) = self.source2 {
            source_files["source2"] = json!(format!("s3://{bucket}/{key}"));
        }
        let mut source = json!({
            "sourceFiles": source_files,
            "sourceFileType": self.file_type,
            "subjectId": format!("subject-{}", self.case),
            "sampleId": format!("sample-{}", self.case),
        });
        if let Some(name) = self.name {
            source["name"] = json!(name);
        }
        source
    }

    /// The base name each reported file must be addressed by, by `ReadSetFiles` member.
    fn expected_names(&self) -> Vec<(&'static str, &'static str)> {
        let mut expected = vec![("source1", self.source1.1)];
        if let Some((_, name)) = self.source2 {
            expected.push(("source2", name));
        }
        expected
    }
}

/// `content` inside a gzip frame, the way a FASTQ is staged compressed.
fn gzipped(content: &[u8]) -> Vec<u8> {
    use std::io::Write as _;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder
        .write_all(content)
        .expect("the encoder takes the bytes");
    encoder.finish().expect("the frame closes")
}

/// `GET /sequencestore/{store}/readset/{id}/metadata` — `GetReadSetMetadata`.
async fn read_set_metadata(emulator: &Emulator, store: &str, id: &str) -> (u16, Value) {
    emulator
        .call(
            "GET",
            &format!("/sequencestore/{store}/readset/{id}/metadata"),
            None,
        )
        .await
}

/// The `s3Access.s3Uri` the read set reports for one `ReadSetFiles` member.
fn reported_uri(case: &str, metadata: &Value, member: &str) -> String {
    metadata
        .get("files")
        .and_then(|files| files.get(member))
        .and_then(|file| file.get("s3Access"))
        .and_then(|access| access.get("s3Uri"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected an s3Access.s3Uri for {member}, got {metadata:?}")
        })
        .to_string()
}

/// An imported read set's files are addressed by the names of the objects the import read
/// them from: the last segment of each file's `s3Uri` is that object's base name, under the
/// store's and the read set's own prefix, and a file the read set does not hold is reported
/// under no member at all.
#[tokio::test]
async fn an_imported_read_set_file_is_addressed_by_the_name_of_the_object_it_was_read_from() {
    let emulator = emulator_with_bucket().await;
    let bucket = BUCKET;
    let store = create_store(&emulator, "the imported file names").await;

    for row in name_cases() {
        let case = row.case;
        for (key, content) in row.staged() {
            stage(&emulator, key, &content).await;
        }
        let (status, started) = start_import(
            &emulator,
            &store,
            &json!({
                "roleArn": ROLE_ARN,
                "clientToken": format!("names-{case}"),
                "sources": [row.request(bucket)],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from StartReadSetImportJob, got {started:?}"
        );
        let job_id = started
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the start reported no id, got {started:?}"))
            .to_string();

        let settled = settled_job(&emulator, &store, &job_id, case).await;
        let read_set_id = settled
            .get("sources")
            .and_then(Value::as_array)
            .and_then(|sources| sources.first())
            .and_then(|source| source.get("readSetId"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!("case {case:?}: the source reported no read set it became, got {settled:?}")
            })
            .to_string();

        let (status, metadata) = read_set_metadata(&emulator, &store, &read_set_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetReadSetMetadata, got {metadata:?}"
        );

        let expected_names = row.expected_names();
        for (member, name) in &expected_names {
            let s3_uri = reported_uri(case, &metadata, member);
            let expected_suffix = format!("/sequenceStore/{store}/readSet/{read_set_id}/{name}");
            assert!(
                s3_uri.starts_with("s3://") && s3_uri.ends_with(&expected_suffix),
                "case {case:?}: expected the {member} file at an s3:// URI ending in \
                 {expected_suffix:?}, got {s3_uri:?}"
            );
            // The imported object's own name, and nothing derived from the read set's.
            let reported_name = s3_uri.rsplit('/').next().unwrap_or_default();
            assert_eq!(
                reported_name, *name,
                "case {case:?}: expected the {member} file to be named after the object it \
                 was imported from, got {reported_name:?}"
            );
        }
        for member in SOURCE_MEMBERS {
            if expected_names.iter().any(|(named, _)| named == member) {
                continue;
            }
            assert!(
                metadata
                    .get("files")
                    .and_then(|files| files.get(member))
                    .is_none(),
                "case {case:?}: expected no {member} file, got {metadata:?}"
            );
        }
    }
}
