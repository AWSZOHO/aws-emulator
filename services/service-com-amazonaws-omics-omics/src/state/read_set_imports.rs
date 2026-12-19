// SPDX-License-Identifier: CC0-1.0

//! The read set import slice of this service's state: the jobs that import read sets into
//! a sequence store from Amazon S3, and the read sets those jobs produce.
//!
//! `StartReadSetImportJob` imports read sets from files a caller staged in its own bucket.
//! What this slice holds is therefore the job AND its product:
//!
//! * the job record every later `GetReadSetImportJob` reports, one per call, with one
//!   entry per source the request named;
//! * the read set each source that was imported became, with the BYTES the import read out
//!   of the object store and everything derived from them — the ETag of each file's
//!   sequence data under the store's algorithm family, the read and base counts of the
//!   records those files hold, the alignment the source format implies and the S3 location
//!   of each ingested file under the store's access point — so every later read of that
//!   read set (`GetReadSetMetadata`, `ListReadSets`, a data read) reports values computed
//!   from the content and nothing invented per call.
//!
//! The job is not finished when the start call answers: it is created in the modelled
//! non-terminal status, and its terminal one is owed from the instant its work finished
//! ([`ComAmazonawsOmicsOmicsState::settle`]), which is where each source becomes a read set
//! of the store. The CONTENT is read where the request is served (a handler can await; a
//! later transition cannot), so by the time the start answers the import has already done
//! everything it will ever do — which is why the terminal status is owed from that instant
//! and not from one further off: no read of the job can be left waiting on work that is
//! already over.
//!
//! The derivation itself is the one this crate already applies to the bytes it ingests
//! (`read_set_ingest`), so a read set formed by an import reports its files, its ETag and
//! its sequence information under exactly the rules one formed by a direct upload does.

use super::*;

/// How far above [`FIRST_SEQUENCE_STORE_ID`] the read-set-import-job counter starts.
///
/// The modelled `ImportJobId` is the same `^[0-9]+$` of length 10..36 as every other id in
/// this crate's storage half, so each id this mints is ten digits wide. Offsetting it past
/// every other counter keeps a job id in its own range, so a cross-type mix-up (a read set
/// id handed to `GetReadSetImportJob`) resolves to nothing and is answered "not found"
/// instead of reaching an unrelated record.
pub const READ_SET_IMPORT_JOB_ID_OFFSET: u64 = 6_000_000_000;

/// The most read set import jobs this emulator will hold for ONE sequence store.
///
/// Emulator resource guard, not an AWS quota: a job record is kept so its terminal status
/// and its per-source outcomes stay readable, so the collection is capped like every other
/// growth site in this crate. A start past it is refused with the modelled
/// `ServiceQuotaExceededException`.
pub const MAX_READ_SET_IMPORT_JOBS: usize = 100;

/// The most bytes this emulator will read for ONE imported read set file.
///
/// Emulator resource guard, for the same reason [`MAX_READ_SET_BYTES`] exists: an imported
/// read set is held as the bytes the object store served, and that content lives in this
/// process's memory. A source file larger than this is not read, and the source it belongs
/// to is reported as the failure it is rather than as an import of part of a file.
pub const MAX_READ_SET_SOURCE_FILE_BYTES: usize = 64 * 1024 * 1024;

/// The modelled `ReadSetImportJobStatus` a job stands in while the clock still owes it its
/// terminal one.
/// Source: `smithy_query(query="shape",shape="ReadSetImportJobStatus")` -> SUBMITTED |
/// IN_PROGRESS | CANCELLING | CANCELLED | FAILED | COMPLETED | COMPLETED_WITH_FAILURES.
pub const READ_SET_IMPORT_JOB_STATUS_SUBMITTED: &str = "SUBMITTED";

/// The terminal `ReadSetImportJobStatus` of a job every source of which was imported.
pub const READ_SET_IMPORT_JOB_STATUS_COMPLETED: &str = "COMPLETED";

/// The terminal status of a job SOME of whose sources were imported, from the same enum.
pub const READ_SET_IMPORT_JOB_STATUS_COMPLETED_WITH_FAILURES: &str = "COMPLETED_WITH_FAILURES";

/// The terminal status of a job NONE of whose sources was imported.
pub const READ_SET_IMPORT_JOB_STATUS_FAILED: &str = "FAILED";

/// The modelled `ReadSetImportJobItemStatus` a source carries while the job that names it
/// has not reached its terminal status.
/// Source: `smithy_query(query="shape",shape="ReadSetImportJobItemStatus")` -> NOT_STARTED
/// | IN_PROGRESS | FINISHED | FAILED.
pub const READ_SET_IMPORT_SOURCE_STATUS_NOT_STARTED: &str = "NOT_STARTED";

/// The `ReadSetImportJobItemStatus` of a source that became a read set.
pub const READ_SET_IMPORT_SOURCE_STATUS_FINISHED: &str = "FINISHED";

/// The `ReadSetImportJobItemStatus` of a source that did not.
pub const READ_SET_IMPORT_SOURCE_STATUS_FAILED: &str = "FAILED";

/// How this service's `CreationType` names a read set an import job produced.
/// Source: `smithy_query(query="shape",shape="CreationType")` -> IMPORT | UPLOAD.
pub const CREATION_TYPE_IMPORT: &str = "IMPORT";

/// What every operation that resolves a modelled `ImportJobId` of a read set import
/// answers when the sequence store it was asked in holds no such job: the same wording the
/// reference half of this service uses for the same class of missing resource.
pub const READ_SET_IMPORT_JOB_NOT_FOUND_MESSAGE: &str = REFERENCE_IMPORT_JOB_NOT_FOUND_MESSAGE;

/// The tag under which this service records the sample a read set holds the reads of.
///
/// The `aws:` prefix is the namespace a service assigns tags in — a caller may set no key
/// in it — and the service records the ids an import source named for its read set there,
/// so a client can find the read sets of one sample by tag without having listed them.
pub const READ_SET_SAMPLE_ID_TAG: &str = "aws:omics:sampleId";

/// The tag under which it records the subject those reads came from, for the same reason.
pub const READ_SET_SUBJECT_ID_TAG: &str = "aws:omics:subjectId";

/// The tags one source of an import job carries: the ones the request named for it, plus
/// the ids the service records for the read set that source becomes.
///
/// Both service-assigned values come from the source the request named — they are the very
/// `sampleId` and `subjectId` the job reports for it — so nothing here is invented per
/// call, and a key the request happened to name in the service's own namespace does not
/// displace the id the source carries.
pub fn read_set_import_source_tags(
    requested: Option<&HashMap<String, String>>,
    subject_id: &str,
    sample_id: &str,
) -> BTreeMap<String, String> {
    let mut tags: BTreeMap<String, String> = requested
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default();
    tags.insert(READ_SET_SAMPLE_ID_TAG.to_string(), sample_id.to_string());
    tags.insert(READ_SET_SUBJECT_ID_TAG.to_string(), subject_id.to_string());
    tags
}

/// What an import read for ONE source of a job, ready for the clock to turn into a read
/// set.
///
/// Every value here is derived from the bytes the object store served, where the start
/// request was served, so the clock materialises values nothing recomputes per call.
#[derive(Debug, Clone, Default)]
pub struct IngestedReadSet {
    /// One file per `ReadSetPartSource` the source named, keyed by that value, so the key
    /// order is the order `ReadSetFiles` lists them in. Each file's `s3Uri` is filled in
    /// where the read set is formed, which is where its id — part of that address — is
    /// minted.
    pub sources: BTreeMap<String, ReadSetSource>,
    /// The modelled `ETagAlgorithm` these files were ingested under: the format of the
    /// source data joined to the ETag algorithm family of the store that is importing
    /// them, when that pair names a modelled value.
    pub e_tag_algorithm: Option<String>,
    /// How many reads the ingested files hold together, when the format is one whose
    /// records this service reads.
    pub total_read_count: Option<i64>,
    /// How many bases those reads hold together, counted the same way.
    pub total_base_count: Option<i64>,
}

impl IngestedReadSet {
    /// The bytes this import would add to the store that holds it.
    pub fn held_bytes(&self) -> usize {
        self.sources.values().map(|file| file.content.len()).sum()
    }
}

/// One source of a read set import job: what the request named for it, what became of it,
/// and — until the clock settles the job — what the import read for it.
#[derive(Debug, Clone, Default)]
pub struct ReadSetImportSource {
    /// The `S3Uri` of the first source file, reported back by `GetReadSetImportJob`.
    pub source1: String,
    /// The second mate's `S3Uri`, for a paired-end source that named one.
    pub source2: Option<String>,
    /// The modelled `FileType` of this source's files.
    pub source_file_type: String,
    pub subject_id: String,
    pub sample_id: String,
    pub generated_from: Option<String>,
    pub reference_arn: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub tags: BTreeMap<String, String>,
    /// The modelled `ReadSetImportJobItemStatus` this source stands in.
    pub status: String,
    /// What became of this source: the fixed wording of a source that finished its work,
    /// or the condition that stopped one that did not.
    pub status_message: Option<String>,
    /// The read set this source became, once the clock has settled the job.
    pub read_set_id: Option<String>,
    /// What the import read for this source, held until the clock turns it into a read
    /// set: `None` for a source whose files could not be imported, which is what makes it
    /// the failure the settle reports.
    pub ingested: Option<IngestedReadSet>,
}

/// One stored read set import job: every member `GetReadSetImportJob` reports.
#[derive(Debug, Clone, Default)]
pub struct ReadSetImportJob {
    /// The decimal numeric id: this record's store key, rendered.
    pub id: String,
    /// The sequence store this job imports into, so one store's jobs are the records that
    /// name it and a job id cannot be reached through another store.
    pub sequence_store_id: String,
    pub role_arn: String,
    /// The modelled `ReadSetImportJobStatus` this job stands in.
    pub status: String,
    pub status_message: Option<String>,
    pub creation_time_ms: i64,
    /// When the job reached its terminal status; `None` while it has not.
    pub completion_time_ms: Option<i64>,
    /// When the terminal status this job owes becomes due, in epoch millis; `None` once it
    /// has settled.
    ///
    /// It is the instant the import's own WORK finished, which the start request records
    /// once it has read every source: nothing of the job is outstanding after that, so the
    /// terminal status is owed from then on and the first read after the start applies it.
    pub status_due_at_ms: Option<i64>,
    /// The Region the start request was signed for, so the read sets this job's sources
    /// become carry the ARN of the Region the job ran in.
    pub region: String,
    /// The alias of the S3 access point the importing store's objects are reached through,
    /// read off that store where the job was started, so each ingested file's `s3Uri` is
    /// addressed under the bucket the store itself reports.
    pub bucket_alias: String,
    /// The job's sources, in the order the request named them, which is the order
    /// `GetReadSetImportJob` reports them in.
    pub sources: Vec<ReadSetImportSource>,
}

impl ReadSetImportJob {
    /// `sources` as the wire shapes want it: one `ImportReadSetSourceItem` per source,
    /// every member read off the stored record.
    pub fn sources_output(&self) -> Vec<ImportReadSetSourceItem> {
        self.sources
            .iter()
            .map(|source| ImportReadSetSourceItem {
                source_files: SourceFiles {
                    source1: source.source1.clone(),
                    // Both file slots a source holds are reported: the second one carries
                    // the location of the second mate for a paired-end source, and is
                    // PRESENT AND EMPTY for a source imported from one file — the slot the
                    // job holds nothing in, stated rather than left out, so a client that
                    // reads it to decide whether an import was paired-end gets the
                    // service's own answer instead of nothing at all.
                    source2: Some(source.source2.clone().unwrap_or_default()),
                },
                source_file_type: source.source_file_type.clone(),
                status: source.status.clone(),
                status_message: source.status_message.clone(),
                subject_id: source.subject_id.clone(),
                sample_id: source.sample_id.clone(),
                generated_from: source.generated_from.clone(),
                reference_arn: source.reference_arn.clone(),
                name: source.name.clone(),
                description: source.description.clone(),
                // The tags the source carried, which the service reports as the map it
                // holds for that source — EMPTY when the source named none rather than
                // absent, the way every tag map this service always carries is reported.
                tags: Some(reported_tags(&source.tags)),
                read_set_id: source.read_set_id.clone(),
            })
            .collect()
    }
}

/// What one source of an import job read: the files the object store served and what this
/// service derived from them, or the message naming why the source could not be imported.
///
/// The read is the tree's one read of an Amazon S3 object
/// ([`::service_common::s3_object_read::read_object`]) over the emulator's own in-process
/// hop, so an object a caller staged with `PutObject` is the object this import ingests,
/// and the answer the store gave is what decides the outcome: a source is reported as
/// failed only where the store itself said a file is not there, is not permitted or could
/// not be read through.
///
/// `ceiling` is the MOST this one source may hold, which the caller sets from what is left
/// of its store's own ceiling ([`MAX_READ_SET_BYTES`]), never more than
/// [`MAX_READ_SET_SOURCE_FILE_BYTES`] per file. It bounds the memory BEFORE it is taken:
/// the read itself is ranged to it, the sequence data a staged stream is unframed to is
/// held to it too, and it is spent down by the most each file of the source really took, so
/// neither a large object, nor a small one that expands, nor a paired-end source can make
/// one source hold more than the store it is being imported into may end up holding.
///
/// The files are held AS INGESTED — a FASTQ staged as a gzip stream is stored as that
/// stream, exactly as the direct upload path stores the bytes it was handed — while
/// everything derived from the data (the ETag, the read and base counts) is derived from
/// the sequence data those bytes hold ([`uncompressed_content`]), so a client that digests
/// or counts the records it staged gets the same values back.
///
/// Call it with NO state guard held — it awaits.
pub async fn ingest_read_set_source(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    source_files: (&str, Option<&str>),
    source_file_type: &str,
    e_tag_algorithm_family: &str,
    ceiling: usize,
) -> Result<IngestedReadSet, &'static str> {
    let mut remaining = ceiling;
    let mut ingested = IngestedReadSet {
        e_tag_algorithm: e_tag_algorithm(source_file_type, e_tag_algorithm_family),
        ..Default::default()
    };
    // The files this source named, each under the modelled `ReadSetPartSource` it becomes
    // the read set's file for: the first is required, the second is the other mate of a
    // paired-end source.
    let (source1, source2) = source_files;
    let addressed: Vec<(&str, &str)> = [
        (READ_SET_PART_SOURCE1, Some(source1)),
        (READ_SET_PART_SOURCE2, source2),
    ]
    .into_iter()
    .filter_map(|(part_source, file)| file.map(|file| (part_source, file)))
    .collect();
    let mut counted_every_file = true;
    for (part_source, source_file) in addressed {
        if remaining == 0 {
            return Err(SOURCE_FILE_UNREADABLE_MESSAGE);
        }
        let content = read_source_file(callback, region, source_file, remaining).await?;
        // What the data those bytes hold establishes: the digest of the file as ingested,
        // the digest of the sequence data under the store's family, and the records it
        // holds for a format whose records this service reads. A source staged as a gzip
        // stream is unframed for the latter two, so a client that digests or counts what it
        // staged gets the same values back, while the file itself is held as it was
        // ingested — which is what its own `md5` is the digest of.
        //
        // The unframing is held to what this source may still hold
        // ([`uncompressed_content_within`]), so the data a staged stream expands to is
        // bounded BEFORE it is taken, exactly as the read of the stream itself is: a source
        // whose sequence data would take more than that is the per-source failure this slice
        // already models rather than an expansion that fills this process.
        let md5 = content_md5(&content);
        let (e_tag, counts, sequence_data_len) = {
            let Some(sequence_data) = uncompressed_content_within(&content, remaining) else {
                return Err(SOURCE_FILE_UNREADABLE_MESSAGE);
            };
            (
                e_tag_digest(e_tag_algorithm_family, &sequence_data).unwrap_or_default(),
                (source_file_type == FILE_TYPE_FASTQ)
                    .then(|| fastq_counts(&sequence_data))
                    .flatten(),
                sequence_data.len(),
            )
        };
        // The budget is spent down by the MOST this one file took: the bytes the store now
        // holds for it, and the data they were unframed to, so a paired-end source cannot
        // reach past the ceiling through either of them.
        remaining = remaining.saturating_sub(content.len().max(sequence_data_len));
        // A count is reported only when every file of the read set was counted: a sum over
        // some of them would be a number the read set does not hold.
        match counts {
            Some((reads, bases)) => {
                ingested.total_read_count = Some(ingested.total_read_count.unwrap_or(0) + reads);
                ingested.total_base_count = Some(ingested.total_base_count.unwrap_or(0) + bases);
            }
            None => counted_every_file = false,
        }
        ingested.sources.insert(
            part_source.to_string(),
            ReadSetSource {
                part_source: part_source.to_string(),
                part_lengths: part_lengths(content.len()),
                // The part size this service serves a read set file in, whatever the
                // object it was imported from weighed.
                part_size: READ_SET_UPLOAD_PART_SIZE,
                content,
                md5,
                e_tag,
                // Filled in where the read set is formed: the address carries the read
                // set's own id, which is minted there.
                s3_uri: String::new(),
                // The name the object this file was read from carries, which is the name
                // the file keeps wherever this service writes it back out.
                source_file_name: imported_file_name(source_file),
            },
        );
    }
    if !counted_every_file {
        ingested.total_read_count = None;
        ingested.total_base_count = None;
    }
    Ok(ingested)
}

/// One file of an import, as the object store served it, or the message naming why it could
/// not be read.
async fn read_source_file(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    source_file: &str,
    ceiling: usize,
) -> Result<Vec<u8>, &'static str> {
    use ::service_common::s3_object_read::ObjectRead;
    let Some((bucket, key)) = ::service_common::s3_uri::object_address(source_file) else {
        return Err(SOURCE_FILE_ABSENT_MESSAGE);
    };
    match ::service_common::s3_object_read::read_object(
        callback,
        region,
        &bucket,
        &key,
        None,
        ceiling.min(MAX_READ_SET_SOURCE_FILE_BYTES),
    )
    .await
    {
        ObjectRead::Served(content) => Ok(content),
        ObjectRead::Absent => Err(SOURCE_FILE_ABSENT_MESSAGE),
        ObjectRead::Denied => Err(SOURCE_FILE_DENIED_MESSAGE),
        ObjectRead::Unreadable | ObjectRead::Unanswered => Err(SOURCE_FILE_UNREADABLE_MESSAGE),
    }
}

/// The parts a file of `length` bytes is served in: spans of
/// [`READ_SET_UPLOAD_PART_SIZE`], the last one whatever remains.
///
/// An imported file arrived as one object rather than as uploaded parts, so the boundaries
/// are the ones this service serves it at — the very span each file reports as its
/// `partSize` — and a file shorter than one span is served in one part. A file holding no
/// bytes is served in no part.
fn part_lengths(length: usize) -> Vec<usize> {
    let span = READ_SET_UPLOAD_PART_SIZE.max(1) as usize;
    let mut lengths = Vec::new();
    let mut left = length;
    while left > 0 {
        let part = left.min(span);
        lengths.push(part);
        left -= part;
    }
    lengths
}

impl ComAmazonawsOmicsOmicsState {
    /// Apply the terminal status every read set import job the clock already owed one by
    /// `now_ms` reaches, which is where each of that job's sources becomes the read set the
    /// import read for it.
    ///
    /// Called from [`ComAmazonawsOmicsOmicsState::settle`], so no operation can observe a
    /// job the clock has already finished, nor a read set whose job has not finished yet.
    /// Nothing here reads an object or computes a digest: the content was read where the
    /// start request was served, so this settles state the import already established.
    pub(super) fn settle_read_set_imports(&mut self, now_ms: i64) {
        let due: Vec<u64> = self
            .read_set_import_jobs
            .iter()
            .filter(|(_, job)| job.status_due_at_ms.is_some_and(|due| due <= now_ms))
            .map(|(key, _)| *key)
            .collect();
        for key in due {
            // Taken out of the map for the duration: minting each source's read set id is a
            // write to this same state, and the job goes back under its own key with the
            // outcome of every one of its sources.
            let Some(mut job) = self.read_set_import_jobs.remove(&key) else {
                continue;
            };
            let completed_at_ms = job.status_due_at_ms.take().unwrap_or(now_ms);
            let (mut imported, mut failed) = (0usize, 0usize);
            for index in 0..job.sources.len() {
                match job.sources[index].ingested.take() {
                    Some(ingested) => {
                        let (read_set_key, read_set_id) = self.next_read_set_id();
                        let source = &job.sources[index];
                        let read_set =
                            imported_read_set(&job, source, ingested, &read_set_id, completed_at_ms);
                        self.read_sets.insert(read_set_key, read_set);
                        let source = &mut job.sources[index];
                        source.status = READ_SET_IMPORT_SOURCE_STATUS_FINISHED.to_string();
                        source.status_message = Some(IMPORT_SOURCE_COMPLETED_MESSAGE.to_string());
                        source.read_set_id = Some(read_set_id);
                        imported += 1;
                    }
                    None => {
                        job.sources[index].status =
                            READ_SET_IMPORT_SOURCE_STATUS_FAILED.to_string();
                        failed += 1;
                    }
                }
            }
            // The job's own status is what became of its sources: every one imported, none
            // imported (which is what a job that imported nothing is, however many sources
            // it named), or some of each — and the message that status is reported with,
            // under the rule the reference import jobs of this service follow.
            job.status = match (imported, failed) {
                (0, _) => READ_SET_IMPORT_JOB_STATUS_FAILED,
                (_, 0) => READ_SET_IMPORT_JOB_STATUS_COMPLETED,
                _ => READ_SET_IMPORT_JOB_STATUS_COMPLETED_WITH_FAILURES,
            }
            .to_string();
            job.status_message =
                (failed == 0 && imported > 0).then(|| IMPORT_JOB_COMPLETED_MESSAGE.to_string());
            job.completion_time_ms = Some(completed_at_ms);
            self.read_set_import_jobs.insert(key, job);
        }
    }

    /// The read set import job the modelled `ImportJobId` `id` names INSIDE the sequence
    /// store `sequence_store_id`, or `None`.
    ///
    /// A job belongs to the store it imports into — every job operation names both ids — so
    /// a job id presented under another store resolves to nothing here rather than reaching
    /// that record.
    pub fn read_set_import_job(
        &self,
        sequence_store_id: &str,
        id: &str,
    ) -> Option<&ReadSetImportJob> {
        self.read_set_import_jobs
            .get(&numeric_id(id)?)
            .filter(|job| job.sequence_store_id == sequence_store_id)
    }

    /// Every read set import job started against `sequence_store_id`, in creation order:
    /// the map's own key order.
    pub fn read_set_import_jobs_for<'a>(
        &'a self,
        sequence_store_id: &'a str,
    ) -> impl Iterator<Item = (&'a u64, &'a ReadSetImportJob)> + 'a {
        self.read_set_import_jobs
            .iter()
            .filter(move |(_, job)| job.sequence_store_id == sequence_store_id)
    }

    /// Mint the next read set import job id, from this emulator's ten-digit minting origin
    /// ([`MintOrigin::storage_base`]) plus [`READ_SET_IMPORT_JOB_ID_OFFSET`], so every one
    /// is the ten-digit decimal the modelled `ImportJobId` length admits and no job shares
    /// an id with a store, an upload, a read set or a reference.
    pub fn next_read_set_import_job_id(&mut self) -> (u64, String) {
        let key = self.mint.storage_base()
            + READ_SET_IMPORT_JOB_ID_OFFSET
            + self.next_read_set_import_job_id;
        self.next_read_set_import_job_id += 1;
        (key, key.to_string())
    }
}

/// The read set one imported source becomes: every member read off the job, the source and
/// what the import ingested for it.
///
/// The read set is usable the moment it exists — the import is what the clock was owed, and
/// it is finished here — so it is stored in the modelled active status with no transition
/// of its own owed.
fn imported_read_set(
    job: &ReadSetImportJob,
    source: &ReadSetImportSource,
    ingested: IngestedReadSet,
    read_set_id: &str,
    created_at_ms: i64,
) -> ReadSet {
    // The name under which this read set's files are addressed in the store's access
    // point: the name the source named, and the read set's own id for a source that named
    // none, so every file of it still has one address of its own.
    let addressed_as = source.name.clone().unwrap_or_else(|| read_set_id.to_string());
    let mut sources = ingested.sources;
    for file in sources.values_mut() {
        // The name this file is addressed by: the name of the object the import read it
        // from, which is the name it keeps wherever this service addresses it.
        let file_name = read_set_stored_file_name(
            &file.source_file_name,
            &addressed_as,
            &file.part_source,
            &source.source_file_type,
            &file.content,
        );
        file.s3_uri = read_set_file_s3_uri(
            &job.bucket_alias,
            &job.sequence_store_id,
            read_set_id,
            &file_name,
        );
    }
    ReadSet {
        arn: read_set_arn(&job.region, &job.sequence_store_id, read_set_id),
        id: read_set_id.to_string(),
        sequence_store_id: job.sequence_store_id.clone(),
        subject_id: source.subject_id.clone(),
        sample_id: source.sample_id.clone(),
        name: source.name.clone().unwrap_or_default(),
        description: source.description.clone(),
        generated_from: source.generated_from.clone(),
        reference_arn: source.reference_arn.clone(),
        file_type: source.source_file_type.clone(),
        status: READ_SET_STATUS_ACTIVE.to_string(),
        status_message: None,
        creation_time_ms: created_at_ms,
        status_due_at_ms: None,
        creation_type: CREATION_TYPE_IMPORT.to_string(),
        // The job that produced it, which a client holding the read set can resolve back
        // to the import that created it.
        creation_job_id: Some(job.id.clone()),
        e_tag_algorithm: ingested.e_tag_algorithm,
        total_read_count: ingested.total_read_count,
        total_base_count: ingested.total_base_count,
        alignment: alignment(&source.source_file_type).map(str::to_string),
        sources,
        tags: source.tags.clone(),
    }
}
