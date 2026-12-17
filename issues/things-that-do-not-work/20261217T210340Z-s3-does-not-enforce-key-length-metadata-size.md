Issue-Source: trace-sweep-divergence
Issue-Trace: s3-key-length-limits
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-key-length-limits s3-key-length-limits-2 s3-key-length-limits-3 s3-object-header-values-stored-and-refused s3-put-object-sdk-checksum-algorithm-mismatch s3-sdk-checksum-algorithm-values-across-operations s3-object-attributes-sets-and-parts s3-sse-kms-zero-key-copies-and-parts s3-request-header-refusals-across-operations
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|GetObject|4xx->4xx|$.Error.MaxSizeAllowed
Issue-Key: s3|GetObject|4xx->4xx|$.Error.Size
Issue-Key: s3|GetObjectAttributes|4xx->4xx|$.Error.Code
Issue-Key: s3|GetObjectAttributes|4xx->4xx|$.Error.MaxSizeAllowed
Issue-Key: s3|GetObjectAttributes|4xx->4xx|$.Error.Size
Issue-Key: s3|GetObjectAttributes|4xx->4xx|status
Issue-Key: s3|PutObject|4xx->2xx|$.Error
Issue-Key: s3|PutObject|4xx->2xx|$headers.content-type
Issue-Key: s3|PutObject|4xx->2xx|status
Issue-Key: s3|GetObjectAttributes|2xx->2xx|$.GetObjectAttributesResponse.ObjectParts.NextPartNumberMarker
Issue-Key: s3|GetObjectAttributes|2xx->4xx|$headers.x-amz-version-id
Issue-Key: s3|UploadPartCopy|4xx->2xx|$.Error
Issue-Key: s3|UploadPartCopy|4xx->2xx|status
Issue-Key: s3|PutBucketTagging|2xx->4xx|$
Issue-Key: s3|PutBucketTagging|2xx->4xx|status
Issue-Key: s3|UploadPart|2xx->4xx|$headers.etag
Issue-Key: s3|UploadPart|2xx->4xx|$headers.x-amz-checksum-crc32c
Issue-Key: s3|UploadPart|2xx->4xx|$headers.x-amz-server-side-encryption
Issue-Key: s3|UploadPart|2xx->4xx|status
Issue-Key: s3|CreateBucket|2xx->4xx|$headers.location
Issue-Key: s3|CreateBucket|2xx->4xx|$headers.x-amz-bucket-arn
Issue-Key: s3|CreateBucket|2xx->4xx|status
Issue-Related: 20261102T111455Z-s3-refusal-envelopes-omit-aws-contextual-error-members.md
Issue-Related: 20261128T022809Z-s3-rejects-every-signed-request-that-carries-an.md
Issue-Related: 20261217T091649Z-s3-loses-object-state-after-a-write-reads.md
Issue-Related: 20261217T210340Z-s3-sse-c-header-validation-returns-the-wrong.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# s3 does not enforce key-length metadata-size and part-listing limits

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
10 causes. The emulator does not apply S3's size limits to keys, metadata or part pages, and symmetrically refuses three requests AWS accepts because it applies limits or header checks AWS does not.

Cause 1 of 10 (GetObject with an over-long key). AWS: recorded behavior only — 400 Code 'KeyTooLongError', Message 'Your key is too long' (fixed text), with Error.Size set to the submitted key's byte length and Error.MaxSizeAllowed to the limit (1024). Emulator: 404 NoSuchKey 'The specified key does not exist.' with neither member. Why: a permanent input error is reported as a miss, so a client retries forever. Fix: the key-length check in the object request path, before lookup. Traces: s3-key-length-limits#task#9.

Cause 2 of 10 (HeadObject, same key). AWS: 400. Emulator: 404. Fix: same check on the HEAD path. Traces: s3-key-length-limits#task#18.

Cause 3 of 10 (GetObjectAttributes, same key). AWS: 400 KeyTooLongError with Size and MaxSizeAllowed. Emulator: 404 NoSuchKey. Fix: same check on the attributes path. Traces: s3-key-length-limits#task#19.

Cause 4 of 10 (PutObject with oversized user metadata). AWS: recorded behavior only — 400 Code 'MetadataTooLarge', Message 'Your metadata headers exceed the maximum allowed metadata size' (fixed text) with Error.MaxSizeAllowed the limit (2048) and Error.Size the submitted total, Content-Type application/xml. Emulator: 200 — the object is stored. Why: an object AWS refuses is created. Fix: the x-amz-meta-* total-size check in PutObject. Traces: s3-object-header-values-stored-and-refused#task#21.

Cause 5 of 10 (GetObjectAttributes ObjectParts.NextPartNumberMarker). AWS: recorded behavior only — on a complete page the marker is '0'. Emulator: emits the last part number. Fix: the ObjectParts pagination state. Traces: s3-object-attributes-sets-and-parts#task#12.

Cause 6 of 10 (GetObjectAttributes with a negative max-parts). AWS: recorded behavior only — 200 with ObjectParts echoing the supplied values (PartsCount, PartNumberMarker, NextPartNumberMarker, MaxParts, IsTruncated) plus x-amz-version-id and Last-Modified. Emulator: 400. Why: a request AWS serves fails. Fix: GetObjectAttributes' max-parts handling. Traces: s3-object-attributes-sets-and-parts#task#13.

Cause 7 of 10 (UploadPartCopy carrying x-amz-server-side-encryption). AWS: recorded behavior only — 400 Code 'InvalidArgument', Message 'x-amz-server-side-encryption header is not supported for this operation.' (fixed text) with ArgumentName 'x-amz-server-side-encryption' and ArgumentValue the supplied value. Emulator: 200. Fix: UploadPartCopy's unsupported-header check. Traces: s3-sse-kms-zero-key-copies-and-parts#task#12.

Cause 8 of 10 (PutBucketTagging with a valid x-amz-sdk-checksum-algorithm). AWS: 204 with an empty body. Emulator: 400 InvalidRequest 'Value for x-amz-sdk-checksum-algorithm header is invalid.' — a value in the enum is rejected. Fix: the x-amz-sdk-checksum-algorithm enum used by the bucket-tagging path. Traces: s3-sdk-checksum-algorithm-values-across-operations#task#20.

Cause 9 of 10 (UploadPart with a valid checksum algorithm). AWS: 200 with ETag, x-amz-checksum-crc32c and x-amz-server-side-encryption. Emulator: 400. Fix: the same enum on the UploadPart path, and the response serializer that must emit the part's checksum header. Traces: s3-sdk-checksum-algorithm-values-across-operations#task#12.

Cause 10 of 10 (CreateBucket refused). AWS: 200 with Location set to the bucket's endpoint path and x-amz-bucket-arn set to the bucket's ARN. Emulator: 400 and neither header. Why: the bucket cannot be created, so everything downstream of it fails. Fix: CreateBucket's request-header validation, which refuses a header set AWS accepts. Traces: s3-request-header-refusals-across-operations#task#18.

## Evidence
Representative: GetObject with a 1025-byte key — expected 400 KeyTooLongError 'Your key is too long' with Size=1025 and MaxSizeAllowed=1024; got 404 NoSuchKey 'The specified key does not exist.'. The bundle also shows a 200 PutObject where 400 MetadataTooLarge is recorded, a 200 UploadPartCopy where 400 InvalidArgument is recorded, a wrong ObjectParts marker, and three requests (GetObjectAttributes, PutBucketTagging, UploadPart) plus CreateBucket refused 400 where the recording shows 200/204 with Location, x-amz-bucket-arn, ETag and x-amz-checksum-crc32c.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Re-run s3-key-length-limits#task#9 and the nine fixture#step pairs in trace_ids; assert the recorded status, Error.Code/Message/Size/MaxSizeAllowed/ArgumentName/ArgumentValue and the Location / x-amz-bucket-arn / ETag / x-amz-checksum-crc32c response headers.
