Issue-Source: trace-sweep-divergence
Issue-Trace: s3-objects-and-metadata-2
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-objects-and-metadata-2 s3-random-sequence-8102 s3-part-copy-ranges-and-source-conditions s3-suspended-completions-and-copies s3-suspended-multipart-and-attribute-limits s3-suspended-versioning-headers s3-suspended-versioning-headers-2 s3-suspended-writes-and-object-attributes s3-versioning-changes-overwrites-and-copy s3-object-read-range-part-checksum-and-override-combinations s3-read-overrides-part-numbers-and-checksum-mode s3-object-header-values-sent-as-iso-8859-1-bytes-or-with-an-interior-tab
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|GetObject|3xx->3xx|$headers.cache-control
Issue-Key: s3|GetObject|3xx->3xx|$headers.x-amz-meta-color
Issue-Key: s3|GetObject|3xx->3xx|$headers.x-amz-tagging-count
Issue-Key: s3|GetObject|3xx->3xx|$headers.x-amz-meta-r
Issue-Key: s3|UploadPartCopy|2xx->2xx|$headers.x-amz-copy-source-version-id
Issue-Key: s3|CopyObject|2xx->2xx|$headers.x-amz-version-id
Issue-Key: s3|HeadObject|2xx->2xx|$headers.x-amz-checksum-crc32
Issue-Key: s3|HeadObject|2xx->2xx|$headers.content-disposition
Issue-Key: s3|HeadObject|2xx->2xx|$headers.x-amz-meta-note
Issue-Key: s3|GetObject|2xx->2xx|$headers.x-amz-meta-note
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# s3 read responses drop headers and re-encode metadata AWS returns

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
7 causes. These responses carry the right status but lose headers AWS returns, or re-encode a stored header value into a different MIME encoded-word form. Related open issue '20261217T035410Z-s3-9-net-new-causes-in-response-headers.md' covers a different header set and does not carry these replay keys.

Cause 1 of 7 (GetObject 304 omits object metadata headers). AWS: recorded behavior only — a 304 still carries x-amz-tagging-count (the object's tag count), the object's x-amz-meta-* user metadata and its Cache-Control. Smithy declares TagCount (x-amz-tagging-count), Metadata (httpPrefixHeaders x-amz-meta-) and CacheControl as GetObject output members. Emulator: the 304 omits all three. Why: a client revalidating with If-None-Match loses the metadata it would otherwise refresh. Fix: GetObject's 304 response serializer. Traces: s3-objects-and-metadata-2#task#8.

Cause 2 of 7 (same 304 omission on another sequence). AWS/Emulator: as cause 1, omitting x-amz-tagging-count and the x-amz-meta-* header. Fix: same serializer. Traces: s3-random-sequence-8102#task#32.

Cause 3 of 7 (UploadPartCopy omits x-amz-copy-source-version-id). AWS: recorded behavior only — the 200 carries x-amz-copy-source-version-id, which is the literal 'null' when the source bucket is unversioned. Emulator: the header is absent. Why: a client recording the copied source version has nothing. Fix: UploadPartCopy's response serializer. Traces: s3-part-copy-ranges-and-source-conditions#task#13.

Cause 4 of 7 (CopyObject omits x-amz-version-id on a suspended-versioning bucket). AWS: recorded behavior only — the 200 carries x-amz-version-id for the object the copy created. Emulator: the header is absent. Fix: CopyObject's response serializer for suspended-versioning buckets. Traces: s3-suspended-completions-and-copies#task#17.

Cause 5 of 7 (HeadObject partNumber read returns a composite checksum). AWS: recorded behavior only — a partNumber read returns the part's own x-amz-checksum-crc32 value, with no part-count suffix. Emulator: returns the whole-object composite form with a '-N' suffix appended. Why: the value fails base64 checksum validation in any client that verifies it. Fix: the part-scoped read path's checksum selection. Traces: s3-object-read-range-part-checksum-and-override-combinations#task#14.

Cause 6 of 7 (HeadObject re-encodes non-ASCII header values as base64 encoded-words). AWS: recorded behavior only — a stored non-ASCII x-amz-meta-* value comes back as a quoted-printable MIME encoded-word (=?UTF-8?Q?...?=), and Content-Disposition comes back as the literal stored value with its non-ASCII bytes intact. Emulator: emits base64 encoded-words (=?UTF-8?B?...?=) for both, including wrapping the entire Content-Disposition value. Why: a client decoding the filename gets a different string than AWS would have given it. Fix: the object-metadata header encoder on the read path. Traces: s3-object-header-values-sent-as-iso-8859-1-bytes-or-with-an-interior-tab#task#3.

Cause 7 of 7 (GetObject, same re-encoding for x-amz-meta-note). AWS/Emulator: as cause 6 on the GET path. Fix: same encoder. Traces: s3-object-header-values-sent-as-iso-8859-1-bytes-or-with-an-interior-tab#task#7.

## Evidence
Representative: GetObject answering 304 — expected x-amz-tagging-count, the object's x-amz-meta-* header and Cache-Control; got none of them. The bundle also shows a missing x-amz-copy-source-version-id, a missing x-amz-version-id on CopyObject, a part checksum returned in composite '-N' form, and non-ASCII metadata re-encoded as =?UTF-8?B?...?= where =?UTF-8?Q?...?= (or the raw value) is recorded.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Re-run s3-objects-and-metadata-2#task#8 and the six fixture#step pairs in trace_ids; compare the response headers (x-amz-tagging-count, x-amz-meta-*, cache-control, x-amz-copy-source-version-id, x-amz-version-id, x-amz-checksum-crc32, content-disposition) against the recordings.
