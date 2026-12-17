Issue-Source: trace-sweep-divergence
Issue-Trace: s3-copy-encryption-flags-against-storage-class-and-directives
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-copy-encryption-flags-against-storage-class-and-directives s3-sse-kms-zero-key-combinations s3-write-header-refusal-order-adjacent-pairs s3-tagging-limits-and-characters s3-object-header-values-stored-and-refused s3-object-writes-and-copies-with-two-invalid-headers s3-put-object-refused-header-pairs-and-order s3-wire-mutations-2 s3-conditional-writes-deletes-and-response-overrides s3-cors-and-website-document-validation list-directory-buckets-page-size-bounds s3-directory-bucket-delimiter-session-mode-and-token-refusals s3-directory-bucket-listing-bounds-writes-and-rename s3-version-listing-markers-and-parameters s3-versioning-and-listing-5 s3-versioning-and-listing-6 s3-if-none-match-values-on-writes-and-completions s3-website-documents-1
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|PutObject|4xx->4xx|$.Error.StorageClassRequested
Issue-Key: s3|DeleteObject|5xx->4xx|$.Error.Code
Issue-Key: s3|DeleteObject|5xx->4xx|$.Error.Header
Issue-Key: s3|DeleteObject|5xx->4xx|$.Error.Message
Issue-Key: s3|DeleteObject|5xx->4xx|status
Issue-Key: s3|PutBucketCors|4xx->4xx|$.Error.Code
Issue-Key: s3|PutBucketCors|4xx->4xx|$.Error.Message
Issue-Key: s3|ListDirectoryBuckets|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|ListDirectoryBuckets|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|ListDirectoryBuckets|4xx->4xx|$.Error.Message
Issue-Key: s3|ListObjects|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|ListObjects|4xx->4xx|$.Error.Message
Issue-Key: s3|PutObject|5xx->5xx|$.Error.additionalMessage
Issue-Key: s3|PutBucketWebsite|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|PutBucketWebsite|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|PutBucketWebsite|4xx->4xx|$.Error.Code
Issue-Key: s3|PutBucketWebsite|4xx->4xx|$.Error.Message
Issue-Related: 20261217T091649Z-s3-picks-the-wrong-header-to-refuse-when.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 7335d759b0cd7c46e60a488b9da5cbefdc40143e

# s3 answers ValidationException for header and query values AWS refuses with InvalidArgument

> _Note: this issue was identified against the code base at commit `7335d759b0cd7c46e60a488b9da5cbefdc40143e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyObject

## Description
Ten net-new causes, one fault: when a header or query value fails to parse or falls outside its range, the emulator answers its framework's own deserialisation/constraint error instead of the S3 refusal AWS defines. S3's REST-XML errors are not in the Smithy model, so the AWS side of each cause is recorded behavior only, taken from the recorded response; the model is cited where it fixes a name or a bound. In every message the sentence is fixed text and only interpolated names/values come from the request.

Cause 1 of 10: CopyObject with a non-boolean x-amz-server-side-encryption-bucket-key-enabled. AWS: 400 'InvalidArgument', "Value should be either 'true' or 'false'", ArgumentName 'x-amz-server-side-encryption-bucket-key-enabled'. Emulator: 400 'ValidationException', 'invalid bool `maybe`' and no ArgumentName. ValidationException is not an S3 error code at all. Fix: CopyObject header deserialisation must raise the operation's InvalidArgument. Traces: s3-copy-encryption-flags-against-storage-class-and-directives#task#5 (+13 steps).

Cause 2 of 10: CopyObject with an unknown x-amz-metadata-directive. AWS: 400 InvalidArgument 'Unknown metadata directive.' with ArgumentName 'x-amz-metadata-directive' and ArgumentValue the submitted directive. Emulator: 400 ValidationException 'invalid bool `maybe`' — the wrong member's parse error entirely. Fix: CopyObject directive validation. Traces: ...#task#9 (+10 steps).

Cause 3 of 10: PutObject with an unknown x-amz-storage-class. AWS: 400 'InvalidStorageClass', 'The storage class you specified is not valid', <StorageClassRequested> the requested value (StorageClass enum per the model). Emulator: 400 ValidationException 'invalid bool `maybe`'. Fix: PutObject storage-class validation. Traces: ...#task#29 (+10 steps).

Cause 4 of 10: DeleteObject with a non-numeric x-amz-if-match-size. AWS: 501 'NotImplemented', 'A header you provided implies functionality that is not implemented', with <Header> 'x-amz-if-match-size'. Emulator: 400 ValidationException 'invalid i64 `abc`: invalid digit found in string'. Status diverges 501 -> 400. Fix: DeleteObject header handling. Traces: s3-conditional-writes-deletes-and-response-overrides#task#12.

Cause 5 of 10: PutBucketCors whose MaxAgeSeconds element is not an integer. AWS: 400 'MalformedXML', 'The XML you provided was not well-formed or did not validate against our published schema' (MaxAgeSeconds is an integer member of CORSRule per the model). Emulator: 400 ValidationException 'invalid integer: invalid digit found in string'. Fix: PutBucketCors document parsing. Traces: s3-cors-and-website-document-validation#task#8.

Cause 6 of 10: ListDirectoryBuckets with max-directory-buckets above its bound. AWS: 400 'Argument max-directory-buckets must be an integer between 0 and 1000', ArgumentName 'max-directory-buckets', ArgumentValue the submitted number (Smithy: MaxDirectoryBuckets @range min 0 max 1000). Emulator: 400 with the generic constraint template "Value '1001' at 'maxDirectoryBuckets' failed to satisfy constraint: Member must have value less than or equal to 1000" and no ArgumentName/ArgumentValue. Fix: ListDirectoryBuckets query validation. Traces: list-directory-buckets-page-size-bounds#task#4 (+3 steps).

Cause 7 of 10: ListObjects with a negative max-keys. AWS: 400 'Argument maxKeys must be an integer between 0 and 2147483647' with ArgumentName 'maxKeys'. Emulator: 'max-keys cannot be negative' with ArgumentName 'max-keys'. Both the sentence and the argument name (AWS names the modeled member, not the query string) diverge. Fix: ListObjects query validation. Traces: s3-version-listing-markers-and-parameters#task#19 (+2 steps).

Cause 8 of 10: PutObject with an If-None-Match value other than '*'. AWS: 501 NotImplemented plus an <additionalMessage> member carrying "We don't accept the provided value of If-None-Match header for this API". Emulator: right status and Code, member absent. Fix: PutObject conditional-write refusal. Traces: s3-conditional-writes-deletes-and-response-overrides#task#8 (+2 steps).

Cause 9 of 10: CopyObject declaring SSE-C with an algorithm but no key. AWS: 400 'Requests specifying Server Side Encryption with Customer provided keys must provide an appropriate secret key.' Emulator: '...must provide a valid encryption algorithm.' — the wrong one of the two fixed SSE-C sentences. Fix: CopyObject SSE-C header validation. Traces: s3-copy-encryption-flags-against-storage-class-and-directives#task#21 (+2 steps).

Cause 10 of 10: PutBucketWebsite carrying RedirectAllRequestsTo together with RoutingRules. AWS: 400 InvalidArgument 'RedirectAllRequestsTo cannot be provided in conjunction with other Routing Rules.' with ArgumentName 'RedirectAllRequestsTo' and ArgumentValue 'not null'. Emulator: 400 InvalidRequest 'Invalid protocol, protocol can be http or https. If not defined the protocol will be selected automatically.' Fix: PutBucketWebsite document validation. Traces: s3-website-documents-1#task#14.

Why: clients branch on the error Code. 'ValidationException' is a JSON-protocol code no S3 SDK models, so error-code handling falls through to a generic failure, retry classification is wrong, and the message names Rust parse internals instead of the offending header.

## Evidence
Ten mismatch clusters (expected -> actual):
1. s3-copy-encryption-flags-against-storage-class-and-directives#task#5 CopyObject: InvalidArgument/"Value should be either 'true' or 'false'"/ArgumentName -> ValidationException/'invalid bool `maybe`'/None.
2. ...#task#9 CopyObject: InvalidArgument 'Unknown metadata directive.' -> ValidationException 'invalid bool `maybe`'.
3. ...#task#29 PutObject: InvalidStorageClass + StorageClassRequested -> ValidationException 'invalid bool `maybe`'.
4. s3-conditional-writes-deletes-and-response-overrides#task#12 DeleteObject: 501 NotImplemented + Header -> 400 ValidationException 'invalid i64 `abc`...'.
5. s3-cors-and-website-document-validation#task#8 PutBucketCors: MalformedXML -> ValidationException 'invalid integer...'.
6. list-directory-buckets-page-size-bounds#task#4 ListDirectoryBuckets: 'Argument max-directory-buckets must be an integer between 0 and 1000' + ArgumentName/ArgumentValue -> constraint template, members absent.
7. s3-version-listing-markers-and-parameters#task#19 ListObjects: 'Argument maxKeys must be an integer between 0 and 2147483647'/ArgumentName 'maxKeys' -> 'max-keys cannot be negative'/'max-keys'.
8. s3-conditional-writes-deletes-and-response-overrides#task#8 PutObject 501: $.Error.additionalMessage missing.
9. s3-copy-encryption-flags-against-storage-class-and-directives#task#21 CopyObject: 'must provide an appropriate secret key.' -> 'must provide a valid encryption algorithm.'
10. s3-website-documents-1#task#14 PutBucketWebsite: InvalidArgument RedirectAllRequestsTo sentence -> InvalidRequest protocol sentence.

## Steps to Reproduce
Replay the listed fixture steps and read the error body. Equivalently: COPY an object with x-amz-server-side-encryption-bucket-key-enabled: maybe, or call ListDirectoryBuckets with max-directory-buckets=1001, and compare Code/Message with the recorded AWS response.
