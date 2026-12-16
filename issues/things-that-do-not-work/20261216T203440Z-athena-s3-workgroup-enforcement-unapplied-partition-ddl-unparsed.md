Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__s3.add-existing-partition-without-if-not-exists-rejected athena__s3.bucket-policy-requiring-an-encryption-header-fails-an-unencrypted-result-write athena__s3.drop-partition-of-an-absent-value-succeeds-and-keeps-the-existing-partition athena__s3.enforcing-workgroup-rejects-ctas-external-location athena__s3.enforcing-workgroup-rejects-session-s3-logging-override athena__s3.file-size-and-modified-time-columns-follow-the-s3-object athena__s3.flexible-retrieval-and-deep-archive-objects-skipped-while-instant-retrieval-read athena__s3.partition-set-location-moves-reads-to-the-new-prefix-and-keeps-old-objects athena__s3.spark-session-s3-logs-are-encrypted-with-the-session-kms-key
Issue-Key: athena__s3.add-existing-partition-without-if-not-exists-rejected|run#31|AssertionError|assert status.get("AthenaError") == _REFUSAL, (
Issue-Key: athena__s3.bucket-policy-requiring-an-encryption-header-fails-an-unencrypted-result-write|run#15|AssertionError|assert sealed["Status"]["State"] == "SUCCEEDED", (
Issue-Key: athena__s3.drop-partition-of-an-absent-value-succeeds-and-keeps-the-existing-partition|run#8|AssertionError|assert (status["State"], status.get("AthenaError")) == ("SUCCEEDED", None), (
Issue-Key: athena__s3.enforcing-workgroup-rejects-ctas-external-location|_refusal#17|AssertionError|raise AssertionError(f"the call was accepted where a refusal was expected: {answer!r}")
Issue-Key: athena__s3.enforcing-workgroup-rejects-session-s3-logging-override|_refusal#19|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: athena__s3.file-size-and-modified-time-columns-follow-the-s3-object|_epoch_s#17|AssertionError|assert zone == "UTC", f"$file_modified_time was not rendered in UTC: {athena_ts!r}"
Issue-Key: athena__s3.flexible-retrieval-and-deep-archive-objects-skipped-while-instant-retrieval-read|run#22|AssertionError|assert first == ["1", "3"], (
Issue-Key: athena__s3.spark-session-s3-logs-are-encrypted-with-the-session-kms-key|_session_state#25|AssertionError|raise AssertionError(f"session still {state!r} after {budget_s:.0f}s")
Issue-Related: 20261216T203440Z-athena-the-query-engine-rejects-or-mis-evaluates.md
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.s3#AmazonS3
Issue-Commit: cb2cb644624ce3019c8f7e040d04c430faaf701d

# athena__s3: workgroup enforcement unapplied, partition DDL unparsed, result-write encryption header missing, archived objects read, $file_modified_time not UTC and Spark sessions stuck CREATING (9 causes)

> _Note: this issue was identified against the code base at commit `cb2cb644624ce3019c8f7e040d04c430faaf701d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQueryExecution

## Description
Nine net-new root causes where Athena's interaction with S3 diverges.

Cause 1 of 9: the duplicate-partition message carries the partition spec.
AWS: ALTER TABLE ... ADD PARTITION for a partition that already exists (without IF NOT EXISTS) fails with AthenaError ErrorCategory 2, ErrorType 1006 and ErrorMessage 'Partition already exists.' — entirely fixed text, no values.
Emulator: 'Partition already exists: dt=1.'
Fix: that DDL error's message.
Traces: athena__s3.add-existing-partition-without-if-not-exists-rejected

Cause 2 of 9: Athena writes query results without the server-side-encryption request header.
AWS: when the result configuration asks for SSE_S3, Athena sends x-amz-server-side-encryption on the result PUT, so a bucket policy that denies writes lacking that header still admits the write and the query SUCCEEDS.
Emulator: the query ends FAILED with StateChangeReason/AthenaError.ErrorMessage 'Access denied when writing to location: s3://<bucket>/<prefix>/<query-id>.csv' — the result write is refused by the header-requiring policy because the header is absent.
Why: every workgroup pointing at a bucket that mandates encryption headers (a common guardrail) can never run a query.
Fix: the result writer's S3 PUT (send the SSE header implied by ResultConfiguration.EncryptionConfiguration).
Traces: athena__s3.bucket-policy-requiring-an-encryption-header-fails-an-unencrypted-result-write

Cause 3 of 9: ALTER TABLE ... DROP PARTITION is a syntax error.
AWS: dropping a partition value the table does not have succeeds (it is a no-op) and leaves the existing partitions intact.
Emulator: FAILED with AthenaError {'ErrorCategory': 2, 'ErrorType': 1000, 'ErrorMessage': 'near "(": syntax error in ALTER TABLE `<db>`.`trees` DROP PARTITION (dt=\'9\') at offset 72'}.
Fix: the DDL grammar for ALTER TABLE ... DROP PARTITION.
Traces: athena__s3.drop-partition-of-an-absent-value-succeeds-and-keeps-the-existing-partition

Cause 4 of 9: an enforcing workgroup does not reject a CTAS external_location.
AWS: with EnforceWorkGroupConfiguration=true, StartQueryExecution of a CTAS carrying an external_location property is refused InvalidRequestException "The Create Table As Select query failed because it was submitted with an 'external_location' property to an Athena Workgroup that enforces a centralized output location for all queries. Please remove the 'external_location' property and resubmit the query." (entirely fixed text) and nothing is written at that location.
Emulator: accepted — HTTP 200 with a QueryExecutionId, and the query writes outside the enforced location.
Why: the central-output guardrail an enforcing workgroup exists for is bypassed.
Fix: the StartQueryExecution enforcement check for CTAS properties.
Traces: athena__s3.enforcing-workgroup-rejects-ctas-external-location

Cause 5 of 9: an enforcing workgroup does not reject a session MonitoringConfiguration override.
AWS: StartSession carrying MonitoringConfiguration against a workgroup with EnforceWorkGroupConfiguration=true is refused InvalidRequestException 'MonitoringConfiguration cannot be specified when workgroup enforces its configuration' and no session is created; after EnforceWorkGroupConfiguration is set to false the same request is accepted.
Emulator: accepted — HTTP 200 {'SessionId': 's-...', 'State': 'CREATING'}.
Fix: the StartSession enforcement check.
Traces: athena__s3.enforcing-workgroup-rejects-session-s3-logging-override

Cause 6 of 9: $file_modified_time is rendered in local time.
AWS: the hidden $file_modified_time column is a timestamp in UTC, rendered with a UTC zone, and tracks the S3 object's LastModified.
Emulator: rendered as '2026-12-16 20:11:14.494' with no UTC zone — the value is the host's local clock reading.
Why: time filters on the column are off by the host offset.
Fix: the $file_modified_time projection's timestamp formatting.
Traces: athena__s3.file-size-and-modified-time-columns-follow-the-s3-object

Cause 7 of 9: archived storage classes are read instead of skipped.
AWS: Athena skips objects in GLACIER (Flexible Retrieval) and DEEP_ARCHIVE and reads STANDARD and GLACIER_IR, so only the retrievable rows come back.
Emulator: all four rows were returned ['1','2','3','4'] where ['1','3'] is correct.
Why: queries return rows that cannot be read in AWS, hiding a restore requirement.
Fix: the S3 object lister's storage-class filter in the table reader.
Traces: athena__s3.flexible-retrieval-and-deep-archive-objects-skipped-while-instant-retrieval-read

Cause 8 of 9: ALTER TABLE ... PARTITION ... SET LOCATION is refused at submission.
AWS: StartQueryExecution accepts ALTER TABLE <t> PARTITION (dt='...') SET LOCATION 's3://...'; subsequent reads come from the new prefix while the old objects stay in place.
Emulator: HTTP 400 InvalidRequestException "line 1:76: mismatched input 'SET'" — fixed text 'line <line>:<col>: mismatched input ' with the position and token from the request.
Fix: the SQL grammar used by the StartQueryExecution pre-parse.
Traces: athena__s3.partition-set-location-moves-reads-to-the-new-prefix-and-keeps-old-objects

Cause 9 of 9: a Spark session does not settle out of CREATING.
AWS: a session started in a Spark workgroup reaches IDLE, after which GetSession reports its MonitoringConfiguration (including the S3 log location and KmsKey) and the driver's log objects land encrypted under that key.
Emulator: GetSessionStatus still reported State 'CREATING' when the check gave up; nothing behind it (the KmsKey echo, the encrypted log objects) is observable. Note the check reached this wait with its wall budget already spent, so it polled once — the divergence recorded is that the session was still CREATING, and the same StartSession path also mints a wrong-format SessionId.
Fix: the Spark session lifecycle in the StartSession/GetSessionStatus handlers (a created session must progress to IDLE).
Traces: athena__s3.spark-session-s3-logs-are-encrypted-with-the-session-kms-key

## Evidence
1. expected AthenaError ErrorMessage 'Partition already exists.' | got 'Partition already exists: dt=1.' (category 2, type 1006 in both).
2. expected the SSE_S3 query to SUCCEED under a policy requiring x-amz-server-side-encryption | got FAILED 'Access denied when writing to location: s3://<bucket>/sealed/<query-id>.csv'.
3. expected SUCCEEDED (no-op drop) | got FAILED 'near "(": syntax error in ALTER TABLE `<db>`.`trees` DROP PARTITION (dt=\'9\') at offset 72'.
4. expected ('InvalidRequestException', "The Create Table As Select query failed because it was submitted with an 'external_location' property to an Athena Workgroup that enforces a centralized output location for all queries. Please remove the 'external_location' property and resubmit the query.") | got HTTP 200 {'QueryExecutionId': '...'}.
5. expected ('InvalidRequestException', 'MonitoringConfiguration cannot be specified when workgroup enforces its configuration') | got HTTP 200 {'SessionId': 's-...', 'State': 'CREATING'}.
6. expected a UTC-zoned timestamp | got '2026-12-16 20:11:14.494' (no UTC zone).
7. expected ['1', '3'] | got ['1', '2', '3', '4'].
8. expected the ALTER to run | got InvalidRequestException "line 1:76: mismatched input 'SET'".
9. expected State IDLE | got 'CREATING'.

## Steps to Reproduce
1. ALTER TABLE t ADD PARTITION (dt='1') twice without IF NOT EXISTS.
2. Put a bucket policy denying s3:PutObject without x-amz-server-side-encryption, point a workgroup's ResultConfiguration at it with EncryptionConfiguration SSE_S3, and run any SELECT.
3. ALTER TABLE `<db>`.`trees` DROP PARTITION (dt='9') for a value the table does not have.
4. CreateWorkGroup with EnforceWorkGroupConfiguration=true, then StartQueryExecution of CREATE TABLE ... WITH (external_location='s3://<bucket>/chosen/') AS SELECT 5 AS id.
5. Against the same enforcing (Spark) workgroup, StartSession with MonitoringConfiguration={'S3LoggingConfiguration': {...}}.
6. SELECT "$file_modified_time" FROM <table>.
7. Put four objects under one prefix with storage classes STANDARD, GLACIER, GLACIER_IR, DEEP_ARCHIVE and SELECT from the table over that prefix.
8. StartQueryExecution("ALTER TABLE <t> PARTITION (dt='1') SET LOCATION 's3://<bucket>/new/'").
9. StartSession on a Spark workgroup and poll GetSessionStatus for IDLE.
