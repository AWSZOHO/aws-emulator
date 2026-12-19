// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the read-set-import slice of this service:
//! `StartReadSetImportJob`, the job's own reader `GetReadSetImportJob`, and the read sets
//! the import produces — read back through `ListReadSets`, `GetReadSetMetadata` and a data
//! read of each file.
//!
//! The import READS its sources out of the object store that holds them, so this suite
//! mounts Amazon S3 beside this service on ONE engine — exactly as the assembled router
//! mounts them — and stages each source file through Amazon S3's own `PutObject`: what the
//! import ingests is what a client really staged, and nothing of the request is the
//! content.
//!
//! The rules under test:
//!
//! 1. a start stores a job and answers from that record: the job is in the modelled
//!    non-terminal `SUBMITTED`, carries the store and role the request named, and a
//!    replayed `clientToken` answers with that same job rather than importing twice;
//! 2. the job's terminal status is what its SOURCES established — every source imported
//!    (`COMPLETED`), none imported (`FAILED`), or some of each
//!    (`COMPLETED_WITH_FAILURES`) — and each source reports the outcome of its own files,
//!    with the read set it became or the reason it failed;
//! 3. a source that was imported IS a read set of the sequence store, discoverable through
//!    `ListReadSets` and readable through `GetReadSetMetadata`: `ACTIVE`, of creation type
//!    `IMPORT`, naming the job that created it, carrying the ids the source named, the
//!    ETag of its data under the store's algorithm family, the sequence information the
//!    records establish, and one file block per source file the request named — whose
//!    bytes a data read serves back.
//!
//! The rows differ along what the rules generalise over: every value of the modelled
//! `FileType`, one source file and a paired-end pair, a source staged as a gzip stream,
//! which optional members the source carried, and each class of answer the object store
//! can give for a source's file.

use std::time::Instant;

use serde_json::{json, Value};
use service_com_amazonaws_omics_omics::state::{
    IMPORT_JOB_COMPLETED_MESSAGE, IMPORT_SOURCE_COMPLETED_MESSAGE, READ_SET_SAMPLE_ID_TAG,
    READ_SET_SUBJECT_ID_TAG, READ_SET_UPLOAD_PART_SIZE, SOURCE_FILE_ABSENT_MESSAGE,
};

use crate::private_workflow_runs::{
    assert_members, assert_timestamp, error_code, page_of, tag_map, ACCOUNT,
};
use crate::read_set_upload_parts::md5_hex;
use crate::run_output_objects::{Emulator, POLL_DEADLINE, POLL_PAUSE, REGION};

/// The bucket every source file of this suite is staged in.
pub(crate) const BUCKET: &str = "omics-read-set-sources";

/// A service role ARN satisfying the modelled `RoleArn` (len 20..2048, `^arn:.*`).
pub(crate) const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/OmicsReadSetImportRole";

/// Every terminal value of the modelled `ReadSetImportJobStatus`: what a poll waits for.
/// Source: `smithy_query(query="shape",shape="ReadSetImportJobStatus")` -> SUBMITTED |
/// IN_PROGRESS | CANCELLING | CANCELLED | FAILED | COMPLETED | COMPLETED_WITH_FAILURES.
const TERMINAL_JOB_STATUSES: &[&str] = &[
    "CANCELLED",
    "FAILED",
    "COMPLETED",
    "COMPLETED_WITH_FAILURES",
];

/// The published bounds of the modelled `ImportJobId` / `ReadSetId` length (10..36).
/// Source: the `id` members of `StartReadSetImportJobResponse` and
/// `GetReadSetMetadataResponse`.
const ID_WIDTH: (usize, usize) = (10, 36);

/// One emulator with this service and the object store mounted on one engine, holding the
/// bucket the sources below are staged in.
pub(crate) async fn emulator_with_bucket() -> Emulator {
    let emulator = Emulator::new();
    emulator
        .s3()
        .create_bucket()
        .bucket(BUCKET)
        .send()
        .await
        .expect("the object store takes the bucket");
    emulator
}

/// Stage one source file at `key`, through Amazon S3's own API.
pub(crate) async fn stage(emulator: &Emulator, key: &str, content: &[u8]) {
    emulator
        .s3()
        .put_object()
        .bucket(BUCKET)
        .key(key)
        .body(content.to_vec().into())
        .send()
        .await
        .expect("the object store takes the object");
}

/// `content` inside a gzip frame, the way a FASTQ is staged compressed. Built with the
/// maintained implementation of the format, entirely in memory.
fn gzipped(content: &[u8]) -> Vec<u8> {
    use std::io::Write as _;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder
        .write_all(content)
        .expect("the encoder takes the bytes");
    encoder.finish().expect("the frame closes")
}

/// `POST /sequencestore` — the store every import below writes into.
pub(crate) async fn create_store(emulator: &Emulator, name: &str) -> String {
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

/// `POST /sequencestore/{id}/importjob` — `StartReadSetImportJob`.
pub(crate) async fn start_import(emulator: &Emulator, store: &str, body: &Value) -> (u16, Value) {
    emulator
        .call(
            "POST",
            &format!("/sequencestore/{store}/importjob"),
            Some(body),
        )
        .await
}

/// `GET /sequencestore/{store}/importjob/{id}` — `GetReadSetImportJob`.
pub(crate) async fn get_import_job(emulator: &Emulator, store: &str, id: &str) -> (u16, Value) {
    emulator
        .call(
            "GET",
            &format!("/sequencestore/{store}/importjob/{id}"),
            None,
        )
        .await
}

/// `POST /sequencestore/{store}/readsets` — `ListReadSets`.
async fn list_read_sets(emulator: &Emulator, store: &str) -> Vec<Value> {
    let (status, body) = emulator
        .call(
            "POST",
            &format!("/sequencestore/{store}/readsets"),
            Some(&json!({})),
        )
        .await;
    assert_eq!(
        status, 200,
        "expected 200 from ListReadSets, got {status} {body:?}"
    );
    // A page that produced no item states its `readSets` member with null rather than with an
    // empty array (the rule `tests/all/collection_member_presence.rs` pins), so a null reads
    // as the page of none it stands for.
    page_of("the read set listing", "readSets", &body)
}

/// `GET /sequencestore/{store}/readset/{id}/metadata` — `GetReadSetMetadata`.
async fn get_read_set_metadata(emulator: &Emulator, store: &str, id: &str) -> (u16, Value) {
    emulator
        .call(
            "GET",
            &format!("/sequencestore/{store}/readset/{id}/metadata"),
            None,
        )
        .await
}

/// Assert `id` is the decimal the modelled `ImportJobId` / `ReadSetId` describes.
fn assert_id_form(case: &str, id: &str) {
    let (min, max) = ID_WIDTH;
    assert!(
        id.len() >= min && id.len() <= max && id.bytes().all(|b| b.is_ascii_digit()),
        "case {case:?}: expected a {min}..{max} digit decimal id, got {id:?}"
    );
}

/// The job once the clock has moved it to a terminal status: the CONDITION is polled, so a
/// fast machine never waits and a loaded one still settles.
pub(crate) async fn settled_job(emulator: &Emulator, store: &str, id: &str, case: &str) -> Value {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let (status, body) = get_import_job(emulator, store, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetReadSetImportJob, got {body:?}"
        );
        let reported = body
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if TERMINAL_JOB_STATUSES.contains(&reported) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the import job to reach a terminal status within \
             {POLL_DEADLINE:?}, last read {body:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// One source of an import, and what the import of it must produce.
struct SourceCase {
    /// How the row is reported in a failure, and what the source's name is derived from.
    case: &'static str,
    /// The object key the source's `sourceFiles.source1` names.
    key: &'static str,
    /// The content to stage at that key — the file the read set must hold — or `None` to
    /// stage nothing, so the store holds no object there.
    content: Option<&'static str>,
    /// The second mate's key and content, for a paired-end source.
    mate: Option<(&'static str, &'static str)>,
    /// Whether the OBJECTS staged are those bytes inside a gzip frame: the compression is
    /// how the file travelled, so the read set holds the stream and reports what the data
    /// inside it establishes.
    gzip: bool,
    /// The modelled `FileType` the source declares.
    /// Source: `smithy_query(query="shape",shape="FileType")` -> FASTQ | BAM | CRAM | UBAM.
    file_type: &'static str,
    /// Whether the source names a `name` of its own: the member is optional, so a read set
    /// an import formed can carry none.
    named: bool,
    /// The source's optional `description`.
    description: Option<&'static str>,
    /// How many tags the source carries.
    tags: usize,
    /// The `generatedFrom` the source names, if any.
    generated_from: Option<&'static str>,
    /// The alignment the source's format implies, which the read set reports inside
    /// `sequenceInformation`.
    /// Source: `CreateSequenceStore`'s own documentation — BAM and CRAM are the aligned
    /// formats, FASTQ and uBAM the unaligned ones.
    alignment: &'static str,
    /// The reads and bases the records hold, for a format whose records this service reads,
    /// and `None` for every other.
    counts: Option<(i64, i64)>,
    /// The `ReadSetImportJobItemStatus` the source must end in.
    /// Source: `smithy_query(query="shape",shape="ReadSetImportJobItemStatus")` ->
    /// NOT_STARTED | IN_PROGRESS | FINISHED | FAILED.
    status: &'static str,
    /// The source's `statusMessage`, for a source that failed.
    status_message: Option<&'static str>,
}

impl SourceCase {
    /// The read set name this row imports under, inside the modelled `ReadSetName` length
    /// (1..127), for a row that names one.
    fn name(&self) -> Option<String> {
        self.named.then(|| format!("read-set-{}", self.case))
    }

    /// The `s3://` URI of the first source file.
    fn source1(&self) -> String {
        format!("s3://{BUCKET}/{}", self.key)
    }

    /// The `s3://` URI of the second mate, for a paired-end row.
    fn source2(&self) -> Option<String> {
        self.mate.map(|(key, _)| format!("s3://{BUCKET}/{key}"))
    }

    /// The bytes staged for each file of this row, by `ReadSetPartSource`: the content, in a
    /// gzip frame for a row staged compressed.
    fn staged(&self) -> Vec<(&'static str, &'static str, Vec<u8>)> {
        let frame = |content: &str| {
            let bytes = content.as_bytes().to_vec();
            if self.gzip {
                gzipped(&bytes)
            } else {
                bytes
            }
        };
        let mut staged = Vec::new();
        if let Some(content) = self.content {
            staged.push(("SOURCE1", self.key, frame(content)));
        }
        if let Some((key, content)) = self.mate {
            staged.push(("SOURCE2", key, frame(content)));
        }
        staged
    }

    /// The source entry of the request body.
    fn request(&self) -> Value {
        let mut source_files = json!({ "source1": self.source1() });
        if let Some(source2) = self.source2() {
            source_files["source2"] = json!(source2);
        }
        let mut source = json!({
            "sourceFiles": source_files,
            "sourceFileType": self.file_type,
            "subjectId": format!("subject-{}", self.case),
            "sampleId": format!("sample-{}", self.case),
        });
        if let Some(name) = self.name() {
            source["name"] = json!(name);
        }
        if let Some(description) = self.description {
            source["description"] = json!(description);
        }
        if let Some(generated_from) = self.generated_from {
            source["generatedFrom"] = json!(generated_from);
        }
        if self.tags > 0 {
            source["tags"] = tag_map(self.tags);
        }
        source
    }

    /// The source entry `GetReadSetImportJob` must report for this row, minus the
    /// `readSetId` a source that imported carries.
    fn expected_entry(&self) -> Value {
        let mut expected = json!({
            // Both file slots the job holds for the source are reported: the second mate's
            // location for a paired-end row, and the empty value for a row that named one
            // file — present either way, so absent and empty cannot be confused.
            "sourceFiles": {
                "source1": self.source1(),
                "source2": self.source2().unwrap_or_default(),
            },
            "sourceFileType": self.file_type,
            "subjectId": format!("subject-{}", self.case),
            "sampleId": format!("sample-{}", self.case),
            "status": self.status,
            // Every source of a terminal job says what became of IT: the service's fixed
            // wording for a source that finished its work, or the condition that stopped
            // one that did not.
            "statusMessage": self.status_message.unwrap_or(IMPORT_SOURCE_COMPLETED_MESSAGE),
            // The tags the source carried, reported as the map the job holds for it — the
            // ones the request named plus the ids this service records for the read set
            // the source becomes.
            "tags": expected_source_tags(self),
        });
        if let Some(name) = self.name() {
            expected["name"] = json!(name);
        }
        if let Some(description) = self.description {
            expected["description"] = json!(description);
        }
        if let Some(generated_from) = self.generated_from {
            expected["generatedFrom"] = json!(generated_from);
        }
        expected
    }

    /// The `etag` the imported read set must report: the algorithm is the format of its data
    /// joined to the store's own family (`MD5up` is the family a store created without one
    /// ingests under), and each source's digest is the digest of that file's SEQUENCE DATA
    /// — the bytes inside the gzip frame for a compressed source.
    fn expected_e_tag(&self) -> Value {
        let algorithm = match self.file_type {
            "FASTQ" => "FASTQ_MD5up",
            "BAM" | "UBAM" => "BAM_MD5up",
            _ => "CRAM_MD5up",
        };
        let mut e_tag = json!({ "algorithm": algorithm });
        if let Some(content) = self.content {
            e_tag["source1"] = json!(md5_hex(content.as_bytes()));
        }
        if let Some((_, content)) = self.mate {
            e_tag["source2"] = json!(md5_hex(content.as_bytes()));
        }
        e_tag
    }

    /// The `sequenceInformation` it must report: what the records established, beside where
    /// the source said the sequence came from.
    fn expected_sequence_information(&self) -> Value {
        let mut information = json!({ "alignment": self.alignment });
        if let Some((reads, bases)) = self.counts {
            information["totalReadCount"] = json!(reads);
            information["totalBaseCount"] = json!(bases);
        }
        if let Some(generated_from) = self.generated_from {
            information["generatedFrom"] = json!(generated_from);
        }
        information
    }
}

/// The tags one row's source must be reported with: the ones its request named, plus the
/// sample and subject ids this service records for the read set the source becomes under
/// its own reserved tag keys.
fn expected_source_tags(source: &SourceCase) -> Value {
    let mut tags = tag_map(source.tags);
    tags[READ_SET_SAMPLE_ID_TAG] = json!(format!("sample-{}", source.case));
    tags[READ_SET_SUBJECT_ID_TAG] = json!(format!("subject-{}", source.case));
    tags
}

/// The sources that IMPORT: the rows differ along the source format (every value of the
/// modelled `FileType`), the number of source files, whether the objects were staged
/// compressed, and which optional members the source carried.
fn imported_sources() -> Vec<SourceCase> {
    vec![
        SourceCase {
            case: "one fastq file",
            key: "reads/single.fastq",
            // Two records of four bases each.
            content: Some("@r1\nACGT\n+\nIIII\n@r2\nTTTT\n+\nIIII\n"),
            mate: None,
            gzip: false,
            file_type: "FASTQ",
            named: true,
            description: Some("the first imported read set"),
            tags: 0,
            generated_from: None,
            alignment: "UNALIGNED",
            counts: Some((2, 8)),
            status: "FINISHED",
            status_message: None,
        },
        SourceCase {
            case: "a paired-end fastq source",
            key: "reads/pair-1.fastq",
            // One record of six bases in each mate, so the read set holds two reads and
            // twelve bases together.
            content: Some("@r1/1\nACGTAC\n+\nIIIIII\n"),
            mate: Some(("reads/pair-2.fastq", "@r1/2\nGTACGT\n+\nIIIIII\n")),
            gzip: false,
            file_type: "FASTQ",
            named: true,
            description: None,
            tags: 2,
            generated_from: Some("the sequencer"),
            alignment: "UNALIGNED",
            counts: Some((2, 12)),
            status: "FINISHED",
            status_message: None,
        },
        SourceCase {
            case: "a fastq staged inside a gzip frame",
            key: "reads/compressed.fastq.gz",
            content: Some("@r1\nACGTACGTAC\n+\nIIIIIIIIII\n"),
            mate: None,
            gzip: true,
            file_type: "FASTQ",
            named: true,
            description: None,
            tags: 1,
            generated_from: None,
            alignment: "UNALIGNED",
            counts: Some((1, 10)),
            status: "FINISHED",
            status_message: None,
        },
        SourceCase {
            // An aligned container format: this service reads no records out of it, so no
            // count is reported for it rather than a number nothing counted.
            case: "an aligned bam source with no name",
            key: "reads/aligned.bam",
            content: Some("BAM\x01 emulated alignment records"),
            mate: None,
            gzip: false,
            file_type: "BAM",
            named: false,
            description: None,
            tags: 0,
            generated_from: None,
            alignment: "ALIGNED",
            counts: None,
            status: "FINISHED",
            status_message: None,
        },
        SourceCase {
            case: "an unaligned bam source",
            key: "reads/unaligned.ubam",
            content: Some("BAM\x01 emulated unaligned records"),
            mate: None,
            gzip: false,
            file_type: "UBAM",
            named: true,
            description: Some("a uBAM"),
            tags: 3,
            generated_from: None,
            alignment: "UNALIGNED",
            counts: None,
            status: "FINISHED",
            status_message: None,
        },
        SourceCase {
            case: "a cram source",
            key: "reads/aligned.cram",
            content: Some("CRAM\x02 emulated alignment records"),
            mate: None,
            gzip: false,
            file_type: "CRAM",
            named: true,
            description: None,
            tags: 0,
            generated_from: None,
            alignment: "ALIGNED",
            counts: None,
            status: "FINISHED",
            status_message: None,
        },
    ]
}

/// The source that does NOT import: the object store holds nothing at the address it names.
fn absent_source() -> SourceCase {
    SourceCase {
        case: "an object the store holds nothing at",
        key: "reads/absent.fastq",
        content: None,
        mate: None,
        gzip: false,
        file_type: "FASTQ",
        named: true,
        description: None,
        tags: 0,
        generated_from: None,
        alignment: "UNALIGNED",
        counts: None,
        status: "FAILED",
        status_message: Some(SOURCE_FILE_ABSENT_MESSAGE),
    }
}

/// Stage every file of every row that stages anything.
async fn stage_all(emulator: &Emulator, sources: &[SourceCase]) {
    for source in sources {
        for (_, key, content) in source.staged() {
            stage(emulator, key, &content).await;
        }
    }
}

#[tokio::test]
async fn every_imported_source_becomes_a_read_set_read_back_from_state() {
    let emulator = emulator_with_bucket().await;
    let store = create_store(&emulator, "the imported read sets").await;
    let sources = imported_sources();
    stage_all(&emulator, &sources).await;

    // ONE job naming every source: the rule holds per source, so a job's own answer is the
    // answer for each of the files it named.
    let request = json!({
        "roleArn": ROLE_ARN,
        "clientToken": "import-every-source",
        "sources": sources.iter().map(SourceCase::request).collect::<Vec<_>>(),
    });
    let (status, started) = start_import(&emulator, &store, &request).await;
    assert_eq!(
        status, 200,
        "case \"every source\": expected 200 from StartReadSetImportJob, got {started:?}"
    );
    let job_id = started
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the start reported no job id, got {started:?}"))
        .to_string();
    assert_id_form("every source", &job_id);
    assert_timestamp("every source", "creationTime", &started);
    assert_members(
        "every source",
        "StartReadSetImportJob",
        &json!({
            "sequenceStoreId": store,
            "roleArn": ROLE_ARN,
            // A job is accepted there and finished by the clock, so the start answers with
            // the modelled non-terminal status.
            "status": "SUBMITTED",
        }),
        &started,
    );

    // A replayed `clientToken` answers with that same job rather than importing twice.
    let (status, replayed) = start_import(&emulator, &store, &request).await;
    assert_eq!(
        status, 200,
        "case \"every source\": expected 200 from the replayed start, got {replayed:?}"
    );
    assert_eq!(
        replayed.get("id").and_then(Value::as_str),
        Some(job_id.as_str()),
        "case \"every source\": a replayed clientToken must answer with the first job, \
         got {replayed:?}"
    );

    let settled = settled_job(&emulator, &store, &job_id, "every source").await;
    assert_members(
        "every source",
        "GetReadSetImportJob",
        &json!({
            "id": job_id,
            "sequenceStoreId": store,
            "roleArn": ROLE_ARN,
            // Every source imported, so the job's own status is the complete one, with the
            // message the service words that outcome with.
            "status": "COMPLETED",
            "statusMessage": IMPORT_JOB_COMPLETED_MESSAGE,
            "creationTime": started.get("creationTime").cloned().unwrap_or(Value::Null),
        }),
        &settled,
    );
    assert_timestamp("every source", "completionTime", &settled);

    let reported = settled
        .get("sources")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("the job reported no sources, got {settled:?}"))
        .clone();
    assert_eq!(
        reported.len(),
        sources.len(),
        "case \"every source\": expected one entry per source, got {reported:?}"
    );

    // Every read set the store holds, so each imported source is asserted to be
    // DISCOVERABLE and not only readable by the id its job handed back.
    let listed = list_read_sets(&emulator, &store).await;
    assert_eq!(
        listed.len(),
        sources.len(),
        "case \"every source\": expected the store to list one read set per imported \
         source, got {listed:?}"
    );

    for (source, entry) in sources.iter().zip(&reported) {
        let case = source.case;
        assert_members(case, "GetReadSetImportJob", &source.expected_entry(), entry);
        let read_set_id = entry
            .get("readSetId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!("case {case:?}: an imported source must report the read set it became, got {entry:?}")
            })
            .to_string();
        assert_id_form(case, &read_set_id);

        // What every read of that read set must report, whichever reader answers it.
        let mut expected = json!({
            "id": read_set_id,
            "arn": format!(
                "arn:aws:omics:{REGION}:{ACCOUNT}:sequenceStore/{store}/readSet/{read_set_id}"
            ),
            "sequenceStoreId": store,
            "subjectId": format!("subject-{case}"),
            "sampleId": format!("sample-{case}"),
            "fileType": source.file_type,
            // The import is what the clock owed, and it is finished, so the read set it
            // produced is usable at once.
            "status": "ACTIVE",
            "creationType": "IMPORT",
            "etag": source.expected_e_tag(),
            "sequenceInformation": source.expected_sequence_information(),
        });
        if let Some(name) = source.name() {
            expected["name"] = json!(name);
        }
        if let Some(description) = source.description {
            expected["description"] = json!(description);
        }

        // Read back through the read set's OWN reader, so what is asserted is what a client
        // reads rather than anything the import claimed.
        let (status, metadata) = get_read_set_metadata(&emulator, &store, &read_set_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetReadSetMetadata, got {metadata:?}"
        );
        assert_members(case, "GetReadSetMetadata", &expected, &metadata);
        assert_members(
            case,
            "GetReadSetMetadata",
            &json!({ "creationJobId": job_id }),
            &metadata,
        );
        assert_timestamp(case, "creationTime", &metadata);
        if source.name().is_none() {
            assert!(
                metadata.get("name").is_none(),
                "case {case:?}: a source that named no read set name reports none, \
                 got {metadata:?}"
            );
        }

        // And the same read set in the listing, reported from the same record.
        let item = listed
            .iter()
            .find(|item| item.get("id").and_then(Value::as_str) == Some(read_set_id.as_str()))
            .unwrap_or_else(|| {
                panic!("case {case:?}: the store does not list read set {read_set_id}, got {listed:?}")
            });
        assert_members(case, "ListReadSets", &expected, item);

        // One file block per source file the request named, each reporting the bytes the
        // import ingested, the spans this service serves them in, the digest of what it
        // stored and the location the file was ingested to under the store's access point.
        let files = metadata
            .get("files")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the read set reported no files, got {metadata:?}"));
        for (part_source, _, staged) in source.staged() {
            let member = match part_source {
                "SOURCE1" => "source1",
                _ => "source2",
            };
            let file = files
                .get(member)
                .unwrap_or_else(|| panic!("case {case:?}: expected a {member}, got {files:?}"));
            let mut reported_members: Vec<&str> = file
                .as_object()
                .unwrap_or_else(|| panic!("case {case:?}: expected a {member} object, got {file:?}"))
                .keys()
                .map(String::as_str)
                .collect();
            reported_members.sort_unstable();
            assert_eq!(
                reported_members,
                vec!["contentLength", "md5", "partSize", "s3Access", "totalParts"],
                "case {case:?}: expected exactly the members this service reports for \
                 {member}, got {file:?}"
            );
            assert_members(
                case,
                "GetReadSetMetadata",
                &json!({
                    "contentLength": staged.len(),
                    "partSize": READ_SET_UPLOAD_PART_SIZE,
                    // Every file here is far below one part of that span.
                    "totalParts": 1,
                    // The digest of the file AS INGESTED: the gzip stream itself for a
                    // source staged compressed, which is what this service stored.
                    "md5": md5_hex(&staged),
                }),
                file,
            );
            let s3_uri = file
                .get("s3Access")
                .and_then(|access| access.get("s3Uri"))
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected an s3Access.s3Uri for {member}, got {file:?}")
                });
            assert!(
                s3_uri.starts_with("s3://")
                    && s3_uri.contains(&format!("sequenceStore/{store}/readSet/{read_set_id}/")),
                "case {case:?}: expected {member} to be addressed under its own read set, \
                 got {s3_uri:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_source_the_object_store_serves_nothing_for_imports_no_read_set() {
    let emulator = emulator_with_bucket().await;
    let store = create_store(&emulator, "the failing imports").await;
    let absent = absent_source();
    // One row that DOES import, staged, so the mixed job below has a source of each kind.
    let good = imported_sources().swap_remove(0);
    stage_all(&emulator, std::slice::from_ref(&good)).await;

    // A job naming only the source nothing is staged for: nothing was imported, so the job
    // is the failure its source established and carries no job-level message of its own.
    let case = absent.case;
    let (status, started) = start_import(
        &emulator,
        &store,
        &json!({
            "roleArn": ROLE_ARN,
            "clientToken": "import-absent",
            "sources": [absent.request()],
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
        .unwrap_or_else(|| panic!("case {case:?}: the start reported no job id"))
        .to_string();
    let settled = settled_job(&emulator, &store, &job_id, case).await;
    assert_members(
        case,
        "GetReadSetImportJob",
        &json!({ "status": "FAILED" }),
        &settled,
    );
    assert!(
        settled.get("statusMessage").is_none(),
        "case {case:?}: expected no job-level statusMessage, got {settled:?}"
    );
    let entry = settled
        .get("sources")
        .and_then(Value::as_array)
        .and_then(|sources| sources.first().cloned())
        .unwrap_or_else(|| panic!("case {case:?}: the job reported no source, got {settled:?}"));
    assert_members(case, "GetReadSetImportJob", &absent.expected_entry(), &entry);
    assert!(
        entry.get("readSetId").is_none(),
        "case {case:?}: a source that did not import names no read set, got {entry:?}"
    );
    assert!(
        list_read_sets(&emulator, &store).await.is_empty(),
        "case {case:?}: a job that imported nothing leaves the store holding no read set"
    );

    // And a job naming one source of each kind: some imported, so the job carries the
    // status for exactly that, and only the source that was read became a read set.
    let case = "one source of each kind";
    let (status, started) = start_import(
        &emulator,
        &store,
        &json!({
            "roleArn": ROLE_ARN,
            "clientToken": "import-mixed",
            "sources": [good.request(), absent.request()],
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
        .unwrap_or_else(|| panic!("case {case:?}: the start reported no job id"))
        .to_string();
    let settled = settled_job(&emulator, &store, &job_id, case).await;
    assert_members(
        case,
        "GetReadSetImportJob",
        &json!({ "status": "COMPLETED_WITH_FAILURES" }),
        &settled,
    );
    assert!(
        settled.get("statusMessage").is_none(),
        "case {case:?}: expected no job-level statusMessage, got {settled:?}"
    );
    let entries = settled
        .get("sources")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        entries.len(),
        2,
        "case {case:?}: expected one entry per source, got {entries:?}"
    );
    assert!(
        entries[0].get("readSetId").is_some() && entries[1].get("readSetId").is_none(),
        "case {case:?}: only the source that was read becomes a read set, got {entries:?}"
    );
    assert_eq!(
        list_read_sets(&emulator, &store).await.len(),
        1,
        "case {case:?}: the store holds exactly the one read set that was imported"
    );
}

#[tokio::test]
async fn an_import_against_a_store_this_service_does_not_hold_is_not_found() {
    let emulator = emulator_with_bucket().await;
    let store = create_store(&emulator, "the only store").await;
    let source = imported_sources().swap_remove(0);
    stage_all(&emulator, std::slice::from_ref(&source)).await;

    // An id no sequence store carries: a job is held BY a store, so there is nothing to
    // start against.
    let case = "a store no id names";
    let (status, body) = start_import(
        &emulator,
        "9999999999",
        &json!({ "roleArn": ROLE_ARN, "sources": [source.request()] }),
    )
    .await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected 404 from StartReadSetImportJob, got {status} {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "case {case:?}: expected the modelled not-found error, got {body:?}"
    );

    // And an id no job of a store carries, read through the job's own reader.
    let case = "a job no id names";
    let (status, body) = get_import_job(&emulator, &store, "9999999999").await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected 404 from GetReadSetImportJob, got {status} {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "case {case:?}: expected the modelled not-found error, got {body:?}"
    );
}
