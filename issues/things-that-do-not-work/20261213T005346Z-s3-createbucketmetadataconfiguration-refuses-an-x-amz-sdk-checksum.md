Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.metadata-configuration-unlisted-checksum-algorithm-hint-ignored
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.metadata-configuration-unlisted-checksum-algorithm-hint-ignored|run#14|AssertionError|assert code == "BadDigest", f"a mismatched CRC32 beside the unlisted hint answered {code!r} ({msg!r})"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 463efd2bd0c6e5178c289af27f6eb5bb6819360a

# s3 CreateBucketMetadataConfiguration refuses an x-amz-sdk-checksum-algorithm hint outside the enum instead of verifying the supplied checksum (InvalidRequest where AWS answers BadDigest)

> _Note: this issue was identified against the code base at commit `463efd2bd0c6e5178c289af27f6eb5bb6819360a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBucketMetadataConfiguration

## Description
1 net-new root cause on the service heading s3 from the replay of simparity-behavioral-aws-v1. A fixer must close this one cause before submitting.

Cause 1 of 1: CreateBucketMetadataConfiguration rejects the request on the value of the x-amz-sdk-checksum-algorithm hint, so it never reaches the checksum verification AWS performs, and the refusal carries the wrong status class, error code and message. Failing check: s3.metadata-configuration-unlisted-checksum-algorithm-hint-ignored.

AWS:      Smithy (services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json) models CreateBucketMetadataConfiguration as POST /{Bucket}?metadataConfiguration with input member ChecksumAlgorithm -> enum com.amazonaws.s3#ChecksumAlgorithm bound to the request header x-amz-sdk-checksum-algorithm, and the operation carries httpChecksum{requestAlgorithmMember: ChecksumAlgorithm, requestChecksumRequired: true}. The model states no refusal for an out-of-enum hint on this operation (the operation's modeled `errors` list is empty). Recorded behavior for THIS operation: the hint naming no documented algorithm is ignored and the checksum actually carried on the request is what S3 verifies — a request carrying a valid x-amz-checksum-crc32 beside the unlisted hint is ACCEPTED (HTTP 200, the journal table is created), and the same request whose x-amz-checksum-crc32 does not match the body is refused with error code BadDigest and the message 'The CRC32 you specified did not match the calculated checksum.' That sentence is wholly fixed text apart from the algorithm name, which is taken from the checksum header the request carried (CRC32 here because the request sent x-amz-checksum-crc32); RequestId and HostId are the only per-run values. After that refusal nothing is created: GetBucketMetadataConfiguration answers error code MetadataConfigurationNotFound with the message 'The metadata configuration was not found'.
Emulator: the request is refused on the hint alone, before the checksum is compared. The emulator answers error code InvalidRequest with the message 'Value for x-amz-sdk-checksum-algorithm header is invalid.' for a request whose x-amz-checksum-crc32 is deliberately wrong — so the mismatched checksum is never diagnosed, and by the same rule a request with a CORRECT checksum beside the unlisted hint is refused where AWS accepts it and builds the journal table. Both halves of the recorded behavior are therefore unreachable on the emulator.
Why:      a client that relies on S3's upload-integrity contract (https://docs.aws.amazon.com/AmazonS3/latest/userguide/checking-object-integrity-upload.html) handles BadDigest by recomputing the checksum and retrying the same request; InvalidRequest is a non-retryable 'your request is malformed' signal, so the retry loop is never entered and a genuine corruption is reported as a client API misuse. Conversely, a client or proxy that forwards an algorithm hint the emulator does not recognise has a well-formed, correctly-checksummed metadata-configuration create refused outright, so the journal table is never provisioned and any workflow waiting for it stalls.
Fix:      the CreateBucketMetadataConfiguration handler's request-validation step and its checksum verification: this operation must not gate on the x-amz-sdk-checksum-algorithm enum value — it must verify the checksum header actually present on the request and, on a mismatch, emit S3's BadDigest refusal with the 'The <ALGORITHM> you specified did not match the calculated checksum.' sentence (algorithm taken from the checksum header sent), leaving no metadata configuration behind so the subsequent read still answers MetadataConfigurationNotFound 'The metadata configuration was not found'.
IMPORTANT, do not over-generalise the fix: the out-of-enum hint IS a refusal on other S3 operations, and that opposite divergence is already carried by the open issues 20261209T095855Z-s3-2-net-new-causes-an-x-amz.md (DeleteObjects, PutBucketCors, PutBucketPolicy, PutBucketTagging, PutObjectTagging) and 20261210T225400Z-s3-refusal-fidelity-8-net-new-causes-across.md (UploadPart, PutObjectAnnotation), where the emulator wrongly ACCEPTS it. Neither of those issues names CreateBucketMetadataConfiguration and neither covers this cause; the per-operation behavior differs and a single global rule in the shared header parser cannot satisfy both, so the gate must be kept per-operation.
Traces:   s3.metadata-configuration-unlisted-checksum-algorithm-hint-ignored

Not re-filed here: the other surviving s3 failure in this replay, s3.replication-prefix-rules-route-each-object-by-its-filter-whatever-the-priority ('45s left cannot hold the 10s absence window'), is already carried verbatim as Cause 2 of the OPEN issue 20261209T095855Z-s3-2-net-new-causes-an-x-amz.md (same check id, same assertion, same frame). It is deliberately left to that issue rather than duplicated as a second work item.

## Evidence
Failing check (verdict mismatch) from the replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 3094/3434 passed (90.1%), 279 mismatched, 61 errored; bootstrap_signal false and s3 passed 1443/1548 checks, so S3 answered every call.

s3.metadata-configuration-unlisted-checksum-algorithm-hint-ignored, actual (emulator):
  File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
  File "check_s3_metadata_configuration_unlisted_checksum_algorithm_hint_ignored.py", line 128, in run
    assert code == "BadDigest", f"a mismatched CRC32 beside the unlisted hint answered {code!r} ({msg!r})"
  AssertionError: a mismatched CRC32 beside the unlisted hint answered 'InvalidRequest' ('Value for x-amz-sdk-checksum-algorithm header is invalid.')

The check had already verified, from the bytes that went on the wire, that the request carried the unlisted hint and a non-matching checksum: it asserts hint == 'SHA3' and crc != body_crc on the captured before-send request before it asserts on the answer. So the request the emulator refused is exactly the one AWS answers BadDigest for.

Expected (AWS), as the check asserts:
  - error code BadDigest
  - message 'The CRC32 you specified did not match the calculated checksum.'
  - then GetBucketMetadataConfiguration on the same bucket: error code MetadataConfigurationNotFound, message 'The metadata configuration was not found'
  - then the identical request with a MATCHING x-amz-checksum-crc32 and the same unlisted hint succeeds, and the journal table settles TableStatus ACTIVE, TableName 'journal', RecordExpiration {'Expiration': 'DISABLED'}

Actual (emulator): error code InvalidRequest, message 'Value for x-amz-sdk-checksum-algorithm header is invalid.' — the hint is gated before the checksum is compared.

The bucket name, the particular unlisted hint value ('SHA3'), the request id and the host id are per-run values filling the template; the error code, the fixed message text and the fact that the checksum (not the hint) is what decides the answer are the requirements. Smithy citation: CreateBucketMetadataConfiguration input member ChecksumAlgorithm -> enum ChecksumAlgorithm on header x-amz-sdk-checksum-algorithm; httpChecksum{requestAlgorithmMember: ChecksumAlgorithm, requestChecksumRequired: true}; modeled errors list empty.

## Steps to Reproduce
1. git clone the repo, build and boot the emulator from that checkout, then replay simparity-behavioral-aws-v1 (check s3.metadata-configuration-unlisted-checksum-algorithm-hint-ignored).
2. CreateBucket with CreateBucketConfiguration.LocationConstraint set to the run's Region.
3. Call CreateBucketMetadataConfiguration on that bucket with MetadataConfiguration = {"JournalTableConfiguration": {"RecordExpiration": {"Expiration": "DISABLED"}}} and ChecksumAlgorithm="CRC32" so the SDK computes a valid x-amz-checksum-crc32. In a before-sign hook, replace the x-amz-sdk-checksum-algorithm header with a value outside the ChecksumAlgorithm enum (e.g. 'SHA3') AND replace x-amz-checksum-crc32 with a checksum that does not match the body.
4. Observe the refusal carries error code InvalidRequest and message 'Value for x-amz-sdk-checksum-algorithm header is invalid.'. Expected: error code BadDigest with message 'The CRC32 you specified did not match the calculated checksum.'.
5. Call GetBucketMetadataConfiguration on the same bucket and confirm nothing was created: expected error code MetadataConfigurationNotFound, message 'The metadata configuration was not found'.
6. Repeat step 3 keeping the unlisted hint but leaving the SDK-computed, MATCHING x-amz-checksum-crc32 in place. Expected: the call succeeds and GetBucketMetadataConfiguration eventually reports the journal table TableStatus ACTIVE, TableName 'journal', RecordExpiration {'Expiration': 'DISABLED'}. Confirm the emulator does not refuse this request on the hint.
7. Re-replay s3.metadata-configuration-unlisted-checksum-algorithm-hint-ignored to confirm the fix, and re-replay the checks listed in 20261209T095855Z-s3-2-net-new-causes-an-x-amz.md and 20261210T225400Z-s3-refusal-fidelity-8-net-new-causes-across.md to confirm the per-operation gate for the other operations was not removed.
