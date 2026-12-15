// SPDX-License-Identifier: CC0-1.0

//! The read set EXPORT slice of this service's state: the jobs that export read sets of a
//! sequence store to a caller's own Amazon S3 location, and the objects those exports owe
//! that location.
//!
//! `StartReadSetExportJob` is documented as exporting the read sets it names to "an Amazon
//! S3 bucket which can be retrieved using the GetReadSetExportJob API operation", so what
//! this slice holds is the job AND the write it owes:
//!
//! * the job record every later `GetReadSetExportJob` reports, one per call, with one entry
//!   per read set the request named and that read set's own outcome;
//! * whether the objects the job exported have been written to the destination yet, so the
//!   write is made exactly once.
//!
//! The job is not finished when the start call answers: it is created in the modelled
//! non-terminal status and the clock owes it its terminal one
//! ([`ComAmazonawsOmicsOmicsState::settle`]), which is where each read set the store still
//! holds is graded as exported and each id it does not is graded as the failure it is. The
//! bytes themselves are the ones the store already holds for that read set — an export
//! reads this service's own state and derives nothing from the request — so the terminal
//! status is never one set for work nothing did.
//!
//! The WRITE those exported read sets owe the destination is made the way a completed run's
//! outputs are made ([`super::run_outputs`]): owed from the instant the job's completion
//! fell due whether or not anybody polled, and carried out by every operation of this slice
//! that materialises the clock's due state before it answers — so a client that learns an
//! export completed, then reads the destination, finds the objects there.

use super::*;

/// How far above [`FIRST_SEQUENCE_STORE_ID`] the read-set-export-job counter starts.
///
/// The modelled `ExportJobId` is the same `^[0-9]+$` of length 10..36 as every other id in
/// this crate's storage half, so each id this mints is ten digits wide. Offsetting it past
/// every other counter keeps a job id in its own range, so a cross-type mix-up (an import
/// job id handed to `GetReadSetExportJob`) resolves to nothing and is answered "not found"
/// instead of reaching an unrelated record.
pub const READ_SET_EXPORT_JOB_ID_OFFSET: u64 = 8_000_000_000;

/// The most read set export jobs this emulator will hold for ONE sequence store.
///
/// Emulator resource guard, not an AWS quota: a job record is kept so its terminal status
/// and its per-read-set outcomes stay readable, so the collection is capped like every
/// other growth site in this crate. A start past it is refused with the modelled
/// `ServiceQuotaExceededException`.
pub const MAX_READ_SET_EXPORT_JOBS: usize = 100;

/// The modelled `ReadSetExportJobStatus` a job stands in while the clock still owes it its
/// terminal one.
/// Source: `smithy_query(query="shape",shape="ReadSetExportJobStatus")` -> SUBMITTED |
/// IN_PROGRESS | CANCELLING | CANCELLED | FAILED | COMPLETED | COMPLETED_WITH_FAILURES.
pub const READ_SET_EXPORT_JOB_STATUS_SUBMITTED: &str = "SUBMITTED";

/// The terminal `ReadSetExportJobStatus` of a job every read set of which was exported.
pub const READ_SET_EXPORT_JOB_STATUS_COMPLETED: &str = "COMPLETED";

/// The terminal status of a job SOME of whose read sets were exported, from the same enum.
pub const READ_SET_EXPORT_JOB_STATUS_COMPLETED_WITH_FAILURES: &str = "COMPLETED_WITH_FAILURES";

/// The terminal status of a job NONE of whose read sets was exported.
pub const READ_SET_EXPORT_JOB_STATUS_FAILED: &str = "FAILED";

/// The modelled `ReadSetExportJobItemStatus` a read set carries while the job that names it
/// has not reached its terminal status.
/// Source: `smithy_query(query="shape",shape="ReadSetExportJobItemStatus")` -> NOT_STARTED
/// | IN_PROGRESS | FINISHED | FAILED.
pub const READ_SET_EXPORT_ITEM_STATUS_NOT_STARTED: &str = "NOT_STARTED";

/// The `ReadSetExportJobItemStatus` of a read set whose files were exported.
pub const READ_SET_EXPORT_ITEM_STATUS_FINISHED: &str = "FINISHED";

/// The `ReadSetExportJobItemStatus` of a read set that was not exported.
pub const READ_SET_EXPORT_ITEM_STATUS_FAILED: &str = "FAILED";

/// What every operation that resolves a modelled `ExportJobId` answers when the sequence
/// store it was asked in holds no such job: the same wording class as every other
/// "specified job" refusal in this crate.
pub const READ_SET_EXPORT_JOB_NOT_FOUND_MESSAGE: &str = "The specified export job does not exist.";

/// The tag a `ListReadSetExportJobs` page token carries. A job is keyed by its numeric
/// `ExportJobId` inside the sequence store that holds it, so that listing's token names the
/// job the next page resumes at; the tag is distinct from every other, so no token can
/// resume another listing's walk.
pub const READ_SET_EXPORT_JOB_PAGE_TOKEN_TAG: &str = "rsej_";

/// The read sets ONE export job names, as it will report and export them: the ids the
/// request's sources carry, in that order, each one ONCE.
///
/// The model admits a list naming the same read set repeatedly (`ExportReadSetList` carries
/// no uniqueness trait), and a job is a statement about which read sets go to the
/// destination — a read set named twice is the same read set, the same graded entry and the
/// same objects — so a repeat is collapsed here rather than stored, exported and written
/// again under the same keys.
///
/// Two spellings of one id are one read set: the modelled `ReadSetId` is `^[0-9]+$`, which
/// admits leading zeros, so the repeat is judged on the NUMERIC id every lookup in this
/// crate resolves by, while the id the job reports stays the one the request named.
pub fn exported_read_set_ids(sources: &[ExportReadSet]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    sources
        .iter()
        .filter(|source| {
            seen.insert(
                numeric_id(&source.read_set_id)
                    .map_or_else(|| source.read_set_id.clone(), |key| key.to_string()),
            )
        })
        .map(|source| source.read_set_id.clone())
        .collect()
}

/// One read set of an export job: the id the request named, what became of it, and the
/// address the files of an exported one were written under.
#[derive(Debug, Clone, Default)]
pub struct ExportedReadSet {
    /// The modelled `ReadSetId` the request named, reported back as the detail's own `id`.
    pub read_set_id: String,
    /// The modelled `ReadSetExportJobItemStatus` this read set stands in.
    pub status: String,
    /// What became of it: the fixed wording of a read set that was exported, or the
    /// condition that stopped one that was not.
    pub status_message: Option<String>,
}

/// One stored read set export job: every member `GetReadSetExportJob` reports, plus what
/// the destination is still owed.
#[derive(Debug, Clone, Default)]
pub struct ReadSetExportJob {
    /// The decimal numeric id: this record's store key, rendered.
    pub id: String,
    /// The sequence store this job exports out of, so one store's jobs are the records that
    /// name it and a job id cannot be reached through another store.
    pub sequence_store_id: String,
    /// The `S3Destination` the request named, reported back and written into.
    pub destination: String,
    /// The service role the request named. Not a reported member of this job's own shapes,
    /// and kept because it is what the write into the caller's bucket is made as.
    pub role_arn: String,
    /// The modelled `ReadSetExportJobStatus` this job stands in.
    pub status: String,
    pub status_message: Option<String>,
    pub creation_time_ms: i64,
    /// When the job reached its terminal status; `None` while it has not.
    pub completion_time_ms: Option<i64>,
    /// When the terminal status this job owes the clock becomes due, in epoch millis;
    /// `None` once it has settled.
    pub status_due_at_ms: Option<i64>,
    /// The Region the start request was signed for, so the write is made over the hop that
    /// Region addresses.
    pub region: String,
    /// The read sets the request named, in that order, which is the order
    /// `GetReadSetExportJob` reports them in.
    pub read_sets: Vec<ExportedReadSet>,
    /// Whether the objects this job exported have been written to its destination.
    pub objects_delivered: bool,
}

impl ReadSetExportJob {
    /// `readSets` as the wire shapes want it: one `ExportReadSetDetail` per read set the
    /// request named, every member read off the stored record.
    pub fn read_sets_output(&self) -> Option<Vec<ExportReadSetDetail>> {
        Some(
            self.read_sets
                .iter()
                .map(|read_set| ExportReadSetDetail {
                    id: read_set.read_set_id.clone(),
                    status: read_set.status.clone(),
                    status_message: read_set.status_message.clone(),
                })
                .collect(),
        )
    }

    /// Whether this job still owes its destination the objects it exported: a job the clock
    /// has settled to a terminal status, which exported at least one read set, and whose
    /// write has not been made yet.
    fn owes_objects(&self) -> bool {
        !self.objects_delivered
            && self.completion_time_ms.is_some()
            && self
                .read_sets
                .iter()
                .any(|read_set| read_set.status == READ_SET_EXPORT_ITEM_STATUS_FINISHED)
    }
}

impl ComAmazonawsOmicsOmicsState {
    /// Apply the terminal status every read set export job the clock already owed one by
    /// `now_ms` reaches, which is where each read set the job named is graded.
    ///
    /// Called from [`ComAmazonawsOmicsOmicsState::settle`], so no operation can observe a
    /// job the clock has already finished. A read set the store still holds is one this
    /// service has the files of, so it is exported; an id the store holds nothing under —
    /// never created, deleted since, or held by another store — is the failure this job
    /// reports for it.
    pub(super) fn settle_read_set_exports(&mut self, now_ms: i64) {
        let due: Vec<u64> = self
            .read_set_export_jobs
            .iter()
            .filter(|(_, job)| job.status_due_at_ms.is_some_and(|due| due <= now_ms))
            .map(|(key, _)| *key)
            .collect();
        for key in due {
            let held: Vec<bool> = {
                let Some(job) = self.read_set_export_jobs.get(&key) else {
                    continue;
                };
                job.read_sets
                    .iter()
                    .map(|read_set| {
                        self.read_set(&job.sequence_store_id, &read_set.read_set_id)
                            .is_some()
                    })
                    .collect()
            };
            let Some(job) = self.read_set_export_jobs.get_mut(&key) else {
                continue;
            };
            let completed_at_ms = job.status_due_at_ms.take().unwrap_or(now_ms);
            let (mut exported, mut failed) = (0usize, 0usize);
            for (read_set, holds_it) in job.read_sets.iter_mut().zip(held) {
                if holds_it {
                    read_set.status = READ_SET_EXPORT_ITEM_STATUS_FINISHED.to_string();
                    read_set.status_message = Some(EXPORT_READ_SET_COMPLETED_MESSAGE.to_string());
                    exported += 1;
                } else {
                    read_set.status = READ_SET_EXPORT_ITEM_STATUS_FAILED.to_string();
                    read_set.status_message = Some(READ_SET_NOT_FOUND_MESSAGE.to_string());
                    failed += 1;
                }
            }
            // The job's own status is what became of the read sets it named: every one
            // exported, none exported, or some of each — worded the way the import jobs of
            // this service word the same outcome.
            job.status = match (exported, failed) {
                (0, _) => READ_SET_EXPORT_JOB_STATUS_FAILED,
                (_, 0) => READ_SET_EXPORT_JOB_STATUS_COMPLETED,
                _ => READ_SET_EXPORT_JOB_STATUS_COMPLETED_WITH_FAILURES,
            }
            .to_string();
            job.status_message =
                (failed == 0 && exported > 0).then(|| EXPORT_JOB_COMPLETED_MESSAGE.to_string());
            job.completion_time_ms = Some(completed_at_ms);
        }
    }

    /// The read set export job the modelled `ExportJobId` `id` names INSIDE the sequence
    /// store `sequence_store_id`, or `None`.
    ///
    /// A job belongs to the store it exports out of — every job operation names both ids —
    /// so a job id presented under another store resolves to nothing here rather than
    /// reaching that record.
    pub fn read_set_export_job(
        &self,
        sequence_store_id: &str,
        id: &str,
    ) -> Option<&ReadSetExportJob> {
        self.read_set_export_jobs
            .get(&numeric_id(id)?)
            .filter(|job| job.sequence_store_id == sequence_store_id)
    }

    /// Every read set export job started against `sequence_store_id`, in creation order:
    /// the map's own key order.
    pub fn read_set_export_jobs_for<'a>(
        &'a self,
        sequence_store_id: &'a str,
    ) -> impl Iterator<Item = (&'a u64, &'a ReadSetExportJob)> + 'a {
        self.read_set_export_jobs
            .iter()
            .filter(move |(_, job)| job.sequence_store_id == sequence_store_id)
    }

    /// Mint the next read set export job id, from [`FIRST_SEQUENCE_STORE_ID`] plus
    /// [`READ_SET_EXPORT_JOB_ID_OFFSET`], so every one is the ten-digit decimal the modelled
    /// `ExportJobId` length admits and no job shares an id with a store, an upload, a read
    /// set, a reference, an import job or an activation job.
    pub fn next_read_set_export_job_id(&mut self) -> (u64, String) {
        let key = FIRST_SEQUENCE_STORE_ID
            + READ_SET_EXPORT_JOB_ID_OFFSET
            + self.next_read_set_export_job_id;
        self.next_read_set_export_job_id += 1;
        (key, key.to_string())
    }
}

/// The `statusMessage` an export job carries once every read set it named was exported.
///
/// Fixed text naming the outcome and carrying nothing of the request, the wording class
/// every job of this service reports for the same outcome
/// ([`IMPORT_JOB_COMPLETED_MESSAGE`]), inside the modelled `JobStatusMessage` length
/// (1..127).
pub const EXPORT_JOB_COMPLETED_MESSAGE: &str = IMPORT_JOB_COMPLETED_MESSAGE;

/// The `statusMessage` one exported READ SET of such a job carries, worded the same way.
///
/// A read set that was NOT exported carries the message naming the condition that stopped
/// it instead ([`READ_SET_NOT_FOUND_MESSAGE`]), so every entry of a terminal job says what
/// became of it.
pub const EXPORT_READ_SET_COMPLETED_MESSAGE: &str = IMPORT_SOURCE_COMPLETED_MESSAGE;

/// One write an export job owes: the job it belongs to, where it goes, and the read sets
/// whose files go there.
struct OwedExport {
    /// The job whose completion made this write due, so the write is recorded against the
    /// record it was owed by and never against another.
    job_id: String,
    sequence_store_id: String,
    bucket: String,
    /// The prefix inside the bucket the destination names; empty when the destination is
    /// the bucket itself.
    prefix: String,
    region: String,
    /// The read sets this job exported, in the order it reports them. Only the IDS are held
    /// here: each file's bytes are copied out of the store where that one object is
    /// written, so a delivery holds one file at a time rather than a second copy of
    /// everything the job exported.
    read_set_ids: Vec<String>,
}

/// Make every write the clock has already made due, for every read set export job that owes
/// one.
///
/// A job that owes no write — one still in flight, one that exported nothing, one whose
/// objects are already stored — is left exactly as it was found. Nothing here grades a job:
/// the status is what the EXPORT established in this process, and whether the bucket the
/// caller named exists in this assembly is a fact about another service, read the same way
/// [`super::deliver_owed_run_outputs`] reads it.
///
/// The objects are written ONE AT A TIME, each one's bytes copied out of the store just
/// before it is written and dropped after: what this holds at once is one file of one read
/// set, whatever the job exported. A job whose write nothing answered keeps owing it, so the
/// next operation of this slice makes it; an object the store refused is settled, like every
/// other write this service owes a caller's bucket.
///
/// Call it with NO state guard held — it awaits.
pub async fn deliver_owed_read_set_exports<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
) {
    let Some(state) = super::service_state(engine) else {
        return;
    };
    // Settled first, so the jobs this walks are the ones every other reader would report: a
    // completion the clock has already made due owes its write even if nobody read it.
    let owed: Vec<OwedExport> = {
        let mut store = state.lock();
        store.settle(super::now_epoch_millis());
        store
            .read_set_export_jobs
            .values()
            .filter(|job| job.owes_objects())
            .map(owed_export)
            .collect()
    };
    for write in owed {
        let mut answered_every_object = true;
        for read_set_id in &write.read_set_ids {
            let mut index = 0usize;
            loop {
                // The guard is taken to copy ONE file out and dropped before the write
                // awaits, so nothing is held across the call into the service that owns the
                // bucket and nothing accumulates here.
                let object = {
                    let store = state.lock();
                    exported_object(&store, &write.sequence_store_id, read_set_id, index)
                };
                let Some(object) = object else {
                    break;
                };
                index += 1;
                let answered = super::run_outputs::write_objects(
                    callback,
                    &write.region,
                    &write.bucket,
                    &write.prefix,
                    ::std::slice::from_ref(&object),
                    // No checksum algorithm of this service's own: an exported read set
                    // file is an object the SERVICE writes without the caller choosing how
                    // it is protected, so it is stored under the object store's own default
                    // full-object algorithm, which is what a read and a listing of that
                    // object report for it.
                    None,
                )
                .await;
                if answered.is_none() {
                    answered_every_object = false;
                }
            }
        }
        if !answered_every_object {
            continue;
        }
        let mut store = state.lock();
        let key = numeric_id(&write.job_id);
        if let Some(job) = key
            .and_then(|key| store.read_set_export_jobs.get_mut(&key))
            .filter(|job| job.sequence_store_id == write.sequence_store_id)
        {
            job.objects_delivered = true;
        }
    }
}

/// The write `job` owes: the read sets it exported, and where their files go.
///
/// A read set is named here only when the job graded it exported, and the bytes those files
/// hold are read later, one file at a time
/// ([`exported_object`]) — the sequence store's own content, so what lands in the caller's
/// bucket is the read set's data and nothing derived from the request.
///
/// The write is addressed with the Region the job was STARTED in, which is the Region it
/// exports in however long it takes and whoever reads it.
fn owed_export(job: &ReadSetExportJob) -> OwedExport {
    let (bucket, prefix) =
        ::service_common::s3_uri::bucket_and_prefix(&job.destination).unwrap_or_default();
    OwedExport {
        job_id: job.id.clone(),
        sequence_store_id: job.sequence_store_id.clone(),
        bucket,
        prefix,
        region: job.region.clone(),
        read_set_ids: job
            .read_sets
            .iter()
            .filter(|read_set| read_set.status == READ_SET_EXPORT_ITEM_STATUS_FINISHED)
            .map(|read_set| read_set.read_set_id.clone())
            .collect(),
    }
}

/// The object at `index` among the files of one exported read set: the key it goes under
/// beneath the job's destination, and the bytes the store holds for it.
///
/// `None` once that read set has no further file, and for a read set the store no longer
/// holds at all — a read set deleted while its export was being written leaves nothing more
/// to write, rather than an object standing for data this service does not have. The files
/// are in the read set's own key order, so the walk reaches each one exactly once.
fn exported_object(
    store: &ComAmazonawsOmicsOmicsState,
    sequence_store_id: &str,
    read_set_id: &str,
    index: usize,
) -> Option<(String, Vec<u8>)> {
    let read_set = store.read_set(sequence_store_id, read_set_id)?;
    let file = read_set.sources.values().nth(index)?;
    Some((exported_object_key(read_set, file), file.content.clone()))
}

/// The key ONE exported file goes under, BENEATH the job's destination: a directory per
/// read set, then a directory per source member of it, then the file's own name.
///
/// HealthOmics lays an export out so an object can be attributed to the read set and the
/// source member (`source1` / `source2` of a paired-end read set) that produced it: the
/// read set's id, the `ReadSetPartSource` the file is, lower-cased the way this service
/// spells it everywhere a file is addressed, and then the name of the FILE itself
/// ([`exported_file_name`]). So a client that lists the destination prefix reads each
/// object's read set and source straight off its key, and the file it gets back carries the
/// name it had.
///
/// Every segment is read off the read set, never off the export request, so two read sets
/// sharing a name cannot collide and two files of one read set cannot either.
fn exported_object_key(read_set: &ReadSet, file: &ReadSetSource) -> String {
    format!(
        "{}/{}/{}",
        read_set.id,
        file.part_source.to_lowercase(),
        exported_file_name(read_set, file)
    )
}

/// The NAME one exported file is written under, the last segment of its key: the name of
/// the object it was imported from, and the name the store itself addresses it by for a
/// file no import read.
///
/// An imported file keeps the name it arrived under ([`imported_file_name`]) — that name is
/// the only link from the exported object back to the source the import read, and a
/// downstream pipeline reconstructs the original file names from it — while a file a direct
/// upload formed was read from no object, so it is addressed by the name this service
/// derives for it ([`read_set_file_name`]), the same name it carries inside the store.
fn exported_file_name(read_set: &ReadSet, file: &ReadSetSource) -> String {
    if !file.source_file_name.is_empty() {
        return file.source_file_name.clone();
    }
    read_set_file_name(
        &read_set.addressed_as(),
        &file.part_source,
        &read_set.file_type,
        &file.content,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an exported file's key is a directory per read set, then a directory per source
    /// member, then the file's own name — the name of the object it was imported from, and
    /// the name the store addresses it by for a file no import read.
    ///
    /// The rows differ along what the rule generalises over: whether the file was imported
    /// under a name of its own, which `ReadSetPartSource` the file is, whether the read set
    /// carries a name, the source format, and whether the bytes are a gzip stream (which the
    /// store's own extension rule accounts for).
    #[test]
    fn an_exported_file_is_keyed_by_its_read_set_its_source_and_its_own_name() {
        /// One row: the case, the read set's name, the file's part source, the name the
        /// file was imported under, the format, the bytes, and the key the file must be
        /// exported under.
        struct Row {
            case: &'static str,
            name: &'static str,
            part_source: &'static str,
            source_file_name: &'static str,
            file_type: &'static str,
            content: Vec<u8>,
            key: &'static str,
        }
        let gzip = vec![0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00];
        let rows = vec![
            Row {
                case: "an imported FASTQ read set's first mate, under its own file name",
                name: "sample-a",
                part_source: READ_SET_PART_SOURCE1,
                source_file_name: "flowcell9.fastq.gz",
                file_type: FILE_TYPE_FASTQ,
                content: b"@r\nAC\n+\n!!\n".to_vec(),
                key: "3000000001/source1/flowcell9.fastq.gz",
            },
            Row {
                case: "its second mate, under the name that mate was imported as",
                name: "sample-a",
                part_source: READ_SET_PART_SOURCE2,
                source_file_name: "flowcell9_R2.fastq.gz",
                file_type: FILE_TYPE_FASTQ,
                content: b"@r\nAC\n+\n!!\n".to_vec(),
                key: "3000000001/source2/flowcell9_R2.fastq.gz",
            },
            Row {
                case: "an imported read set carrying no name of its own",
                name: "",
                part_source: READ_SET_PART_SOURCE1,
                source_file_name: "run7.bam",
                file_type: "BAM",
                content: b"BAM\x01".to_vec(),
                key: "3000000001/source1/run7.bam",
            },
            Row {
                case: "a named read set a direct upload formed, which no import read",
                name: "sample-a",
                part_source: READ_SET_PART_SOURCE1,
                source_file_name: "",
                file_type: FILE_TYPE_FASTQ,
                content: b"@r\nAC\n+\n!!\n".to_vec(),
                key: "3000000001/source1/sample-a_source1.fastq",
            },
            Row {
                case: "an uploaded read set carrying no name, addressed by its id",
                name: "",
                part_source: READ_SET_PART_SOURCE1,
                source_file_name: "",
                file_type: FILE_TYPE_FASTQ,
                content: b"@r\nAC\n+\n!!\n".to_vec(),
                key: "3000000001/source1/3000000001_source1.fastq",
            },
            Row {
                case: "an uploaded FASTQ held as a gzip stream",
                name: "sample-a",
                part_source: READ_SET_PART_SOURCE2,
                source_file_name: "",
                file_type: FILE_TYPE_FASTQ,
                content: gzip,
                key: "3000000001/source2/sample-a_source2.fastq.gz",
            },
            Row {
                case: "an uploaded aligned format, which carries no gzip suffix",
                name: "sample-a",
                part_source: READ_SET_PART_SOURCE1,
                source_file_name: "",
                file_type: "BAM",
                content: b"BAM\x01".to_vec(),
                key: "3000000001/source1/sample-a_source1.bam",
            },
        ];
        for row in rows {
            let read_set = ReadSet {
                id: "3000000001".to_string(),
                name: row.name.to_string(),
                file_type: row.file_type.to_string(),
                ..Default::default()
            };
            let file = ReadSetSource {
                part_source: row.part_source.to_string(),
                content: row.content.clone(),
                source_file_name: row.source_file_name.to_string(),
                ..Default::default()
            };
            let actual = exported_object_key(&read_set, &file);
            assert_eq!(
                actual, row.key,
                "case {:?}: expected key {:?}, got {actual:?}",
                row.case, row.key
            );
        }
    }

    /// RULE: the name a file was imported under is the last segment of the key the `s3://`
    /// location the import named addresses.
    ///
    /// The rows differ along what the rule generalises over: how deep the key is, whether
    /// the name carries several extensions, whether the location names an object at all, and
    /// the forms that name no file.
    #[test]
    fn an_imported_file_keeps_the_name_the_object_it_was_read_from_carries() {
        let rows: [(&str, &str, &str); 8] = [
            (
                "an object under a prefix",
                "s3://omics-sources/runs/flowcell9.fastq.gz",
                "flowcell9.fastq.gz",
            ),
            (
                "an object at the bucket root",
                "s3://omics-sources/flowcell9.fastq",
                "flowcell9.fastq",
            ),
            (
                "a deeply nested object",
                "s3://omics-sources/2026/03/run7/sample_R1.fastq.gz",
                "sample_R1.fastq.gz",
            ),
            (
                "a name carrying no extension",
                "s3://omics-sources/runs/flowcell9",
                "flowcell9",
            ),
            (
                "a key naming a prefix rather than a file",
                "s3://omics-sources/runs/",
                "",
            ),
            ("a bucket with nothing under it", "s3://omics-sources", ""),
            (
                "a location of another scheme",
                "https://omics-sources/runs/flowcell9.fastq",
                "",
            ),
            ("no location at all", "", ""),
        ];
        for (case, location, expected) in rows {
            let actual = imported_file_name(location);
            assert_eq!(
                actual, expected,
                "case {case:?} ({location}): expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the read sets one export job names are the ids its sources carry, in that
    /// order, each read set ONCE — judged on the numeric id the model's `^[0-9]+$` spells,
    /// so one read set named twice is one entry and one write.
    ///
    /// The rows differ along what the rule generalises over: how many sources there are, the
    /// order they are in, whether a repeat is adjacent or apart, and whether the repeat is
    /// spelled the same way.
    #[test]
    fn one_export_job_names_each_read_set_once() {
        /// One row: the case, the ids the sources carry, and the ids the job holds.
        struct Row {
            case: &'static str,
            sources: &'static [&'static str],
            named: &'static [&'static str],
        }
        let rows = [
            Row {
                case: "no source at all",
                sources: &[],
                named: &[],
            },
            Row {
                case: "one read set",
                sources: &["1000000001"],
                named: &["1000000001"],
            },
            Row {
                case: "several, in the order the request named them",
                sources: &["1000000003", "1000000001", "1000000002"],
                named: &["1000000003", "1000000001", "1000000002"],
            },
            Row {
                case: "a repeat beside itself",
                sources: &["1000000001", "1000000001"],
                named: &["1000000001"],
            },
            Row {
                case: "a repeat apart from itself, which keeps the first position",
                sources: &["1000000001", "1000000002", "1000000001"],
                named: &["1000000001", "1000000002"],
            },
            Row {
                case: "the same read set spelled with a leading zero",
                sources: &["1000000001", "01000000001"],
                named: &["1000000001"],
            },
        ];
        for row in rows {
            let sources: Vec<ExportReadSet> = row
                .sources
                .iter()
                .map(|read_set_id| ExportReadSet {
                    read_set_id: (*read_set_id).to_string(),
                })
                .collect();
            let actual = exported_read_set_ids(&sources);
            assert_eq!(
                actual, row.named,
                "case {:?}: expected {:?}, got {actual:?}",
                row.case, row.named
            );
        }
    }
}
