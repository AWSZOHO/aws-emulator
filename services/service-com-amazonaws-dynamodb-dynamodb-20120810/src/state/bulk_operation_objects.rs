// SPDX-License-Identifier: CC0-1.0

//! The OUTPUT objects one bulk operation writes into the destination its request named, and
//! the write of them into Amazon S3's own store.
//!
//! "The name of the Amazon S3 bucket where DynamoDB writes output records"
//! (`OutputS3Configuration$S3Bucket`), under "an optional key prefix under which DynamoDB
//! writes the output records" (`$S3KeyPrefix`): a bulk operation REPORTS what its task made
//! of each input record into that location, so a client that drives a load and then reads
//! its result — list the operation's output prefix, read the manifest, read the data files
//! it names — finds the objects there. They are Amazon S3's resources, so they exist only if
//! that service really holds them, which is why they are recorded through its own store on
//! this same engine, exactly as a table export's objects are
//! ([`write_exported_objects`]).
//!
//! WHAT IS WRITTEN. One manifest per operation ([`BULK_OPERATION_MANIFEST_NAME`]), naming
//! the data files the task wrote, and one data file per kind of output the request ASKED for
//! ([`OutputS3Configuration$OutputType`], "include one or both values") that the task has
//! records of. An operation whose every record landed therefore leaves the manifest alone,
//! naming no data file: that is what says the task produced no per-record output, and it is
//! the one object such an operation's output prefix holds. Nothing is synthesised — each
//! output record is one input record the task really could not apply, named by the source
//! object and the ordinal inside it the task read it from
//! ([`ImportItemError`]), beside the sentence this service states for the defect.
//!
//! WHERE THEY GO: `<S3KeyPrefix>/AWSDynamoDB/BulkOperation/<account>:<operationId>/`
//! ([`bulk_operation_output_prefix`]) — the folder DynamoDB writes its bulk-operation output
//! under, with the operation's own id below it, which is what keeps two operations reporting
//! into one bucket apart.

use ::service_com_amazonaws_s3_amazons3::state::ObjectEncryption;

use super::*;

/// The folder a bulk operation's output objects live under, below the one every DynamoDB
/// task writes into ([`EXPORT_OBJECT_FOLDER`]): the operations of this surface report
/// together, under a folder of their own.
pub const BULK_OPERATION_OBJECT_FOLDER: &str = "BulkOperation";

/// The manifest every bulk operation that RAN leaves in its output location: the object a
/// consumer reads to find the data files the task wrote, named the way every DynamoDB task's
/// manifest of data files is.
pub const BULK_OPERATION_MANIFEST_NAME: &str = "manifest-files.json";

/// The `OutputType` under which a bulk operation reports the input records its task could
/// not apply: "reports input records or input objects that DynamoDB couldn't process. This
/// includes malformed input and item validation failures"
/// (`OutputS3Configuration$OutputType`).
pub const OUTPUT_TYPE_ERROR: &str = "ERROR";

/// The `OutputType` under which it reports "the attempted item and, when present, the
/// existing item for a write whose condition expression evaluates to false" (the same
/// member): a bulk put carries no condition expression of any kind
/// (`smithy_query(query="closure", operation="StartBulkPutItems")`), so no write it makes can
/// fail one and the task has no record of this kind to report — a request that asks for it
/// gets the manifest and no data file for it.
pub const OUTPUT_TYPE_CONDITION_CHECK_FAILURE: &str = "CONDITION_CHECK_FAILURE";

/// What a record of ONE input record the task could not apply names itself, under the member
/// an output record's kind is reported by.
const ITEM_OUTPUT_EVENT: &str = "ITEM_BULK_PUT_ERROR";

/// The `FailureCode` of a bulk operation whose output the object store could not hold —
/// this emulator's own store running out rather than anything the request got wrong, so the
/// message says so, the way the export surface words the same exhaustion
/// ([`EXPORT_FAILURE_WRITE_REFUSED`]).
pub const BULK_OPERATION_OUTPUT_REFUSED_MESSAGE: &str =
    "This emulator's object store could not hold the bulk operation's output objects";

/// One bulk operation's own id: the last segment of its ARN
/// ([`new_bulk_operation_arn`]), which is what names the folder its output is written under.
pub fn bulk_operation_id(arn: &str) -> &str {
    arn.rsplit('/').next().unwrap_or(arn)
}

/// The path every output object of one bulk operation is written under:
/// `<S3KeyPrefix>/AWSDynamoDB/BulkOperation/<account>:<operationId>/`, and the same path
/// without a leading prefix for a request that named none — "an optional key prefix under
/// which DynamoDB writes the output records" (`OutputS3Configuration$S3KeyPrefix`), with the
/// account the operation belongs to and the operation's own id below it.
pub fn bulk_operation_output_prefix(s3_key_prefix: Option<&str>, operation_id: &str) -> String {
    let folder = format!(
        "{EXPORT_OBJECT_FOLDER}/{BULK_OPERATION_OBJECT_FOLDER}/{}:{operation_id}/",
        ::engine::emulator_account_id()
    );
    match s3_key_prefix.map(|prefix| prefix.trim_matches('/')) {
        Some(prefix) if !prefix.is_empty() => format!("{prefix}/{folder}"),
        _ => folder,
    }
}

/// The objects `operation` writes for what its task made of its input, in the order they are
/// written: a data file per kind of output the request asked for and the task has records of,
/// then the manifest naming them.
///
/// `dropped` are the input records the task read and could not apply, with the reason each
/// was dropped ([`ImportItemError`]) — empty for a task that applied every record it read,
/// which still writes the manifest, naming no data file.
///
/// `encryption` is what the destination seals these objects with: the ENTITY TAG the manifest
/// reports for a data file is the tag the object store records for an object sealed that way,
/// so what a consumer reads out of the manifest is the tag Amazon S3 answers for that very
/// object.
pub fn bulk_operation_output_objects(
    operation: &BulkOperation,
    dropped: &[ImportItemError],
    encryption: &ObjectEncryption,
) -> Vec<ExportedObject> {
    let operation_id = bulk_operation_id(&operation.arn);
    let prefix = bulk_operation_output_prefix(
        operation.output_s3_configuration.s3_key_prefix.as_deref(),
        operation_id,
    );
    let mut objects: Vec<ExportedObject> = Vec::new();
    let mut manifest = String::new();
    // One data file per kind of output the request asked for, in the order it asked for
    // them, and none for a kind the task has no record of.
    for output_type in &operation.output_s3_configuration.output_type {
        let records = reported_records(operation, dropped, output_type);
        if records.is_empty() {
            continue;
        }
        let key = format!(
            "{prefix}data/{operation_id}-{}.json",
            output_type.to_ascii_lowercase()
        );
        let body = records.join("\n").into_bytes();
        manifest.push_str(&manifest_line(
            output_type,
            records.len(),
            &key,
            &body,
            encryption,
        ));
        objects.push(ExportedObject { key, body });
    }
    objects.push(ExportedObject {
        key: format!("{prefix}{BULK_OPERATION_MANIFEST_NAME}"),
        body: manifest.into_bytes(),
    });
    objects
}

/// The output records of ONE kind, each rendered as the data file carries it.
///
/// The records the task has are the input records it could not apply, which is exactly what
/// the `ERROR` output reports. No write a bulk put makes evaluates a condition expression, so
/// the other kind has no record to report ([`OUTPUT_TYPE_CONDITION_CHECK_FAILURE`]), and a
/// kind the model does not declare has none either — `OutputType` is a modelled enum, so no
/// other value reaches here.
fn reported_records(
    operation: &BulkOperation,
    dropped: &[ImportItemError],
    output_type: &str,
) -> Vec<String> {
    if output_type != OUTPUT_TYPE_ERROR {
        return Vec::new();
    }
    dropped
        .iter()
        .map(|record| output_record(operation, record))
        .collect()
}

/// One output record as the data file carries it: the JSON object on a single line, which is
/// how a consumer reads one record of the file.
///
/// What it names is WHERE the input record came from — the source object and its ordinal
/// inside it ([`ImportRecordLocation`]) — and the sentence this service states for the defect
/// it was dropped for, under the names this service reports a dropped record's facts by
/// ([`super::import_logs`], the same record an import leaves in its error log). Rendered by
/// the JSON writer, so a value the REQUEST supplied — a source object's key, an attribute
/// name inside a reason — is escaped and cannot shape the record it sits in.
fn output_record(operation: &BulkOperation, dropped: &ImportItemError) -> String {
    let mut record = ::serde_json::Map::new();
    record.insert("eventType".to_string(), ITEM_OUTPUT_EVENT.into());
    record.insert(
        "bulkOperationArn".to_string(),
        operation.arn.clone().into(),
    );
    record.insert("tableName".to_string(), operation.table_name.clone().into());
    record.insert(
        "tableArn".to_string(),
        table_arn(&operation.region, &operation.table_name).into(),
    );
    let mut pointer = ::serde_json::Map::new();
    pointer.insert(
        "s3Bucket".to_string(),
        operation.input_s3_configuration.s3_bucket.clone().into(),
    );
    pointer.insert(
        "s3Key".to_string(),
        dropped.location.s3_key.to_string().into(),
    );
    if let Some(index) = dropped.location.record_index {
        pointer.insert("recordIndex".to_string(), index.into());
    }
    record.insert(
        "itemS3Pointer".to_string(),
        ::serde_json::Value::Object(pointer),
    );
    record.insert("errorMessage".to_string(), dropped.reason.clone().into());
    ::serde_json::Value::Object(record).to_string()
}

/// The manifest's line for ONE data file: the kind of output it carries, how many records it
/// holds, its digest, the entity tag the object store records for it and its key — the same
/// members a DynamoDB task's manifest of data files names each file by.
fn manifest_line(
    output_type: &str,
    records: usize,
    key: &str,
    body: &[u8],
    encryption: &ObjectEncryption,
) -> String {
    // The tag the stored object carries, which is the digest of its bytes only for an object
    // stored unencrypted or under SSE-S3: one sealed with a key answers a tag that is not
    // that digest, and the manifest reports the tag of the object the bucket really holds.
    let etag = ::service_com_amazonaws_s3_amazons3::state::stored_object_etag(
        &::service_com_amazonaws_s3_amazons3::state::object_etag(body),
        encryption,
    );
    format!(
        "{}\n",
        ::serde_json::json!({
            "outputType": output_type,
            "itemCount": records,
            "md5Checksum": ::service_com_amazonaws_s3_amazons3::state::content_md5(body),
            "etag": ::service_com_amazonaws_s3_amazons3::state::unquoted_etag(&etag),
            "dataFileS3Key": key,
        })
    )
}

/// Write `operation`'s output objects into the destination it names, or answer WHY its task
/// could not: the failure such an operation reports as its own.
///
/// The three refusals are the ones an export's write into the same store reports, because
/// they are the same write: a destination the request named no bucket for has nowhere to
/// report into (`None` — the operation reports no failure for a location it was not given);
/// one the object store holds no bucket under cannot be written to at all
/// ([`IMPORT_FAILURE_NO_SUCH_BUCKET`]); a write the policies in force refuse is one the task
/// does not make ([`export_write_denial`], decided with the CALLER's own permissions, since
/// the task writes with them); and a store that would not hold the objects is this emulator's
/// own exhaustion ([`BULK_OPERATION_OUTPUT_REFUSED_MESSAGE`]).
///
/// LOCKING: call it with NO store guard held — it takes the object store's own guard, and
/// asks KMS for the key an SSE-KMS destination seals with.
pub fn write_bulk_operation_output<Eng: Send + Sync + 'static>(
    engine: &Eng,
    caller: &authorization::Caller,
    operation: &BulkOperation,
    dropped: &[ImportItemError],
) -> Option<ImportFailure> {
    let destination = &operation.output_s3_configuration;
    let bucket = destination.s3_bucket.clone()?;
    // WHAT THE DESTINATION SEALS these objects with: "the server-side encryption algorithm
    // for the output objects" (`$S3SseAlgorithm`) and the key named beside it
    // (`$S3SseKmsKeyId`), resolved against that bucket's own default encryption configuration
    // and against KMS — the one resolution every write this service makes into that store
    // settles by. Settled BEFORE the objects are rendered, because the entity tag the
    // manifest reports is the tag the store records for an object sealed this way.
    let encryption = match destination_object_encryption(
        engine,
        &operation.region,
        &bucket,
        destination.s3_sse_algorithm.as_deref(),
        destination.s3_sse_kms_key_id.as_deref(),
    ) {
        Ok(encryption) => encryption,
        Err(refused) => return Some(reported_failure(refused)),
    };
    let objects = bulk_operation_output_objects(operation, dropped, &encryption);
    if let Some(denied) = export_write_denial(engine, caller, &bucket, &objects) {
        return Some(reported_failure(denied));
    }
    match write_exported_objects(engine, &bucket, &objects, &encryption) {
        Some(written) if written.objects == objects.len() => None,
        Some(_) => Some(ImportFailure {
            code: EXPORT_FAILURE_WRITE_REFUSED.to_string(),
            message: BULK_OPERATION_OUTPUT_REFUSED_MESSAGE.to_string(),
        }),
        None => Some(ImportFailure {
            code: IMPORT_FAILURE_NO_SUCH_BUCKET.to_string(),
            message: IMPORT_FAILURE_NO_SUCH_BUCKET_MESSAGE.to_string(),
        }),
    }
}

/// One S3-side failure as a BULK OPERATION reports it: the two surfaces record the same
/// `FailureCode` and `FailureMessage` pair, so the reason the object store or the policies in
/// force gave is carried across unchanged rather than re-worded.
fn reported_failure(failure: ExportFailure) -> ImportFailure {
    ImportFailure {
        code: failure.code,
        message: failure.message,
    }
}
