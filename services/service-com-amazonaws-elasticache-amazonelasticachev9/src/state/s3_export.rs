// SPDX-License-Identifier: CC0-1.0

//! The ONE seam this crate exports a serverless cache snapshot into Amazon S3
//! through.
//!
//! `ExportServerlessCacheSnapshot` "provides the functionality to export the
//! serverless cache snapshot data to Amazon S3", and what lands there is a SET of
//! objects, not one: an export materialises its artifacts under a key prefix
//! named after the snapshot — one numbered RDB file per shard of the data set it
//! captured ([`exported_shard_key`], "a Valkey or Redis OSS RDB snapshot file
//! stored in Amazon S3", `CreateCacheClusterMessage$SnapshotArns`) and beside
//! them the companion document that describes what was exported
//! ([`exported_config_key`]). A client that drives the export then enumerates the
//! bucket under that prefix, reads the companion document to learn how many
//! shards there are and pulls each numbered file in turn, so the prefix, the
//! four-digit shard ordinal and the companion document are the layout and not
//! decoration.
//!
//! So the export is an object WRITE, and it is performed where objects live:
//! Amazon S3 is the service that owns buckets and objects, so this module asks it
//! rather than recording a claim here that the object store would not answer for.
//!
//! Amazon S3 is reached the way the rest of this crate reaches another emulated
//! service ([`super::kms_key`], [`super::ec2_client`]): the AWS SDK driven over
//! the operation callback's in-process transport
//! ([`smithy_server_runtime::OperationContext::callback`]), through the ONE
//! construction of that client this tree keeps
//! ([`::service_common::s3_client`]), so no socket is opened, no host name is
//! resolved and nothing leaves this process. The destination is this emulator's
//! OWN object store and nothing else: the only caller-supplied values that reach
//! the client are the bucket NAME and the signing Region, and the Region is
//! narrowed to a Region LABEL ([`::service_common::arn::region_label`]) before it
//! can reach the endpoint URL's authority. The credentials are the callback's,
//! which sign that in-process hop and never appear in a response.
//!
//! An export is refused rather than reported over nothing: a bucket the object
//! store will not take the object into, and a bucket it holds in another Region
//! ("The Amazon S3 bucket must also be in same region as the snapshot",
//! `ExportServerlessCacheSnapshotRequest$S3BucketName`), both end as
//! [`ExportRefusal`] and never as a success — a caller told its snapshot was
//! exported must find the object in the bucket it named.

/// The Region a bucket lives in when `GetBucketLocation` reports no constraint
/// for it: "Buckets in Region us-east-1 have a LocationConstraint of null"
/// (`GetBucketLocationOutput$LocationConstraint`), which is why that Region is
/// not one of the values `BucketLocationConstraint` carries.
const UNCONSTRAINED_BUCKET_REGION: &str = "us-east-1";

/// The magic every RDB file opens with, and the file-format version that follows
/// it: `REDIS` then four version digits.
const RDB_MAGIC: &str = "REDIS";

/// The RDB file-format version an exported snapshot carries. Version 11 is the
/// one the Valkey and Redis OSS 7 engines this service offers
/// ([`super::engine_versions`]) write their snapshot files in.
const RDB_VERSION: &str = "0011";

/// The RDB opcode that ends the key space: everything after it is the file's
/// trailing checksum.
const RDB_OPCODE_EOF: u8 = 0xFF;

/// The trailing checksum of an RDB file written with checksums off, which is
/// eight zero bytes — the encoding that tells a loader there is no checksum to
/// verify rather than offering one that was never computed.
const RDB_CHECKSUM_DISABLED: [u8; 8] = [0; 8];

/// Why ElastiCache cannot export a snapshot into the bucket a request named.
///
/// Both kinds are grounded in what the object store ANSWERED, and both lift
/// into `InvalidParameterValueException` ("the value for a parameter is
/// invalid") at the operation, which is the only bad-parameter failure the
/// export models.
#[derive(Debug, Clone)]
pub enum ExportRefusal {
    /// The object store holds the bucket in the Region named here, which is not
    /// the one the snapshot lives in.
    CrossRegion(String),
    /// The object store would not take the export into the bucket: it holds no
    /// such bucket, it refused the write, or there is no object store beside
    /// this service to write into at all.
    NotWritable,
}

/// How many digits a shard's ordinal is written with in the name of the RDB file
/// that shard is exported as, zero-padded: `-0001` for the first shard. It is the
/// same width this service numbers a replication group's node groups (shards) in,
/// so a shard-aware client reads one ordinal format across the API and the
/// artifacts.
const SHARD_ORDINAL_DIGITS: usize = 4;

/// The key PREFIX every artifact of the export of `snapshot_name` is written
/// under: a folder named after the snapshot, so the whole artifact set of one
/// export is enumerated by listing the bucket under this one prefix and nothing
/// of another export is mixed into it.
#[must_use]
pub fn exported_prefix(snapshot_name: &str) -> String {
    format!("{snapshot_name}/")
}

/// The S3 key the data of shard `ordinal` (1-based) is written under: the
/// snapshot's prefix, then the snapshot's own (stored, lowercased) name with that
/// shard's zero-padded ordinal, as the RDB file an exported shard is ("Example of
/// an Amazon S3 ARN: `arn:aws:s3:::my_bucket/snapshot1.rdb`").
#[must_use]
pub fn exported_shard_key(snapshot_name: &str, ordinal: usize) -> String {
    format!(
        "{prefix}{snapshot_name}-{ordinal:0width$}.rdb",
        prefix = exported_prefix(snapshot_name),
        width = SHARD_ORDINAL_DIGITS,
    )
}

/// The S3 key the companion document of the export of `snapshot_name` is written
/// under: the snapshot's prefix, then its name with the `-config.json` suffix.
/// This is the object a client reads FIRST — it is what states how many numbered
/// shard files there are to pull.
#[must_use]
pub fn exported_config_key(snapshot_name: &str) -> String {
    format!(
        "{prefix}{snapshot_name}-config.json",
        prefix = exported_prefix(snapshot_name)
    )
}

/// What an export of ONE serverless cache snapshot materialises, read off the
/// stored snapshot record ([`super::ServerlessCacheSnapshotRecord::exported`]) —
/// so the artifact set describes the snapshot this service persists and nothing
/// a request said about it.
#[derive(Debug, Clone)]
pub struct ExportedSnapshot {
    /// The snapshot's stored (lowercased) name, which names the key prefix and
    /// every object under it.
    pub name: String,
    /// The snapshot's own ARN.
    pub arn: String,
    /// The `ServerlessCacheConfiguration` the snapshot reports: the source
    /// cache's name, engine and major engine version.
    pub serverless_cache_name: String,
    pub engine: String,
    pub major_engine_version: String,
    /// "The date and time that the source serverless cache's metadata and cache
    /// data set was obtained for the snapshot."
    pub created_at: ::std::time::SystemTime,
    /// "The total size of a serverless cache snapshot, in bytes", as the stored
    /// snapshot reports it.
    pub bytes_used_for_cache: u64,
    /// The data sets to write out, ONE PER SHARD of the captured data set, in
    /// shard order: the data set at index `i` is written as the file numbered
    /// `i + 1`. The number of files is therefore the number of shards there is
    /// data for, not a figure written into the key template.
    pub shard_data_sets: Vec<Vec<u8>>,
}

impl ExportedSnapshot {
    /// The keys this export writes, in the order they are written: one numbered
    /// RDB file per shard, then the companion document.
    #[must_use]
    pub fn keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.shard_keys();
        keys.push(exported_config_key(&self.name));
        keys
    }

    /// The keys of the numbered RDB files alone, in shard order.
    #[must_use]
    pub fn shard_keys(&self) -> Vec<String> {
        (1..=self.shard_data_sets.len())
            .map(|ordinal| exported_shard_key(&self.name, ordinal))
            .collect()
    }

    /// The bytes of the companion document: what was exported, stated in the
    /// members this API publishes the snapshot under, plus the numbered files the
    /// data itself is in — which is what a client reads this document for.
    #[must_use]
    pub fn config_document(&self) -> Vec<u8> {
        let created_at = ::aws_smithy_types::DateTime::from(self.created_at)
            .fmt(::aws_smithy_types::date_time::Format::DateTime)
            .unwrap_or_default();
        let shards: Vec<::serde_json::Value> = self
            .shard_keys()
            .into_iter()
            .enumerate()
            .map(|(index, key)| {
                ::serde_json::json!({
                    "ShardId": format!(
                        "{ordinal:0width$}",
                        ordinal = index + 1,
                        width = SHARD_ORDINAL_DIGITS,
                    ),
                    "ObjectKey": key,
                })
            })
            .collect();
        let document = ::serde_json::json!({
            "ServerlessCacheSnapshotName": self.name,
            "ARN": self.arn,
            "CreateTime": created_at,
            "BytesUsedForCache": self.bytes_used_for_cache.to_string(),
            "ServerlessCacheConfiguration": {
                "ServerlessCacheName": self.serverless_cache_name,
                "Engine": self.engine,
                "MajorEngineVersion": self.major_engine_version,
            },
            "NumShards": self.shard_data_sets.len(),
            "Shards": shards,
        });
        let mut bytes = ::serde_json::to_vec_pretty(&document).unwrap_or_default();
        bytes.push(b'\n');
        bytes
    }
}

/// The bytes of a serverless cache snapshot's exported data set.
///
/// An RDB file of an EMPTY key space: the magic, the file-format version, the
/// end-of-key-space opcode and the no-checksum trailer, with no key between
/// them. A snapshot does hold the source cache's data set
/// ([`super::ServerlessCacheSnapshotRecord::data`], whose size it reports as
/// `BytesUsedForCache`), but this emulator writes no RDB ENCODING of a key, so
/// the file states an empty key space rather than one whose framing claims keys
/// the bytes do not carry.
#[must_use]
pub fn exported_data_set() -> Vec<u8> {
    let mut file = Vec::with_capacity(
        RDB_MAGIC.len() + RDB_VERSION.len() + 1 + RDB_CHECKSUM_DISABLED.len(),
    );
    file.extend_from_slice(RDB_MAGIC.as_bytes());
    file.extend_from_slice(RDB_VERSION.as_bytes());
    file.push(RDB_OPCODE_EOF);
    file.extend_from_slice(&RDB_CHECKSUM_DISABLED);
    file
}

/// Export `snapshot` into `bucket`, by writing its artifact set there: one
/// numbered RDB file per shard of the captured data set
/// ([`exported_shard_key`]), then the companion document that describes them
/// ([`exported_config_key`]), all under the snapshot's own key prefix.
///
/// `region` is the request's own signing Region, which is where the snapshot
/// lives and therefore the Region the bucket has to be in. Answers `Ok` only
/// when the object store took EVERY object, so the operation reports an export
/// exactly when the whole set is there to find.
pub async fn export(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
    snapshot: &ExportedSnapshot,
) -> Result<(), ExportRefusal> {
    // A Region that is not a Region LABEL would re-point the authority of the
    // endpoint URL below, so nothing is asked and nothing is written for it.
    let Some(region) = ::service_common::arn::region_label(region) else {
        return Err(ExportRefusal::NotWritable);
    };
    let client = s3_client(ctx, region);

    // WHERE the bucket lives is a question the object store ANSWERS, and its
    // answer also settles whether there is a bucket at all: a bucket it does not
    // hold takes no export.
    match client.get_bucket_location().bucket(bucket).send().await {
        Ok(answer) => {
            let bucket_region = answer
                .location_constraint()
                .map(|constraint| constraint.as_str().to_string())
                .filter(|constraint| !constraint.is_empty())
                .unwrap_or_else(|| UNCONSTRAINED_BUCKET_REGION.to_string());
            if bucket_region != region {
                return Err(ExportRefusal::CrossRegion(bucket_region));
            }
        }
        Err(error) => {
            // The caller's own value is rendered in its escaped `Debug` form, so
            // a bucket name carrying a newline cannot forge a log line.
            ::tracing::debug!(
                bucket = ?bucket,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "Amazon S3 did not report a bucket for this export's destination"
            );
            return Err(ExportRefusal::NotWritable);
        }
    }

    // The artifact set: every shard's numbered file, and then the companion
    // document — which is written LAST, so a client that found it can rely on
    // the files it names being there already.
    let mut artifacts: Vec<(String, Vec<u8>)> = snapshot
        .shard_keys()
        .into_iter()
        .zip(snapshot.shard_data_sets.iter().cloned())
        .collect();
    artifacts.push((
        exported_config_key(&snapshot.name),
        snapshot.config_document(),
    ));

    for (key, body) in artifacts {
        client
            .put_object()
            .bucket(bucket)
            .key(&key)
            .body(::aws_sdk_s3::primitives::ByteStream::from(body))
            .send()
            .await
            .map_err(|error| {
                ::tracing::debug!(
                    bucket = ?bucket,
                    key = ?key,
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "Amazon S3 did not take an artifact of the exported serverless cache snapshot"
                );
                ExportRefusal::NotWritable
            })?;
    }
    Ok(())
}

/// What `InvalidParameterValueException` carries for a bucket ElastiCache cannot
/// write the export into: ElastiCache states the permission the destination
/// bucket has to grant it, naming the bucket the request named.
#[must_use]
pub fn bucket_not_writable_message(bucket: &str) -> String {
    format!("ElastiCache has not been granted WRITE permissions {bucket} on the S3 Bucket.")
}

/// What it carries for a bucket that lives outside the snapshot's Region: the
/// bucket, the Region the object store holds it in, the Region the snapshot is
/// in, and then the rule itself — "The Amazon S3 bucket must also be in same
/// region as the snapshot" (`ExportServerlessCacheSnapshotRequest$S3BucketName`).
#[must_use]
pub fn cross_region_bucket_message(
    bucket: &str,
    bucket_region: &str,
    snapshot_region: &str,
) -> String {
    format!(
        "The S3 bucket {bucket} is in region {bucket_region}, which is not the region of the \
         snapshot ({snapshot_region}). The S3 bucket must be in the same region as the snapshot."
    )
}

/// An Amazon S3 client over the in-process callback into this same emulator,
/// built by the ONE construction of it this tree keeps
/// ([`::service_common::s3_client`]) rather than a copy configured here.
fn s3_client(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> ::aws_sdk_s3::Client {
    ::service_common::s3_client::s3_client(ctx.callback(), region)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One snapshot the layout is read for: the snapshot's stored name and how
    /// many shards' data the export writes out.
    const LAYOUTS: &[(&str, &str, usize)] = &[
        ("a plain name, one shard", "a-serverless-snapshot", 1),
        ("a single-character name", "x", 1),
        ("a name with digits in it", "ecsls-bk-76805108", 1),
        (
            "a name with repeated hyphens, two shards",
            "serverless--snapshot--two",
            2,
        ),
        (
            "a 63-character name, twelve shards",
            "a-serverless-cache-snapshot-name-of-sixty-three-characters-long",
            12,
        ),
        ("more shards than the ordinal has digits", "wide", 10_000),
    ];

    /// An exported snapshot of `name` holding `shards` shards' worth of data, with
    /// the rest of the description fixed: only the name and the shard count move
    /// the layout.
    fn exported(name: &str, shards: usize) -> ExportedSnapshot {
        ExportedSnapshot {
            name: name.to_string(),
            arn: format!("arn:aws:elasticache:us-west-2:000000000000:serverlesscachesnapshot:{name}"),
            serverless_cache_name: "a-serverless-cache".to_string(),
            engine: "valkey".to_string(),
            major_engine_version: "8".to_string(),
            created_at: ::std::time::UNIX_EPOCH + ::std::time::Duration::from_secs(1_700_000_000),
            bytes_used_for_cache: 0,
            shard_data_sets: (0..shards).map(|_| exported_data_set()).collect(),
        }
    }

    /// RULE: an export lays its artifacts out under a prefix named after the
    /// snapshot — one zero-padded, 1-based numbered RDB file per shard of the
    /// captured data set, plus the one companion document — so the whole set is
    /// enumerated under that prefix and nothing is written at the bucket root.
    #[test]
    fn the_artifact_set_is_the_prefixed_shard_files_and_the_companion_document() {
        for (case, name, shards) in LAYOUTS {
            let snapshot = exported(name, *shards);
            let keys = snapshot.keys();
            assert_eq!(
                keys.len(),
                shards + 1,
                "case {case:?}: expected {} key(s) for {shards} shard(s), got {keys:?}",
                shards + 1
            );
            let prefix = exported_prefix(name);
            assert_eq!(
                prefix,
                format!("{name}/"),
                "case {case:?}: expected the prefix {name:?}/, got {prefix:?}"
            );
            for key in &keys {
                assert!(
                    key.starts_with(&prefix),
                    "case {case:?}: every artifact must sit under {prefix:?}, got {key:?}"
                );
            }
            // The numbered files: 1-based, zero-padded to four digits, and padded
            // no further once the ordinal itself is wider than four digits.
            for (index, key) in keys[..*shards].iter().enumerate() {
                let ordinal = index + 1;
                let expected = format!("{name}/{name}-{ordinal:04}.rdb");
                assert_eq!(
                    key, &expected,
                    "case {case:?}: expected shard {ordinal} at {expected:?}, got {key:?}"
                );
            }
            // ... and the companion document last, so a client that found it can
            // rely on the files it names.
            let config = keys.last().expect("the artifact set is never empty");
            assert_eq!(
                config,
                &format!("{name}/{name}-config.json"),
                "case {case:?}: expected the companion document, got {config:?}"
            );
            assert_eq!(
                config,
                &exported_config_key(name),
                "case {case:?}: the companion document's key must be the one key template gives it"
            );
        }
    }

    /// RULE: the companion document states what was exported — the snapshot this
    /// service persists and the numbered files its data is in — so a client reads
    /// the shard count out of it rather than guessing at keys.
    #[test]
    fn the_companion_document_describes_the_snapshot_and_names_every_shard_file() {
        for (case, name, shards) in LAYOUTS {
            let snapshot = exported(name, *shards);
            let document: ::serde_json::Value =
                ::serde_json::from_slice(&snapshot.config_document()).unwrap_or_else(|error| {
                    panic!("case {case:?}: the companion document is JSON: {error}")
                });
            assert_eq!(
                document["ServerlessCacheSnapshotName"].as_str(),
                Some(*name),
                "case {case:?}: expected the snapshot's name, got {:?}",
                document["ServerlessCacheSnapshotName"]
            );
            assert_eq!(
                document["ARN"].as_str(),
                Some(snapshot.arn.as_str()),
                "case {case:?}: expected the snapshot's ARN, got {:?}",
                document["ARN"]
            );
            assert_eq!(
                document["CreateTime"].as_str(),
                Some("2023-11-14T22:13:20Z"),
                "case {case:?}: expected the instant the data set was obtained, got {:?}",
                document["CreateTime"]
            );
            assert_eq!(
                document["ServerlessCacheConfiguration"]["Engine"].as_str(),
                Some("valkey"),
                "case {case:?}: expected the source cache's engine, got {:?}",
                document["ServerlessCacheConfiguration"]
            );
            assert_eq!(
                document["NumShards"].as_u64(),
                u64::try_from(*shards).ok(),
                "case {case:?}: expected {shards} shard(s), got {:?}",
                document["NumShards"]
            );
            let listed: Vec<&str> = document["Shards"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: the document lists its shards"))
                .iter()
                .filter_map(|shard| shard["ObjectKey"].as_str())
                .collect();
            assert_eq!(
                listed,
                snapshot.shard_keys(),
                "case {case:?}: the document must name every numbered file, got {listed:?}"
            );
        }
    }
}
