Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.copy-object-refuses-a-source-one-byte-over-5-gib-and-copies-one-at-5-gib
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.copy-object-refuses-a-source-one-byte-over-5-gib-and-copies-one-at-5-gib|run#18|Timeout|read = s3.get_object(Bucket=bucket, Key="copy-of-at-limit", Range=span)["Body"].read()
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 9b96871596662865eaed576e10decae326292b35

# s3: CopyObject at the 5 GiB single-request copy-source boundary still answers nothing — neither the 200 at exactly 5 GiB nor the over-limit InvalidRequest refusal is produced

> _Note: this issue was identified against the code base at commit `9b96871596662865eaed576e10decae326292b35`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyObject

## Description
Cause 1 of 1: the whole CopyObject 5 GiB boundary path produces no answer at all — neither the accepted copy of a source of exactly 5368709120 bytes nor the refusal of one byte more. Failing check: s3.copy-object-refuses-a-source-one-byte-over-5-gib-and-copies-one-at-5-gib.

AWS: Smithy (com.amazonaws.s3#AmazonS3) binds CopyObject as PUT /{Bucket}/{Key+}?x-id=CopyObject with required Bucket (httpLabel), Key (httpLabel, @length min 1) and CopySource (header x-amz-copy-source, @pattern ^\/?.+\/.+$), answering HTTP 200 with the CopyObjectResult payload; the model declares only ObjectNotInActiveTierError, so the size boundary is documented/recorded behavior only (API_CopyObject). AWS copies a source of exactly 5368709120 bytes in ONE CopyObject request — 200, and the destination reads back byte for byte at the head, the midpoint and the tail — and refuses a source one byte larger with HTTP 400, error code `InvalidRequest` and the message "The specified copy source is larger than the maximum allowable size for a copy source: 5368709120". In that message the whole sentence up to and including the colon is fixed text and the trailing number is the fixed 5 GiB constant; nothing in it is taken from the request and nothing is per-run. After the refusal the destination key must not exist (HeadObject 404) and the source must still hold 5368709121 bytes. Equally a requirement of this path: UploadPartCopy is a server-side copy, so assembling a large source by repeatedly copying an existing object into parts moves no bytes through the client and must complete in server time, not at client-transfer speed.

Emulator: no answer whatsoever. The replay records only `Error: Check timed out after 60.0s` — no HTTP status, no error code and no message was produced for any call on the path. The server-side assembly the boundary needs (CreateMultipartUpload, four concurrent whole-object UploadPartCopy calls per doubling step, CompleteMultipartUpload: 5 MiB -> 20 -> 80 -> 320 -> 1280 MiB -> 5 GiB, then 5 GiB + 1) never completes, so the 5 GiB sources are never materialised and the boundary is never reached. The divergence is the absence of any answer, not a wrong one.

Why: a client that moves or re-keys large objects without downloading them — the entire purpose of CopyObject — hangs instead of either copying the object or being told the source exceeds the per-request limit. It cannot distinguish "too large" from "slow", and a pipeline that branches on `InvalidRequest` to fall back to a multipart copy never reaches that branch.

Fix: the CopyObject handler, its copy-source size validation (which must raise the 400 InvalidRequest refusal above while accepting exactly 5368709120 bytes), and the object byte-store/state path a source is read through, which must perform a server-side copy rather than a client-paced byte transfer so that an assembled multi-GiB source can exist at all.

Relation to open issues: 20261213T211944Z-s3-the-5-gib-server-side-copy-boundary-0b8172.md lists this very check in its Issue-Trace-Ids, and 20261130T223009Z-s3-the-copyobject-uploadpartcopy-path-never-answers-at.md and 20261206T220058Z-s3-the-5-gib-server-side-copy-boundary.md describe the same boundary; a further issue, 20261130T062117Z-s3-uploadpartcopy-at-the-5-gib-part-boundary.md, is marked FIXED. The replay report binds NONE of them to this check — it is marked neither ALREADY FILED nor OWNED, while the sibling s3.upload-part-copy-refuses-a-part-one-byte-over-5-gib-and-takes-one-at-5-gib IS marked OWNED by 20261213T211944Z — so this half is filed again here carrying its replay key. A fixer closing any of those must re-replay the check named in trace_ids.

Traces: s3.copy-object-refuses-a-source-one-byte-over-5-gib-and-copies-one-at-5-gib.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 3088/3434 passed (89.9%); 290 mismatched, 56 errored. The check appears under the report's `### s3` heading with no ALREADY FILED and no OWNED by marker (its UploadPartCopy sibling in the same report IS marked OWNED).

[mismatch] s3.copy-object-refuses-a-source-one-byte-over-5-gib-and-copies-one-at-5-gib
  Error: Check timed out after 60.0s

Expected: HeadObject reports ContentLength 5368709120 for the assembled 'at-limit' object and 5368709121 for 'over-limit'; CopyObject of 'at-limit' answers 200 and the destination reports ContentLength 5368709120, with ranged GETs at bytes=0-63, at the midpoint and at bytes=-64 all returning the source's bytes; CopyObject of 'over-limit' is refused with HTTP 400, code 'InvalidRequest' and message 'The specified copy source is larger than the maximum allowable size for a copy source: 5368709120'; HeadObject on the refused destination key answers 404; the source still holds 5368709121 bytes.

Actual: no HTTP status, no error code and no message were produced inside the budget — there is nothing to compare; the divergence is the absence of any answer. The bucket and key names are per-run values and are not requirements; the graded parts are the 200 at the limit, the 'InvalidRequest' code, the fixed sentence with its fixed 5368709120 constant, and the destination's absence after the refusal. The check assembles its multi-GiB sources exclusively with server-side UploadPartCopy (no client byte transfer) and runs with botocore read_timeout=900, so the only client-side limit in play is the suite's own check budget.

## Steps to Reproduce
1. CreateBucket (with CreateBucketConfiguration.LocationConstraint outside us-east-1) and PutBucketTagging.
2. PutObject a 5 MiB body under key 'seed'.
3. Four times, assemble the next object as four server-side copies of the previous one: CreateMultipartUpload, four concurrent UploadPartCopy calls (CopySource = the previous key, no CopySourceRange, PartNumber 1..4), CompleteMultipartUpload — producing 20, 80, 320 and 1280 MiB objects.
4. Assemble 'at-limit' the same way from the 1280 MiB object (4 x 1280 MiB = 5368709120 bytes) and 'over-limit' as those same four copies plus a 1-byte UploadPart as part 5 (5368709121 bytes). HeadObject both and expect those ContentLengths.
5. CopyObject 'at-limit' -> a new key: expect 200, a destination of 5368709120 bytes, and the source's bytes at the head (bytes=0-63), midpoint and tail (bytes=-64) ranges.
6. CopyObject 'over-limit' -> a new key: expect HTTP 400 with code 'InvalidRequest' and message 'The specified copy source is larger than the maximum allowable size for a copy source: 5368709120', then HeadObject 404 on the destination and the source still at 5368709121 bytes.
7. Against the emulator nothing on this path answers inside the budget.
8. Re-replay: s3.copy-object-refuses-a-source-one-byte-over-5-gib-and-copies-one-at-5-gib.
