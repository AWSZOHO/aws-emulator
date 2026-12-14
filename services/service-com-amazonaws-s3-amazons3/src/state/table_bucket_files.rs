// SPDX-License-Identifier: CC0-1.0

//! The FILES of an Amazon S3 Tables table, as a reader of the object store sees
//! them.
//!
//! A table bucket keeps its tables' data and metadata in Amazon S3, under the
//! warehouse location each table reports (`GetTable$warehouseLocation`), and the
//! control plane hands a client the location of the table's current Iceberg
//! metadata document inside it (`GetTableMetadataLocation$metadataLocation`). A
//! client that follows that pointer RESOLVES it here: it reads the object the
//! location names, through this API, and the document it gets back is the
//! table's own description of its data.
//!
//! Which objects stand there is not this service's to decide: S3 Tables owns the
//! tables and their metadata documents, so a read of such an object is answered
//! out of THAT service's store in the shared engine
//! ([`tables_store::ComAmazonawsS3tablesS3tablebucketsState::table_by_warehouse_location`]),
//! rendered exactly as an Iceberg catalog read of the same table renders it.
//! Nothing is copied into this service's records, so a table whose metadata
//! moved — a commit, an `UpdateTableMetadataLocation` — is read at its new
//! location and no longer at the old one, and a table that was dropped answers
//! for nothing at all.
//!
//! Only the FILES are answered for here. A table bucket's CONTROL plane is S3
//! Tables' own — such a bucket is no bucket of this store, so this service lists
//! none of them, holds no configuration or policy for one and creates nothing in
//! one — and every other request addressed to such a name is answered exactly as
//! it was: about a bucket this store does not hold.
//!
//! LOCK ORDER: the reads below take the S3 Tables store and NOT this service's
//! own, so a handler calls one before it takes its own guard — this service
//! locks S3 then S3 Tables, never the other way round
//! ([`super::metadata_table_provisioning`]).

use std::time::SystemTime;

use ::service_com_amazonaws_s3tables_s3tablebuckets::state as tables_store;

/// The suffix the name of a table bucket's storage carries: "Bucket names must
/// not end with the suffix `--table-s3`" is a general purpose bucket naming
/// rule, so a name ending in it is a table bucket's storage and never a general
/// purpose bucket of this store.
const TABLE_BUCKET_SUFFIX: &str = "--table-s3";

/// The media type an Iceberg table metadata document is stored with: the document
/// is JSON, which is what a reader handed the object has to parse it as.
const METADATA_DOCUMENT_CONTENT_TYPE: &str = "application/json";

/// The permission a READ of a table's data takes, as S3 Tables names the action
/// ("Actions, resources, and condition keys for Amazon S3 Tables" publishes
/// `s3tables:GetTableData` as the permission to read a table's data): the files
/// below are that data and its description, so a caller the policies in force do
/// not allow that action is refused rather than handed them.
const TABLE_DATA_READ_OPERATION: &str = "GetTableData";

/// One file of a table, as a read of the object store answers for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableFile {
    /// The bytes the object holds.
    pub body: Vec<u8>,
    /// The media type they are stored under.
    pub content_type: String,
    /// When the table this file describes last changed, which is when the file
    /// was written.
    pub last_modified: SystemTime,
    /// The entity tag of those bytes, computed the way this service computes the
    /// tag of any other object ([`super::object_etag`]).
    pub etag: String,
}

/// What a read addressed to a table bucket's storage is answered with: the file,
/// or the sentence a caller who may not read it is refused with.
pub type ReadTableFile = Result<TableFile, String>;

/// The file the object `key` of the bucket `bucket` holds, for the caller of
/// `ctx` — and `None` for an address that is not a file of a table standing in a
/// table bucket's storage, which the handler answers about as it answers about
/// any bucket or key this store does not hold.
///
/// WHO is asking is decided before any byte of the file is answered, because a
/// table bucket's storage is never public: a request presenting no credential at
/// all speaks for nobody and is refused, and a request that presents one is
/// authorized by the service that OWNS the table, against the permission a read
/// of a table's data takes and the policies in force on that table and on the
/// table bucket holding it
/// ([`tables_store::authorization::refusal`]). The refusal is a sentence the
/// handler answers on its own access-denied channel.
///
/// Call it with the handler's `&*self.engine`, BEFORE this service's own store is
/// locked (see the lock order in the module docs).
pub fn read_table_file<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    bucket: &str,
    key: &str,
) -> Option<ReadTableFile> {
    if !bucket.ends_with(TABLE_BUCKET_SUFFIX) {
        return None;
    }
    let warehouse_location = format!("s3://{bucket}");
    let addressed = format!("{warehouse_location}/{key}");
    let tables = tables_store::service_state(engine)?;
    let held = {
        let mut store = tables.lock();
        // What the CLOCK already owed the tables is materialised first: a
        // migration that reached success committed its data into the table it
        // created at that instant, whether or not anybody asked, and the file
        // this read answers for is where that commit left the table.
        store.advance_migrations_due(SystemTime::now());
        let table = store.table_by_warehouse_location(&warehouse_location)?;
        // The one file of the table this service can answer for: the metadata
        // document the table is CURRENTLY described by. A location the table's
        // metadata no longer stands at names a file that is not there any more,
        // and a table nothing has written a metadata document for has no file at
        // all.
        if table.metadata_location.as_deref() != Some(addressed.as_str()) {
            return None;
        }
        let document = table.iceberg.as_ref()?.document();
        let body = ::serde_json::to_vec(&document).ok()?;
        HeldFile {
            table_arn: table.table_arn.clone(),
            policies: table
                .policy
                .clone()
                .into_iter()
                .chain(bucket_policy(&store, table))
                .collect(),
            file: TableFile {
                etag: super::object_etag(&body),
                content_type: METADATA_DOCUMENT_CONTENT_TYPE.to_string(),
                last_modified: table.last_changed_at(),
                body,
            },
        }
    };
    // Asked with NO store guard of either service held, as that decision
    // requires: it reads the calling principal and the documents in force on it
    // out of the STS and IAM stores.
    if super::request_is_anonymous(ctx.parts()) {
        return Some(Err(super::ACCESS_DENIED_MESSAGE.to_string()));
    }
    if let Some(message) = tables_store::authorization::refusal(
        engine,
        ctx,
        TABLE_DATA_READ_OPERATION,
        &held.table_arn,
        &held.policies,
    ) {
        return Some(Err(message));
    }
    Some(Ok(held.file))
}

/// The resource-based document in force on the table bucket that holds `table`,
/// when it carries one: a table's permission is decided against its own policy
/// and the policy of the bucket holding it together, which is the pair every
/// operation of that service decides on.
fn bucket_policy(
    store: &tables_store::ComAmazonawsS3tablesS3tablebucketsState,
    table: &tables_store::Table,
) -> Option<String> {
    store
        .table_buckets
        .values()
        .find(|bucket| bucket.bucket_id == table.table_bucket_id)
        .and_then(|bucket| bucket.policy.clone())
}

/// The table and the file a read resolved, held while the guard is given up so
/// the authorization decision below is taken with no store locked.
struct HeldFile {
    table_arn: String,
    policies: Vec<String>,
    file: TableFile,
}
