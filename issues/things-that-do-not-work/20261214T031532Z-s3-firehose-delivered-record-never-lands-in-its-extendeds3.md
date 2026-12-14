Issue-Source: trace-sweep-divergence
Issue-Trace: firehose-extended-s3-explicit-defaults-read-back-tag-change-remove-last-and-not-found
Issue-Step: task#14
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: firehose-extended-s3-explicit-defaults-read-back-tag-change-remove-last-and-not-found
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: s3|ListObjectsV2|2xx->2xx|$
Issue-Related: 20261213T065958Z-s3-listobjectsv2-of-an-elasticache-serverless-snapshot-export.md
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804
Issue-Commit: 25c0b49c2726aa6cb7ddae79f8421ff3a85e20fb

# firehose-delivered record never lands in its ExtendedS3 destination after a delivery-stream tag change — ListObjectsV2 polls out at KeyCount 0

> _Note: this issue was identified against the code base at commit `25c0b49c2726aa6cb7ddae79f8421ff3a85e20fb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListObjectsV2

## Description
One net-new root cause: a record put to an ExtendedS3-destination Firehose delivery stream configured with explicit default buffering hints is never written to the destination bucket, so the S3 read-back of the delivered object finds an EMPTY bucket for the whole poll window. The divergence is reported on the s3 service (the read-back call is s3 ListObjectsV2); s3 is bootstrapped (get_bootstrap_status reports service-com-amazonaws-s3-amazons3 and nothing pending), so this is a fidelity finding, not a bootstrap gap.

Cause 1 of 1: the delivered object is missing entirely from the destination bucket.
AWS: Smithy: ListObjectsV2 (GET /{Bucket}?list-type=2, output shape ListObjectsV2Output serialized as <ListBucketResult>) returns KeyCount — the number of keys returned by this request — and one <Contents> entry per object, each with Key, LastModified, ETag, Size, StorageClass and, when the object was written with a checksum, ChecksumAlgorithm/ChecksumType. The model says nothing about Firehose delivery itself, so that part is recorded behavior: after a record is accepted by a delivery stream whose ExtendedS3DestinationConfiguration names the bucket, AWS Firehose flushes the buffer and writes exactly one object under the default UTC time prefix <YYYY>/<MM>/<DD>/<HH>/ with a key of the form <deliveryStreamName>-<versionIndex>-<YYYY>-<MM>-<DD>-<HH>-<mm>-<ss>-<uuid>, whose Size equals the delivered payload bytes; the recorded response therefore lists KeyCount 1 with that single Contents entry (the recording's concrete key, ETag, timestamp and bucket name are per-run values, not requirements — the requirement is that exactly one delivered object exists and is listable).
Emulator: the same ListObjectsV2 answers HTTP 200 with a well-formed <ListBucketResult> for the right bucket, but KeyCount is 0 and there is NO Contents element at all; the step polled 19 times and was capped at 180s without the object ever appearing, so nothing was delivered or written during the entire window, not merely late. Hypothesis: in this trajectory the stream's tags are changed and then the last tag removed before the read-back, and the delivery path for a stream created with explicit (rather than omitted) default buffering hints does not flush to S3; nothing in the model or the recording states which of the two is responsible.
Why: the destination bucket is the delivery stream's entire output. A client or pipeline that puts records and then reads them back from S3 — the canonical Firehose consumption pattern — sees an empty bucket forever against the emulator while AWS has the object within the buffering interval, so any ETL, test or downstream job keyed on delivered objects silently processes nothing instead of failing loudly.
Fix: the delivery/flush path that writes buffered records from an ExtendedS3 destination into the S3 bucket state (the firehose delivery worker and the s3 object-state write it performs), covering the case where the stream carries explicit default buffering hints and its tag set has been mutated after creation; the s3 ListObjectsV2 handler itself serializes correctly and is not at fault beyond reporting the missing object.
Traces: firehose-extended-s3-explicit-defaults-read-back-tag-change-remove-last-and-not-found#task#14.

## Evidence
Replay of fixture firehose-extended-s3-explicit-defaults-read-back-tag-change-remove-last-and-not-found, step task#14 (s3 ListObjectsV2): expected HTTP 200, actual HTTP 200 — the divergence is in the body.
  divergence_key: service=s3|ListObjectsV2|status=200->200|keys=$,$.ListBucketResult.Contents,$.ListBucketResult.KeyCount
  detail: "$: poll capped at 180s"; "$.ListBucketResult.KeyCount: value_mismatch (expected '1', got '0')"; "$.ListBucketResult.Contents: missing (expected {Key, LastModified, ETag, ChecksumAlgorithm, ChecksumType, Size, StorageClass}, got None)"; "$.ListBucketResult.Contents: poll: 0 item(s), not 1 after 19 attempt(s)".
Expected body: <ListBucketResult> for the destination bucket with IsTruncated false, MaxKeys 1000, KeyCount 1 and one <Contents> for the Firehose-delivered object under the <YYYY>/<MM>/<DD>/<HH>/ prefix (the recording shows key 2026/11/15/09/<stream>-1-2026-11-15-09-23-22-<uuid>, Size 31, StorageClass STANDARD; the concrete key, ETag, size and timestamp are that run's values and only illustrate the shape).
Actual body: <ListBucketResult> with the same Name, Prefix '', MaxKeys 1000, IsTruncated false, KeyCount 0 and no <Contents> — the bucket is empty, and stays empty across all 19 polls within the 180s cap.
Context for a fixer: open issue 20261117T042544Z-s3-listobjectsv2-reports-checksumalgorithm-crc32-for-a-firehose.md concerns the CHECKSUM attribute of an object that IS delivered and listed, so it presupposes the delivery this step never gets; it does not cover a bucket that lists zero keys, and the replay report did not mark this cluster OWNED by it.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point firehose and s3 clients at it.
2. Create an S3 bucket and a Firehose delivery stream with DeliveryStreamType=DirectPut and an ExtendedS3DestinationConfiguration naming that bucket, specifying the buffering hints explicitly at their default values; wait for ACTIVE and DescribeDeliveryStream to read the configuration back.
3. Tag the delivery stream, change a tag's value, then remove the last remaining tag (as fixture firehose-extended-s3-explicit-defaults-read-back-tag-change-remove-last-and-not-found does).
4. PutRecord a small payload to the stream, then poll s3 ListObjectsV2 on the destination bucket: the response stays at KeyCount 0 with no Contents for the full 180s window, whereas AWS lists exactly one delivered object under the <YYYY>/<MM>/<DD>/<HH>/ prefix.
5. Or replay the wire corpus and re-run fixture firehose-extended-s3-explicit-defaults-read-back-tag-change-remove-last-and-not-found step task#14.
