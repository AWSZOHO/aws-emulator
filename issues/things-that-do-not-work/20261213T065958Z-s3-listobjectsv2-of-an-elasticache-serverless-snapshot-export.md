Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-serverless-snapshot-describe-export-delete
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-serverless-snapshot-describe-export-delete
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.Contents
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.KeyCount
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 659c1fa17284a330d4c6a696e07db9c4c14beca1

# s3 ListObjectsV2 of an ElastiCache serverless-snapshot export destination reports one flat-key object instead of the prefixed RDB+config pair

> _Note: this issue was identified against the code base at commit `659c1fa17284a330d4c6a696e07db9c4c14beca1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListObjectsV2

## Description
One cause (Cause 1 of 1).

Cause 1 of 1: the objects an ElastiCache serverless-cache snapshot export writes into its destination S3 bucket are laid out wrongly, so a ListObjectsV2 of that bucket reports the wrong key count and the wrong key(s).

AWS: ElastiCache ExportServerlessCacheSnapshot takes a snapshot name and a destination bucket (Smithy, elasticache: ExportServerlessCacheSnapshot input ServerlessCacheSnapshotName required, S3BucketName required; errors InvalidParameterValueException/InvalidServerlessCacheSnapshotStateFault/ServerlessCacheSnapshotNotFoundFault/ServiceLinkedRoleNotFoundFault). The Smithy model does not state the artifact layout, so for the layout this is recorded behavior only: the recording shows the export materialising TWO objects in the destination bucket, both under a prefix named after the snapshot — '<snapshotName>/<snapshotName>-0001.rdb' (the shard RDB file, with the shard ordinal in the suffix) and '<snapshotName>/<snapshotName>-config.json' (the companion config document). A subsequent ListObjectsV2 of the bucket (Smithy, s3: ListObjectsV2 GET /{Bucket}?list-type=2, output shape ListObjectsV2Output serialized as ListBucketResult, with integer KeyCount and the xmlFlattened Contents list) therefore answers 200 with KeyCount 2 and a Contents list of two entries, each carrying ChecksumAlgorithm CRC64NVME, ChecksumType FULL_OBJECT and StorageClass STANDARD. In that layout the fixed parts are the '<snapshotName>/' key prefix, the '-NNNN.rdb' shard-file suffix and the '-config.json' suffix; the variable part is the snapshot name taken from the export request (in this recording a probe-generated serverless-snapshot name).

Emulator: the export writes exactly ONE object, at the bucket root with no snapshot-name prefix, keyed '<snapshotName>.rdb' (18 bytes in this run), and no config.json companion object at all. ListObjectsV2 of the destination bucket then answers 200 with KeyCount 1 and a single Contents entry for that flat key, so the replay sees KeyCount value_mismatch (expected '2', got '1') and Contents type_mismatch (expected a two-element list of the prefixed keys, got the single flat-key object). The checksum/storage-class members the emulator reports on the one object it does serve are right; the key naming and the object set are not.

Why: a client that drives the documented export workflow then enumerates or downloads the artifacts — ListObjectsV2 with Prefix '<snapshotName>/', or fetching '<snapshotName>/<snapshotName>-config.json' to learn the shard count before pulling each '-NNNN.rdb' — gets an empty listing and 404s on every key it was told to expect, while the only object present sits at a key no AWS-shaped client asks for. Shard-aware restore/ingest tooling, which keys off the per-shard numbered RDB names, cannot find any shard at all, and the config document that describes the exported cache is simply absent.

Fix: the ElastiCache ExportServerlessCacheSnapshot handler and the state it writes into the S3 object store — it must materialise the artifact set under the '<snapshotName>/' prefix (one numbered '-0001.rdb' per shard plus '<snapshotName>-config.json') rather than a single root-level '<snapshotName>.rdb'. The S3 ListObjectsV2 serializer itself reports the stored set faithfully and needs no change; the divergence is reported on the s3 read because that is where the wrong layout becomes observable.

Not covered by an existing issue: open issue 20261213T015225Z-s3-listobjectsv2-of-a-dataset-export-destination-reports describes a flat export key for a different producer's dataset export (and a CRC32 checksum defect that does not occur here), and the replay reports this cluster as owned by no open issue.

Traces: elasticache-serverless-snapshot-describe-export-delete#task#14 (s3 ListObjectsV2, expected 200 / actual 200, body mismatch on $.ListBucketResult.KeyCount and $.ListBucketResult.Contents).

## Evidence
Fixture elasticache-serverless-snapshot-describe-export-delete, step task#14 — s3 ListObjectsV2, expected status 200, actual status 200, verdict mismatch.

Expected (recorded AWS):
  $.ListBucketResult.KeyCount = '2'
  $.ListBucketResult.Contents = [
    {Key: '<snapshotName>/<snapshotName>-0001.rdb', LastModified: <shaped>, ETag: <shaped>, ChecksumAlgorithm: 'CRC64NVME', ChecksumType: 'FULL_OBJECT', Size: <shaped>, StorageClass: 'STANDARD'},
    {Key: '<snapshotName>/<snapshotName>-config.json', LastModified: <shaped>, ETag: <shaped>, ChecksumAlgorithm: 'CRC64NVME', ChecksumType: 'FULL_OBJECT', Size: <shaped>, StorageClass: 'STANDARD'}
  ]
  (recorded snapshot name in this run: sim2real-probe-ecsls-bk-76805108)

Actual (emulator):
  $.ListBucketResult.KeyCount = '1'
  $.ListBucketResult.Contents = {Key: '<snapshotName>.rdb', LastModified: '2026-12-13T06:52:04.000Z', ETag: '"1d1984092efe65cdf90dacc27c32ec37"', ChecksumAlgorithm: 'CRC64NVME', ChecksumType: 'FULL_OBJECT', Size: '18', StorageClass: 'STANDARD'}

So: the snapshot-name key prefix is missing, the '-0001' shard ordinal is missing, and the '<snapshotName>-config.json' object was never written. The timestamp, ETag and byte size above are this run's values and are not part of the requirement; the key template and the object set are.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), or drive the sequence by hand:
2. Create a serverless cache and take a serverless-cache snapshot of it (ElastiCache CreateServerlessCacheSnapshot), waiting until the snapshot is available.
3. Create a destination S3 bucket and call ElastiCache ExportServerlessCacheSnapshot with ServerlessCacheSnapshotName=<snapshotName> and S3BucketName=<bucket>; wait for the export to report done.
4. Call s3 ListObjectsV2 on <bucket> (GET /<bucket>?list-type=2).
5. Observe KeyCount 1 and a single Contents entry keyed '<snapshotName>.rdb' at the bucket root, instead of KeyCount 2 with '<snapshotName>/<snapshotName>-0001.rdb' and '<snapshotName>/<snapshotName>-config.json'.
6. Equivalently, ListObjectsV2 with Prefix='<snapshotName>/' returns no keys at all, and GET of '<snapshotName>/<snapshotName>-config.json' answers 404 NoSuchKey.

Fixture/step for replay: elasticache-serverless-snapshot-describe-export-delete#task#14.
