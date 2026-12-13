// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHEN an omics import job reports its outcome.
//!
//! Both import families of this service — `StartReferenceImportJob` and
//! `StartReadSetImportJob` — read every source the request named while the start request is
//! being served, so by the time that call answers the import has already done everything it
//! will ever do.
//!
//! The rule under test: an import job whose work finished while its start was served
//! reports its TERMINAL status on the FIRST read after that start — no wait and no second
//! look — with `completionTime` set, each source reporting its own outcome, and the id of
//! the resource a source that imported became, which that resource's own reader serves.
//! The transient status the model declares is what the start call itself answers with, and
//! that is unchanged: nothing is reported as outstanding once nothing is outstanding, so a
//! client polling for the terminal status (which is what both operations document) is never
//! waiting on work that is over.
//!
//! Every case drives the real wire path: this service and Amazon S3 mounted on ONE engine,
//! exactly as the assembled router mounts them, with each source staged through Amazon S3's
//! own `PutObject`.
//!
//! The rows differ along what the rule generalises over: which import family the job
//! belongs to, how many sources one job names, the class of outcome each source reaches
//! (imported, a file the object store does not hold, bytes that are not the format), and
//! therefore which of the modelled terminal statuses the job settles in.

use serde_json::{json, Value};
use service_com_amazonaws_omics_omics::state::{
    IMPORT_JOB_COMPLETED_MESSAGE, IMPORT_SOURCE_COMPLETED_MESSAGE, SOURCE_FILE_ABSENT_MESSAGE,
    SOURCE_FILE_NOT_FASTA_MESSAGE,
};

use crate::private_workflow_runs::{assert_members, assert_timestamp};
use crate::reference_imports::{
    create_store, emulator_with_bucket, get_import_job, stage, start_import, BUCKET, ROLE_ARN,
    TERMINAL_JOB_STATUSES,
};
use crate::run_output_objects::Emulator;

/// The modelled non-terminal `ReferenceImportJobStatus` / `ReadSetImportJobStatus` a start
/// answers with, which stays the status of a job while its own start request is in flight.
/// Source: `smithy_query(query="shape",shape="ReferenceImportJobStatus")` -> SUBMITTED |
/// IN_PROGRESS | CANCELLING | CANCELLED | FAILED | COMPLETED | COMPLETED_WITH_FAILURES.
const STARTED_STATUS: &str = "SUBMITTED";

/// The `ReferenceImportJobItemStatus` / `ReadSetImportJobItemStatus` a source that imported
/// and one that could not reach.
/// Source: `smithy_query(query="shape",shape="ReferenceImportJobItemStatus")` ->
/// NOT_STARTED | IN_PROGRESS | FINISHED | FAILED.
const SOURCE_FINISHED: &str = "FINISHED";
const SOURCE_FAILED: &str = "FAILED";

/// A staged FASTA holding one record: the file a reference source that imports names.
const ONE_RECORD_FASTA: &str = ">chr1\nACGT\n";

/// Another, so one job can name two sources that both import.
const OTHER_RECORD_FASTA: &str = ">chr2 second\nTTTTTTTT\n";

/// Bytes that are no FASTA at all, so a source can fail on the CONTENT rather than on a
/// file the object store does not hold.
const NOT_A_FASTA: &str = "sample,coverage\nNA12878,30\n";

/// A staged FASTQ: the file a read-set source that imports names.
const ONE_RECORD_FASTQ: &str = "@r1\nACGT\n+\nIIII\n";

/// The keys this suite stages its files under, and two no object is ever staged at.
const FASTA_KEY: &str = "settle/first.fasta";
const OTHER_FASTA_KEY: &str = "settle/second.fasta";
const PLAIN_KEY: &str = "settle/not-a-fasta.csv";
const FASTQ_KEY: &str = "settle/reads.fastq";
const ABSENT_FASTA_KEY: &str = "settle/absent.fasta";
const ABSENT_FASTQ_KEY: &str = "settle/absent.fastq";

/// What one source of a row must report once the job it belongs to is read.
struct ExpectedSource {
    /// The object key the source's file lives under, staged or not.
    key: &'static str,
    /// The item status this source must carry.
    status: &'static str,
    /// The fixed wording this source's outcome is reported with.
    message: &'static str,
    /// Whether this source produced a resource of the store, which the job must name and
    /// that resource's own reader must serve.
    imported: bool,
}

/// One row: the sources a job names and what the FIRST read after its start must report.
struct Row {
    case: &'static str,
    sources: Vec<ExpectedSource>,
    /// The modelled terminal job status the sources establish.
    status: &'static str,
    /// The job-level status message, for a job every source of which imported.
    message: Option<&'static str>,
}

/// The rows the rule is asserted over for reference imports: one per class of outcome a
/// source can reach, and per count of sources one job can name, so each terminal status of
/// the modelled enum this emulator can reach is covered.
fn reference_rows() -> Vec<Row> {
    vec![
        Row {
            case: "one source that imports",
            sources: vec![ExpectedSource {
                key: FASTA_KEY,
                status: SOURCE_FINISHED,
                message: IMPORT_SOURCE_COMPLETED_MESSAGE,
                imported: true,
            }],
            status: "COMPLETED",
            message: Some(IMPORT_JOB_COMPLETED_MESSAGE),
        },
        Row {
            case: "two sources that both import",
            sources: vec![
                ExpectedSource {
                    key: FASTA_KEY,
                    status: SOURCE_FINISHED,
                    message: IMPORT_SOURCE_COMPLETED_MESSAGE,
                    imported: true,
                },
                ExpectedSource {
                    key: OTHER_FASTA_KEY,
                    status: SOURCE_FINISHED,
                    message: IMPORT_SOURCE_COMPLETED_MESSAGE,
                    imported: true,
                },
            ],
            status: "COMPLETED",
            message: Some(IMPORT_JOB_COMPLETED_MESSAGE),
        },
        Row {
            case: "one source the object store does not hold",
            sources: vec![ExpectedSource {
                key: ABSENT_FASTA_KEY,
                status: SOURCE_FAILED,
                message: SOURCE_FILE_ABSENT_MESSAGE,
                imported: false,
            }],
            status: "FAILED",
            message: None,
        },
        Row {
            case: "one source whose bytes are no FASTA",
            sources: vec![ExpectedSource {
                key: PLAIN_KEY,
                status: SOURCE_FAILED,
                message: SOURCE_FILE_NOT_FASTA_MESSAGE,
                imported: false,
            }],
            status: "FAILED",
            message: None,
        },
        Row {
            case: "an imported and an absent source",
            sources: vec![
                ExpectedSource {
                    key: FASTA_KEY,
                    status: SOURCE_FINISHED,
                    message: IMPORT_SOURCE_COMPLETED_MESSAGE,
                    imported: true,
                },
                ExpectedSource {
                    key: ABSENT_FASTA_KEY,
                    status: SOURCE_FAILED,
                    message: SOURCE_FILE_ABSENT_MESSAGE,
                    imported: false,
                },
            ],
            status: "COMPLETED_WITH_FAILURES",
            message: None,
        },
    ]
}

/// `GET /referencestore/{store}/reference/{id}/metadata` — `GetReferenceMetadata`, the
/// reference's own reader.
async fn get_reference_metadata(emulator: &Emulator, store: &str, id: &str) -> (u16, Value) {
    emulator
        .call(
            "GET",
            &format!("/referencestore/{store}/reference/{id}/metadata"),
            None,
        )
        .await
}

/// Assert the job `read` is in the terminal status `row` establishes, and that it says so
/// completely: the job-level members, every source's own outcome, and the resource each
/// imported source became as its OWN reader reports it.
async fn assert_settled(emulator: &Emulator, store: &str, row: &Row, read: &Value) {
    assert!(
        TERMINAL_JOB_STATUSES.contains(&read.get("status").and_then(Value::as_str).unwrap_or("")),
        "case {:?}: expected the first read after the start to report a terminal status \
         (one of {TERMINAL_JOB_STATUSES:?}), got {read:?}",
        row.case
    );
    let mut expected = json!({ "status": row.status });
    if let Some(message) = row.message {
        expected["statusMessage"] = json!(message);
    }
    assert_members(row.case, "GetReferenceImportJob", &expected, read);
    // A terminal job has completed, so the member only a settled job carries is there.
    assert_timestamp(row.case, "completionTime", read);

    let reported = read
        .get("sources")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {:?}: the job reported no sources, got {read:?}", row.case))
        .clone();
    assert_eq!(
        reported.len(),
        row.sources.len(),
        "case {:?}: expected one entry per source, got {reported:?}",
        row.case
    );

    for (source, entry) in row.sources.iter().zip(&reported) {
        let case = format!("{} / {}", row.case, source.key);
        assert_members(
            &case,
            "GetReferenceImportJob",
            &json!({
                "sourceFile": format!("s3://{BUCKET}/{}", source.key),
                "status": source.status,
                "statusMessage": source.message,
            }),
            entry,
        );
        let reference_id = entry.get("referenceId").and_then(Value::as_str);
        if !source.imported {
            assert_eq!(
                reference_id, None,
                "case {case:?}: a source that did not import names no reference, got {entry:?}"
            );
            continue;
        }
        let reference_id = reference_id.unwrap_or_else(|| {
            panic!("case {case:?}: an imported source must name the reference it became, got {entry:?}")
        });
        // Read back through the reference's OWN reader, so what is asserted is a resource a
        // client can reach and not a claim the job made about one.
        let (status, metadata) = get_reference_metadata(emulator, store, reference_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetReferenceMetadata for the reference the \
             import produced, got {metadata:?}"
        );
        assert_members(
            &case,
            "GetReferenceMetadata",
            &json!({ "id": reference_id, "referenceStoreId": store }),
            &metadata,
        );
    }
}

/// RULE: a reference import job reports the terminal status its sources established on the
/// first read after its start, with `completionTime`, each source's own outcome and the
/// reference an imported source became — while the start call itself answers with the
/// modelled non-terminal status.
#[tokio::test]
async fn a_reference_import_job_is_terminal_on_the_first_read_after_its_start() {
    let emulator = emulator_with_bucket().await;
    stage(&emulator, FASTA_KEY, ONE_RECORD_FASTA.as_bytes()).await;
    stage(&emulator, OTHER_FASTA_KEY, OTHER_RECORD_FASTA.as_bytes()).await;
    stage(&emulator, PLAIN_KEY, NOT_A_FASTA.as_bytes()).await;

    for row in reference_rows() {
        let store = create_store(&emulator, row.case).await;
        let sources: Vec<Value> = row
            .sources
            .iter()
            .enumerate()
            .map(|(at, source)| {
                json!({
                    "sourceFile": format!("s3://{BUCKET}/{}", source.key),
                    "name": format!("settle-{at}"),
                })
            })
            .collect();
        let (status, started) = start_import(
            &emulator,
            &store,
            &json!({ "roleArn": ROLE_ARN, "sources": sources }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from StartReferenceImportJob, got {started:?}",
            row.case
        );
        // The transient status is what the START answers with: the job is accepted in the
        // modelled non-terminal status, whatever its sources established.
        assert_members(
            row.case,
            "StartReferenceImportJob",
            &json!({ "status": STARTED_STATUS }),
            &started,
        );
        let job_id = started
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!("case {:?}: the start reported no job id, got {started:?}", row.case)
            })
            .to_string();

        // ONE read, taken straight after the start: no poll, no pause.
        let (status, read) = get_import_job(&emulator, &store, &job_id).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from GetReferenceImportJob, got {read:?}",
            row.case
        );
        assert_settled(&emulator, &store, &row, &read).await;

        // And a second read of the settled job reports the same record: the transition was
        // owed once, not applied again per reader.
        let (status, again) = get_import_job(&emulator, &store, &job_id).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from a second GetReferenceImportJob, got {again:?}",
            row.case
        );
        assert_eq!(
            again, read,
            "case {:?}: two reads of a settled job must report the same record",
            row.case
        );
    }
}

/// `POST /sequencestore` — the sequence store a read-set import writes into.
async fn create_sequence_store(emulator: &Emulator, name: &str) -> String {
    let (status, body) = emulator
        .call("POST", "/sequencestore", Some(&json!({ "name": name })))
        .await;
    assert_eq!(
        status, 200,
        "case {name:?}: expected 200 from CreateSequenceStore, got {body:?}"
    );
    body.get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {name:?}: the create reported no id, got {body:?}"))
        .to_string()
}

/// RULE: the same rule holds for the other import family — a read-set import job reports
/// the terminal status its sources established on the first read after its start, and the
/// read set an imported source became is readable through `GetReadSetMetadata`.
#[tokio::test]
async fn a_read_set_import_job_is_terminal_on_the_first_read_after_its_start() {
    let emulator = emulator_with_bucket().await;
    stage(&emulator, FASTQ_KEY, ONE_RECORD_FASTQ.as_bytes()).await;

    // The rows differ along the outcome the source reaches, which is what the job's own
    // terminal status is read off.
    let rows: &[(&str, &str, &str, &str)] = &[
        ("one source that imports", FASTQ_KEY, "COMPLETED", SOURCE_FINISHED),
        (
            "one source the object store does not hold",
            ABSENT_FASTQ_KEY,
            "FAILED",
            SOURCE_FAILED,
        ),
    ];

    for (case, key, job_status, source_status) in rows {
        let store = create_sequence_store(&emulator, case).await;
        let (status, started) = emulator
            .call(
                "POST",
                &format!("/sequencestore/{store}/importjob"),
                Some(&json!({
                    "roleArn": ROLE_ARN,
                    "sources": [{
                        "sourceFiles": { "source1": format!("s3://{BUCKET}/{key}") },
                        "sourceFileType": "FASTQ",
                        "subjectId": "settle-subject",
                        "sampleId": "settle-sample",
                    }],
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from StartReadSetImportJob, got {started:?}"
        );
        assert_members(
            case,
            "StartReadSetImportJob",
            &json!({ "status": STARTED_STATUS }),
            &started,
        );
        let job_id = started
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the start reported no job id, got {started:?}"))
            .to_string();

        // ONE read, taken straight after the start: no poll, no pause.
        let (status, read) = emulator
            .call(
                "GET",
                &format!("/sequencestore/{store}/importjob/{job_id}"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetReadSetImportJob, got {read:?}"
        );
        assert_members(case, "GetReadSetImportJob", &json!({ "status": job_status }), &read);
        assert_timestamp(case, "completionTime", &read);

        let entry = read
            .get("sources")
            .and_then(Value::as_array)
            .and_then(|sources| sources.first())
            .unwrap_or_else(|| panic!("case {case:?}: the job reported no sources, got {read:?}"))
            .clone();
        assert_members(
            case,
            "GetReadSetImportJob",
            &json!({ "status": source_status }),
            &entry,
        );

        let read_set_id = entry.get("readSetId").and_then(Value::as_str);
        if *source_status == SOURCE_FAILED {
            assert_eq!(
                read_set_id, None,
                "case {case:?}: a source that did not import names no read set, got {entry:?}"
            );
            continue;
        }
        let read_set_id = read_set_id.unwrap_or_else(|| {
            panic!("case {case:?}: an imported source must name the read set it became, got {entry:?}")
        });
        // Read back through the read set's OWN reader, so the resource the job named is one
        // a client can reach.
        let (status, metadata) = emulator
            .call(
                "GET",
                &format!("/sequencestore/{store}/readset/{read_set_id}/metadata"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetReadSetMetadata for the read set the import \
             produced, got {metadata:?}"
        );
        assert_members(
            case,
            "GetReadSetMetadata",
            &json!({ "id": read_set_id, "sequenceStoreId": store }),
            &metadata,
        );
    }
}
