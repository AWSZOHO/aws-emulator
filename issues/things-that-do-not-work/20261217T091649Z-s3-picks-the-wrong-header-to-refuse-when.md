Issue-Source: trace-sweep-divergence
Issue-Trace: s3-batch-keys-tagging-digests-and-part-reads
Issue-Step: task#23
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-batch-keys-tagging-digests-and-part-reads s3-content-md5-check-order-and-other-writes s3-object-header-values-stored-and-refused s3-object-writes-and-copies-with-two-invalid-headers s3-put-object-header-refusals s3-put-object-header-refusals-2 s3-put-object-refused-header-pairs-and-order s3-write-header-refusal-order-adjacent-pairs s3-complete-multipart-part-checksum-and-missing-elements s3-object-lock-date-forms-and-default-retention-values s3-copy-and-multipart-header-refusals s3-copy-check-order-and-replaced-attributes s3-copy-object-refused-header-pairs s3-customer-key-header-sets-on-uploads-copies-and-reads s3-lock-reads-context-and-bypass-without-lock s3-sse-kms-forms s3-sse-kms-forms-2 s3-sse-kms-key-forms s3-sse-kms-zero-key-combinations s3-copy-encryption-flags-against-storage-class-and-directives s3-multipart-attributes-and-check-order s3-multipart-create-and-part-refused-header-pairs s3-copy-object-to-itself-with-conditions s3-sse-kms-zero-key-copies-and-parts
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|PutObject|4xx->4xx|$.Error.Code
Issue-Key: s3|PutObject|4xx->4xx|$.Error.Message
Issue-Key: s3|UploadPart|4xx->4xx|$.Error.Code
Issue-Key: s3|UploadPart|4xx->4xx|$.Error.Message
Issue-Key: s3|PutObject|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|PutObject|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.Code
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.Message
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|CreateMultipartUpload|4xx->4xx|$.Error.Code
Issue-Key: s3|CreateMultipartUpload|4xx->4xx|$.Error.Message
Issue-Key: s3|CreateMultipartUpload|4xx->4xx|$.Error.StorageClassRequested
Issue-Key: s3|CopyObject|4xx->4xx|status
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.StorageClassRequested
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 7335d759b0cd7c46e60a488b9da5cbefdc40143e

# s3 picks the wrong header to refuse when a write carries several invalid headers

> _Note: this issue was identified against the code base at commit `7335d759b0cd7c46e60a488b9da5cbefdc40143e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObject

## Description
Ten net-new causes, one fault: when a write request carries two or more headers S3 would each refuse, AWS refuses a specific one of them, and the emulator refuses a different one — so the error Code and Message both diverge, and in two causes the HTTP status diverges too. AWS: S3 applies a fixed precedence over request-header validation on PutObject/CopyObject/CreateMultipartUpload/UploadPart; the recorded responses show checksum-header validity and the tagging/redirect/storage-class checks resolving before the Content-MD5 digest comparison and before precondition evaluation. The Smithy model carries the header bindings (e.g. PutObject/CopyObject x-amz-tagging, x-amz-website-redirect-location, x-amz-storage-class, x-amz-checksum-*) but models no errors for these operations, so the ordering itself is recorded behavior only. In every message below the sentence is fixed text and only the interpolated header name/value comes from the request.

Cause 1 of 10: PutObject with an invalid x-amz-checksum-sha1 and a mismatched Content-MD5. AWS: 400 'InvalidRequest', 'Value for x-amz-checksum-sha1 header is invalid.' Emulator: 400 'BadDigest', 'The Content-MD5 you specified did not match what we received.' Fix: PutObject header-validation ordering. Traces: s3-batch-keys-tagging-digests-and-part-reads#task#23 (+29 steps).

Cause 2 of 10: UploadPart, same pair with sha256. AWS: 400 InvalidRequest 'Value for x-amz-checksum-sha256 header is invalid.' Emulator: 400 BadDigest Content-MD5 sentence. Fix: UploadPart validation ordering. Traces: s3-batch-keys-tagging-digests-and-part-reads#task#20 (+2 steps).

Cause 3 of 10: PutObject with a duplicated tag name in x-amz-tagging plus a bad Content-MD5. AWS: 400 InvalidArgument "The header 'x-amz-tagging' shall be encoded as UTF-8 then URLEncoded URL query parameters without tag name duplicates." with ArgumentName 'x-amz-tagging' and ArgumentValue the request's tagging string. Emulator: 400 BadDigest. Fix: PutObject validation ordering. Traces: s3-content-md5-check-order-and-other-writes#task#6 (+6 steps).

Cause 4 of 10: CopyObject with a bad website-redirect-location and an unsupported encryption header. AWS: 400 'InvalidRedirectLocation', "The website redirect location must have a prefix of 'http://' or 'https://' or '/'." Emulator: 400 InvalidArgument 'The encryption method specified is not supported'. Fix: CopyObject validation ordering. Traces: s3-copy-and-multipart-header-refusals#task#9 (+12 steps).

Cause 5 of 10: CopyObject with duplicate tag names and a past object-lock retain-until date. AWS: refuses x-amz-tagging (message and ArgumentName/ArgumentValue as in cause 3). Emulator: refuses x-amz-object-lock-retain-until-date with 'The retain until date must be in the future!'. Fix: CopyObject validation ordering. Traces: s3-copy-and-multipart-header-refusals#task#12 (+6 steps).

Cause 6 of 10: CreateMultipartUpload with an unknown storage class and an unsupported checksum algorithm. AWS: 400 'InvalidStorageClass', 'The storage class you specified is not valid', with <StorageClassRequested> carrying the requested class. Emulator: 400 InvalidRequest listing valid checksum algorithms. Fix: CreateMultipartUpload validation ordering. Traces: s3-copy-and-multipart-header-refusals#task#13 (+11 steps).

Cause 7 of 10: CreateMultipartUpload with FULL_OBJECT checksum type on sha256 plus a duplicated tag name. AWS: 400 InvalidRequest 'The FULL_OBJECT checksum type cannot be used with the sha256 checksum algorithm.' (ChecksumType enum is COMPOSITE|FULL_OBJECT per the model). Emulator: refuses x-amz-tagging instead. Fix: CreateMultipartUpload validation ordering. Traces: s3-copy-and-multipart-header-refusals#task#14 (+14 steps).

Cause 8 of 10: CopyObject with a duplicated tag name and a failing copy-source precondition. AWS: 400 InvalidArgument on x-amz-tagging — argument validation precedes precondition evaluation. Emulator: 412 PreconditionFailed 'At least one of the pre-conditions you specified did not hold'. Status diverges 400 -> 412. Fix: CopyObject validation ordering (argument checks before conditions). Traces: s3-copy-check-order-and-replaced-attributes#task#9.

Cause 9 of 10: CopyObject with a bad redirect location and a failing precondition. AWS: 400 InvalidRedirectLocation. Emulator: 412 PreconditionFailed. Fix: same ordering. Traces: s3-copy-check-order-and-replaced-attributes#task#11 (+3 steps).

Cause 10 of 10: CopyObject with an unknown storage class and an unsupported encryption header. AWS: 400 InvalidStorageClass + StorageClassRequested. Emulator: 400 InvalidArgument 'The encryption method specified is not supported'. Fix: CopyObject validation ordering. Traces: s3-copy-object-refused-header-pairs#task#12 (+1 step).

Why: a client fixing one header at a time is told the wrong header is at fault, so it repairs a header AWS never complained about and retries into the same refusal; worse, in causes 8 and 9 it reads 412 and concludes its ETag/date precondition lost a race on an object that in fact was never evaluated.

## Evidence
Ten mismatch clusters from the s3 wire replay (expected -> actual):
1. s3-batch-keys-tagging-digests-and-part-reads#task#23 PutObject 400/400: Code InvalidRequest -> BadDigest; Message 'Value for x-amz-checksum-sha1 header is invalid.' -> 'The Content-MD5 you specified did not match what we received.' (30 steps affected).
2. ...#task#20 UploadPart: same with x-amz-checksum-sha256.
3. s3-content-md5-check-order-and-other-writes#task#6 PutObject: InvalidArgument/x-amz-tagging sentence + ArgumentName/ArgumentValue -> BadDigest.
4. s3-copy-and-multipart-header-refusals#task#9 CopyObject: InvalidRedirectLocation -> InvalidArgument 'The encryption method specified is not supported'.
5. ...#task#12 CopyObject: ArgumentName x-amz-tagging -> x-amz-object-lock-retain-until-date.
6. ...#task#13 CreateMultipartUpload: InvalidStorageClass/StorageClassRequested -> InvalidRequest checksum-algorithm list.
7. ...#task#14 CreateMultipartUpload: InvalidRequest FULL_OBJECT+sha256 -> InvalidArgument x-amz-tagging.
8. s3-copy-check-order-and-replaced-attributes#task#9 CopyObject: 400 InvalidArgument -> 412 PreconditionFailed.
9. ...#task#11 CopyObject: 400 InvalidRedirectLocation -> 412 PreconditionFailed.
10. s3-copy-object-refused-header-pairs#task#12 CopyObject: InvalidStorageClass -> InvalidArgument encryption-method.

## Steps to Reproduce
Replay the listed fixture steps. Each sends one write carrying two headers S3 refuses independently; compare the Code/Message (and status, causes 8-9) against the recorded AWS response. Equivalently: PUT an object with both an invalid x-amz-checksum-sha1 and a wrong Content-MD5 and observe which of the two is reported.
