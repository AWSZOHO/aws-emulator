Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.copy-object-refuses-a-source-one-byte-over-5-gib-and-copies-one-at-5-gib s3.upload-part-copy-refuses-a-part-one-byte-over-5-gib-and-takes-one-at-5-gib
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.copy-object-refuses-a-source-one-byte-over-5-gib-and-copies-one-at-5-gib|run#15|Timeout|s3.copy_object(Bucket=bucket, Key="copy-of-at-limit",
Issue-Key: s3.upload-part-copy-refuses-a-part-one-byte-over-5-gib-and-takes-one-at-5-gib|run#18|Timeout|s3.upload_part_copy(Bucket=bucket, Key=target, UploadId=uid, PartNumber=1,
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 40fe90adf792742b13cc49928526afc48e5597b6

# s3: the 5 GiB server-side copy boundary still answers nothing — CopyObject and UploadPartCopy produce no status, code or message at all (2 causes)

> _Note: this issue was identified against the code base at commit `40fe90adf792742b13cc49928526afc48e5597b6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyObject

## Description
Two root causes in the s3 service, both under the suite's `### s3` heading. Neither failing check is marked ALREADY FILED, nor OWNED by an open issue, in this replay report, so both are filed here. Each cause is a distinct defect in a distinct handler and each must be closed before this issue is submitted.

Related open issues that describe the same boundary but which the replay report does NOT bind to these two checks (their recorded Issue-Keys pin an older `_assemble#10` / `_assemble#11` frame, while the harness now reports a whole-check timeout, so the replay key no longer joins): 20261130T223009Z-s3-the-copyobject-uploadpartcopy-path-never-answers-at.md and 20261206T220058Z-s3-the-5-gib-server-side-copy-boundary.md. A further issue claiming cause 2, 20261130T062117Z-s3-uploadpartcopy-at-the-5-gib-part-boundary.md, is marked FIXED, but the check reproduces unchanged: it still yields no answer. A fixer closing any of those must re-replay the two checks listed in trace_ids here.

--------------------------------------------------------------------
Cause 1 of 2: CopyObject at and one byte past the 5 GiB single-request copy-source limit produces no response whatsoever. Failing check: s3.copy-object-refuses-a-source-one-byte-over-5-gib-and-copies-one-at-5-gib.

AWS: Smithy (com.amazonaws.s3#AmazonS3) binds CopyObject as PUT /{Bucket}/{Key+}?x-id=CopyObject, required Bucket (httpLabel), Key (httpLabel, @length min 1) and CopySource (header x-amz-copy-source, @pattern ^\/?.+\/.+$), answering HTTP 200 with the CopyObjectResult payload; the model declares only ObjectNotInActiveTierError, so the size boundary is documented/recorded behavior only (API_CopyObject). AWS copies a source of exactly 5368709120 bytes in ONE CopyObject request (200, destination reads back byte for byte at head, midpoint and tail) and refuses a source one byte larger with HTTP 400, error code `InvalidRequest` and the message "The specified copy source is larger than the maximum allowable size for a copy source: 5368709120". In that message the whole sentence up to the colon is fixed text and the trailing number is the fixed 5 GiB constant — it is not a value taken from the request, and nothing in it is per-run. After the refusal the destination key must not exist (HeadObject 404) and the source must be unchanged. Equally a requirement of this path: UploadPartCopy is a server-side copy, so building a large object by repeatedly copying an existing object into parts moves no bytes through the client and must complete in server time rather than at client-transfer speed.

Emulator: no answer at all. The replay records only `Error: Check timed out after 60.0s` — no HTTP status, no error code and no message was produced for any call on the path. The server-side assembly the boundary needs (CreateMultipartUpload, four concurrent whole-object UploadPartCopy calls per doubling step, CompleteMultipartUpload: 5 MiB -> 20 -> 80 -> 320 -> 1280 MiB -> 5 GiB, then 5 GiB + 1) never completes, so the 5 GiB sources are never materialised and the boundary is never reached. The divergence is the absence of any answer, not a wrong one.

Why: a client that moves or re-keys large objects without downloading them — the entire purpose of CopyObject — hangs instead of either copying the object or being told the source exceeds the per-request limit. It cannot distinguish "too large" from "slow", and a pipeline that branches on `InvalidRequest` to fall back to a multipart copy never reaches that branch.

Fix: the CopyObject handler, its copy-source size validation (which must raise the 400 InvalidRequest refusal above while accepting exactly 5368709120 bytes), and the object byte-store/state path a source is read through, which must perform a server-side copy rather than a client-paced byte transfer.

Traces: s3.copy-object-refuses-a-source-one-byte-over-5-gib-and-copies-one-at-5-gib.

--------------------------------------------------------------------
Cause 2 of 2: the same total absence of an answer on the UploadPartCopy per-part 5 GiB boundary. Failing check: s3.upload-part-copy-refuses-a-part-one-byte-over-5-gib-and-takes-one-at-5-gib.

AWS: Smithy binds UploadPartCopy as PUT /{Bucket}/{Key+}?x-id=UploadPartCopy with required Bucket (httpLabel), Key (httpLabel, @length min 1), PartNumber (httpQuery partNumber), UploadId (httpQuery uploadId) and CopySource (header x-amz-copy-source, @pattern ^\/?.+\/.+$), plus optional CopySourceRange (header x-amz-copy-source-range), answering 200 with a CopyPartResult payload; the operation models no errors of its own, so the refusal class is recorded behavior only (S3 quotas/qfacts). AWS caps one copied part at 5368709120 bytes however it is supplied: a CopySourceRange of exactly that length is accepted (200 with CopyPartResult.ETag), while a range one byte longer — and, equivalently, a whole-source copy of a 5368709121-byte object with no CopySourceRange — is refused HTTP 400 `InvalidRequest` with the same fixed sentence "The specified copy source is larger than the maximum allowable size for a copy source: 5368709120" (fixed text plus the fixed 5 GiB constant). A refused UploadPartCopy records no part, so ListParts afterwards must show only the one accepted part, sized at the limit.

Emulator: `Error: Check timed out after 60.0s`. Neither the 200 at the limit nor the InvalidRequest refusal is produced, no part is recorded, and the chain of whole-object UploadPartCopy calls that assembles the oversized source does not complete either.

Why: server-side multipart copy — the standard way to move, re-key or re-encrypt a large object without downloading it — hangs. A copy pipeline that sizes its parts against the documented limit can never confirm the limit, and retry/backoff keyed on InvalidRequest never fires.

Fix: the UploadPartCopy handler, its per-part/per-range size validation (which must refuse before any part is recorded), and the multipart-upload state the copy source is read through, so that a copy whose source is itself an assembled multipart object completes at all.

Traces: s3.upload-part-copy-refuses-a-part-one-byte-over-5-gib-and-takes-one-at-5-gib.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 3097/3434 passed (90.2%); 276 mismatched, 61 errored. Both checks appear under the report's `### s3` heading with no ALREADY FILED and no OWNED by marker.

Cause 1 — [mismatch] s3.copy-object-refuses-a-source-one-byte-over-5-gib-and-copies-one-at-5-gib
  Error: Check timed out after 60.0s
Expected: HeadObject reports ContentLength 5368709120 for the assembled 'at-limit' object and 5368709121 for 'over-limit'; CopyObject of 'at-limit' answers 200 and the destination reports ContentLength 5368709120, with ranged GETs at bytes=0-63, at the midpoint and at bytes=-64 all returning the source's bytes; CopyObject of 'over-limit' is refused with HTTP 400, code 'InvalidRequest' and message 'The specified copy source is larger than the maximum allowable size for a copy source: 5368709120'; HeadObject on the refused destination key answers 404; the source still holds 5368709121 bytes.
Actual: no HTTP status, no error code and no message were produced inside the budget — there is nothing to compare, the divergence is the absence of any answer. The bucket and key names in the check are per-run values and are not requirements; the graded parts are the 200 at the limit, the 'InvalidRequest' code, the fixed sentence with its fixed 5368709120 limit, and the destination's absence after the refusal.

Cause 2 — [mismatch] s3.upload-part-copy-refuses-a-part-one-byte-over-5-gib-and-takes-one-at-5-gib
  Error: Check timed out after 60.0s
Expected: UploadPartCopy(PartNumber=1, CopySourceRange='bytes=0-5368709119') -> 200 with CopyPartResult.ETag; UploadPartCopy(PartNumber=2, CopySourceRange='bytes=0-5368709120') -> 400 ('InvalidRequest', 'The specified copy source is larger than the maximum allowable size for a copy source: 5368709120'); UploadPartCopy(PartNumber=3, no CopySourceRange, over the 5368709121-byte source) -> the same refusal; ListParts then shows exactly {1: 5368709120}.
Actual: no answer at all inside the 60 s budget, and the preceding server-side assembly never completes either.

Both checks build their multi-GiB sources exclusively with server-side UploadPartCopy (no client byte transfer) and run with botocore read_timeout=900, so the only client-side limit in play is the suite's own check budget; the emulator produced no response of any kind within it.

## Steps to Reproduce
Cause 1 (s3.copy-object-refuses-a-source-one-byte-over-5-gib-and-copies-one-at-5-gib):
1. CreateBucket (with CreateBucketConfiguration.LocationConstraint outside us-east-1) and PutBucketTagging.
2. PutObject a 5 MiB body under key 'seed'.
3. Four times, assemble the next object as four server-side copies of the previous one: CreateMultipartUpload, four concurrent UploadPartCopy calls (CopySource = previous key, no CopySourceRange, PartNumber 1..4), CompleteMultipartUpload — producing 20, 80, 320 and 1280 MiB objects.
4. Assemble 'at-limit' the same way from the 1280 MiB object (4 x 1280 MiB = 5368709120 bytes), and 'over-limit' as those same four copies plus a 1-byte UploadPart as part 5 (5368709121 bytes). HeadObject both and expect those ContentLengths.
5. CopyObject 'at-limit' -> a new key: expect 200, a destination of 5368709120 bytes, and the source bytes at the head, midpoint and tail ranges.
6. CopyObject 'over-limit' -> a new key: expect 400 InvalidRequest 'The specified copy source is larger than the maximum allowable size for a copy source: 5368709120', then HeadObject 404 on the destination and the source unchanged.
7. Re-replay: s3.copy-object-refuses-a-source-one-byte-over-5-gib-and-copies-one-at-5-gib.

Cause 2 (s3.upload-part-copy-refuses-a-part-one-byte-over-5-gib-and-takes-one-at-5-gib):
1. Steps 1-4 above, assembling a 5368709121-byte source object.
2. CreateMultipartUpload a target key, then: (a) UploadPartCopy PartNumber=1 CopySourceRange='bytes=0-5368709119' -> 200 with CopyPartResult; (b) PartNumber=2 CopySourceRange='bytes=0-5368709120' -> 400 InvalidRequest with the fixed sentence; (c) PartNumber=3 with no CopySourceRange over the 5 GiB+1 source -> the same refusal; (d) ListParts -> only part 1, sized 5368709120.
3. Re-replay: s3.upload-part-copy-refuses-a-part-one-byte-over-5-gib-and-takes-one-at-5-gib.
