// SPDX-License-Identifier: CC0-1.0

//! What a read set import job reports for the FILES of each source it was given.
//!
//! The import reads its sources out of the object store that holds them, so this suite mounts
//! Amazon S3 beside this service on ONE engine and stages each file through Amazon S3's own
//! `PutObject` — the harness `read_set_imports` owns; only the rows live here.
//!
//! The rule under test: a source's reported `sourceFiles` states BOTH file slots the job
//! holds for that source — the second mate's location for a source that named one, and the
//! empty value for a source imported from a single file. The slot is on the wire either way,
//! so a client reading it to decide whether an import was paired-end gets the service's own
//! answer rather than nothing, and absent cannot be confused with empty.
//!
//! The rows differ along what the rule generalises over: how many files the source named
//! (one, two), the modelled `FileType` it declared, and whether the import of it succeeded —
//! a source whose file the object store holds nothing for is reported with its slots too.

use serde_json::{json, Value};

use crate::private_workflow_runs::assert_members;
use crate::read_set_imports::{
    create_store, emulator_with_bucket, settled_job, stage, start_import, BUCKET, ROLE_ARN,
};

/// One source of the table: the files it names, and what the job must report for them.
struct Row {
    /// How the row is named in a failure, and the ids the source carries.
    case: &'static str,
    /// The object key the source's first file names.
    key: &'static str,
    /// The content staged at that key, or `None` to stage nothing — the store then holds no
    /// object there and the source fails.
    content: Option<&'static str>,
    /// The second mate's key and content, for a paired-end row.
    mate: Option<(&'static str, &'static str)>,
    /// The modelled `FileType` the source declares.
    /// Source: `smithy_query(query="shape",shape="FileType")` -> FASTQ | BAM | CRAM | UBAM.
    file_type: &'static str,
}

impl Row {
    /// The `s3://` URI of the first file.
    fn source1(&self) -> String {
        format!("s3://{BUCKET}/{}", self.key)
    }

    /// The `s3://` URI of the second mate, for a row that names one.
    fn source2(&self) -> Option<String> {
        self.mate.map(|(key, _)| format!("s3://{BUCKET}/{key}"))
    }

    /// The source entry of the start request: the second slot is named only when the row has
    /// a mate, which is what a client really sends for a single-file import.
    fn request(&self) -> Value {
        let mut files = json!({ "source1": self.source1() });
        if let Some(source2) = self.source2() {
            files["source2"] = json!(source2);
        }
        json!({
            "sourceFiles": files,
            "sourceFileType": self.file_type,
            "subjectId": format!("subject-{}", self.case),
            "sampleId": format!("sample-{}", self.case),
        })
    }

    /// The `sourceFiles` the job must report: both slots, the second empty for a row that
    /// named one file.
    fn expected_files(&self) -> Value {
        json!({
            "source1": self.source1(),
            "source2": self.source2().unwrap_or_default(),
        })
    }
}

/// The table: one source per row, every one of them imported by ONE job.
const ROWS: &[Row] = &[
    Row {
        case: "one fastq file",
        key: "slots/single.fastq",
        content: Some("@r1\nAC\n+\n!!\n"),
        mate: None,
        file_type: "FASTQ",
    },
    Row {
        case: "a paired-end fastq",
        key: "slots/paired_1.fastq",
        content: Some("@r1/1\nAC\n+\n!!\n"),
        mate: Some(("slots/paired_2.fastq", "@r1/2\nGT\n+\n!!\n")),
        file_type: "FASTQ",
    },
    Row {
        case: "one bam file",
        key: "slots/single.bam",
        content: Some("BAM\u{1}aligned"),
        mate: None,
        file_type: "BAM",
    },
    Row {
        case: "a file the store holds nothing for",
        key: "slots/absent.fastq",
        content: None,
        mate: None,
        file_type: "FASTQ",
    },
];

/// RULE: every reported source states both of its file slots, the second one empty for a
/// source imported from a single file.
#[tokio::test]
async fn every_reported_import_source_states_both_of_its_file_slots() {
    let emulator = emulator_with_bucket().await;
    let store = create_store(&emulator, "the import source file slots").await;
    for row in ROWS {
        if let Some(content) = row.content {
            stage(&emulator, row.key, content.as_bytes()).await;
        }
        if let Some((key, content)) = row.mate {
            stage(&emulator, key, content.as_bytes()).await;
        }
    }

    // The table spans both slot counts, so neither answer is asserted alone.
    assert!(
        ROWS.iter().any(|row| row.mate.is_some()) && ROWS.iter().any(|row| row.mate.is_none()),
        "the table must span a paired-end source and a single-file one"
    );

    let request = json!({
        "roleArn": ROLE_ARN,
        "clientToken": "import-source-file-slots",
        "sources": ROWS.iter().map(Row::request).collect::<Vec<_>>(),
    });
    let (status, started) = start_import(&emulator, &store, &request).await;
    assert_eq!(
        status, 200,
        "expected 200 from StartReadSetImportJob, got {started:?}"
    );
    let job_id = started
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the start reported no job id, got {started:?}"))
        .to_string();

    let settled = settled_job(&emulator, &store, &job_id, "the file slots").await;
    let reported = settled
        .get("sources")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("the job reported no sources, got {settled:?}"))
        .clone();
    assert_eq!(
        reported.len(),
        ROWS.len(),
        "expected one reported source per row, got {reported:?}"
    );

    for (row, entry) in ROWS.iter().zip(reported.iter()) {
        assert_members(
            row.case,
            "GetReadSetImportJob",
            &json!({ "sourceFiles": row.expected_files() }),
            entry,
        );
        // The slot is a MEMBER of the body, not a value read back as absent: assert its
        // presence as well as its value, since that is the whole difference the rule is about.
        let slot = entry.pointer("/sourceFiles/source2");
        assert!(
            slot.is_some_and(Value::is_string),
            "case {:?}: expected sourceFiles.source2 on the wire, got {slot:?} in {entry:?}",
            row.case
        );
    }
}
