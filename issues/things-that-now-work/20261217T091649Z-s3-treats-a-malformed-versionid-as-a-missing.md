Issue-Source: trace-sweep-divergence
Issue-Trace: s3-version-addressed-tags-acls-retention-and-torrents
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-version-addressed-tags-acls-retention-and-torrents s3-version-id-shapes s3-version-ids
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|GetObjectTagging|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|GetObjectTagging|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|GetObjectTagging|4xx->4xx|$.Error.Code
Issue-Key: s3|GetObjectTagging|4xx->4xx|$.Error.Message
Issue-Key: s3|GetObjectTagging|4xx->4xx|status
Issue-Key: s3|GetObjectAcl|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|GetObjectAcl|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|GetObjectAcl|4xx->4xx|$.Error.Code
Issue-Key: s3|GetObjectAcl|4xx->4xx|$.Error.Message
Issue-Key: s3|GetObjectAcl|4xx->4xx|status
Issue-Key: s3|PutObjectTagging|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|PutObjectTagging|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|PutObjectTagging|4xx->4xx|$.Error.Code
Issue-Key: s3|PutObjectTagging|4xx->4xx|$.Error.Message
Issue-Key: s3|PutObjectTagging|4xx->4xx|status
Issue-Related: 20261102T111455Z-s3-refusal-envelopes-omit-aws-contextual-error-members.md
Issue-Related: 20261217T091649Z-s3-conditional-headers-are-mis-evaluated-on-reads.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 7335d759b0cd7c46e60a488b9da5cbefdc40143e

# s3 treats a malformed versionId as a missing version instead of refusing it

> _Note: this issue was identified against the code base at commit `7335d759b0cd7c46e60a488b9da5cbefdc40143e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObjectTagging

## Description
Four net-new causes, one fault: for a versionId query value that is not a well-formed S3 version id, AWS refuses the argument before looking the version up, while the emulator looks it up and reports the version (or key) missing. S3 models no errors, so this is recorded behavior only: the recorded AWS response is 400 'InvalidArgument', 'Invalid version id specified' with <ArgumentName> 'versionId' (fixed text, the query member's name) and <ArgumentValue> the rejected value from the request. The emulator answers 404 with 'NoSuchVersion'/'The specified version does not exist.' (or 'NoSuchKey'/'The specified key does not exist.') and neither contextual member. The status diverges 400 -> 404 in all four.

Cause 1 of 4: GetObjectTagging?versionId=<malformed>. Fix: GetObjectTagging versionId validation (before version lookup). Traces: s3-version-addressed-tags-acls-retention-and-torrents#task#12 (+2 steps).

Cause 2 of 4: GetObjectAcl?versionId=<malformed>. Fix: GetObjectAcl versionId validation. Traces: s3-version-addressed-tags-acls-retention-and-torrents#task#15.

Cause 3 of 4: DeleteObject?versionId=<malformed> — here the emulator answers NoSuchKey rather than NoSuchVersion, so it does not even report the right resource. Fix: DeleteObject versionId validation. Traces: s3-version-id-shapes#task#29.

Cause 4 of 4: PutObjectTagging?versionId=<malformed>. Fix: PutObjectTagging versionId validation. Traces: s3-version-id-shapes#task#31.

Why: 404 is retriable-looking and means 'this version was deleted'; a client that reads it will conclude the object version is gone and may re-upload or stop, instead of correcting a version id it passed in wrong. A shared versionId syntax check at the query-parsing stage of all version-addressed operations fixes all four.

## Evidence
Four mismatch clusters (expected -> actual):
1. s3-version-addressed-tags-acls-retention-and-torrents#task#12 GetObjectTagging: 400 InvalidArgument/'Invalid version id specified'/ArgumentName 'versionId'/ArgumentValue -> 404 NoSuchVersion/'The specified version does not exist.', members absent (3 steps).
2. ...#task#15 GetObjectAcl: same divergence.
3. s3-version-id-shapes#task#29 DeleteObject: 400 InvalidArgument -> 404 NoSuchKey/'The specified key does not exist.'
4. s3-version-id-shapes#task#31 PutObjectTagging: 400 InvalidArgument -> 404 NoSuchVersion.

## Steps to Reproduce
Replay the listed fixture steps. Equivalently: GET /<key>?tagging&versionId=not-a-version on a versioned bucket — AWS answers 400 InvalidArgument 'Invalid version id specified' with ArgumentName/ArgumentValue, the emulator answers 404 NoSuchVersion.
