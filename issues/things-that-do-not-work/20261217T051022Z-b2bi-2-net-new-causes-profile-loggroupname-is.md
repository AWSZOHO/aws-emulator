Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: b2bi.list-profiles-item-agrees-with-get-profile b2bi.start-transformer-job-input-key-names-prefix-rejected
Issue-Shape-Id: com.amazonaws.b2bi#B2BI
Issue-Key: b2bi.list-profiles-item-agrees-with-get-profile|run#10|AssertionError|assert re.fullmatch(want_group, log_group), (
Issue-Key: b2bi.start-transformer-job-input-key-names-prefix-rejected|run#19|AssertionError|assert got == want, f"input key {_FOLDER!r}: expected {want!r}, got {got!r}"
Issue-Finder-Service: com.amazonaws.b2bi#B2BI
Issue-Trace-Services: com.amazonaws.b2bi#B2BI
Issue-Commit: 835d9048498e92936632bb4d757b2c108fae73b2

# b2bi: 2 net-new causes — profile logGroupName is not the vended log group, and StartTransformerJob accepts a folder-shaped inputFile key as a missing object

> _Note: this issue was identified against the code base at commit `835d9048498e92936632bb4d757b2c108fae73b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProfile

## Description
Two independent defects in the b2bi control/data plane, both reached on operations that DO answer (so neither is a bootstrap gap). Neither is covered by an open issue: 20261217T035410Z-b2bi-s3-... covers StartTransformerJob's NULL-outputLocation validation sentence, the output-document naming and the missing X12 acknowledgements, all of which are different causes from cause 2 below (an inputFile key that names a folder); 20261216T185051Z (CreateStarterMappingTemplate) and the two CloudFormation/events issues are unrelated.

Cause 1 of 2: a logging-enabled profile's logGroupName is a locally invented name instead of the per-profile vended log group.
AWS: Smithy — CreateProfile/GetProfile/ListProfiles output member `logGroupName` (LogGroupName, @length 1..512), documented only as "Returns the name of the logging group", so the format is recorded behavior only: when `logging=ENABLED`, B2BI vends one CloudWatch Logs group per profile named `/aws/vendedlogs/b2bi/profile/<profileId>` — fixed text `/aws/vendedlogs/b2bi/profile/`, with the single variable part being the profileId the same response returns. The same value is reported identically by CreateProfile, GetProfile and every ListProfiles entry for that profile.
Emulator: CreateProfile returns a logGroupName of the shape `b2bi/<profileId>-Logs` (one run: `b2bi/p-b259eb1055b960736-Logs`; the id is per-run, the SHAPE — no `/aws/vendedlogs/` prefix, no `/profile/` segment, a trailing `-Logs` suffix — is the defect), so it is neither in the vendedlogs namespace nor the group AWS creates.
Why: a client that reads logGroupName and then calls CloudWatch Logs (DescribeLogStreams/GetLogEvents/PutRetentionPolicy) against it, or that grants/filters on the `/aws/vendedlogs/b2bi/*` resource prefix in IAM, addresses a group that does not exist in the vendedlogs namespace; log-retention and log-cleanup automation keyed on that prefix silently matches nothing.
Fix: CreateProfile's handler / profile state — the log-group name minted when `logging=ENABLED`, and the value echoed by GetProfile and ListProfiles.
Traces: b2bi.list-profiles-item-agrees-with-get-profile.

Cause 2 of 2: StartTransformerJob accepts an inputFile key that ends in `/` and refuses it as a missing object instead of rejecting it as not a file name.
AWS: Smithy — StartTransformerJob input `inputFile` (S3Location) is @required and the operation models both ValidationException (400) and ResourceNotFoundException (404); recorded behavior only for which one applies: a key whose last character is `/` names a folder, not a document, and is refused at input validation with `ValidationException` and the message `inputFile key is not a file name` (entirely fixed text — no request or state values appear in it), BEFORE any S3 lookup, and no output object is written. A key naming a real document under that same folder is accepted and runs.
Emulator: skips that shape check, goes straight to the object lookup and refuses the request with `ResourceNotFoundException` and the message `The S3 object s3://<bucket>/<key> does not exist` (one run: `The S3 object s3://sim2real-b2bi-fold-a3e8945d81f2/drop/2024-02/ does not exist`; the bucket/key are from the request, the wrapper text is the emulator's) — a 404 with a not-found code where AWS returns a 400 ValidationException.
Why: a client cannot distinguish "you passed a prefix instead of a file" from "the object is not there yet". Pipelines that retry ResourceNotFoundException (waiting for an upload to land) will retry a permanently malformed request forever, and error handling branching on ValidationException vs ResourceNotFoundException takes the wrong branch.
Fix: StartTransformerJob's input validation — reject an `inputFile.key` ending in `/` with ValidationException before the S3 existence check in the handler.
Traces: b2bi.start-transformer-job-input-key-names-prefix-rejected.

## Evidence
Cause 1 — expected logGroupName to fullmatch `/aws/vendedlogs/b2bi/profile/<profileId>`; got `b2bi/p-b259eb1055b960736-Logs` (AssertionError: "a logging profile's logGroupName is 'b2bi/p-b259eb1055b960736-Logs', not the per-profile vended log group"), from check b2bi.list-profiles-item-agrees-with-get-profile.

Cause 2 — StartTransformerJob with inputFile.key='drop/2024-02/' expected ('ValidationException', 'inputFile key is not a file name'); got ('ResourceNotFoundException', 'The S3 object s3://sim2real-b2bi-fold-a3e8945d81f2/drop/2024-02/ does not exist'), from check b2bi.start-transformer-job-input-key-names-prefix-rejected.

## Steps to Reproduce
Cause 1:
1. CreateProfile(name=<unique>, phone='+14155550123', email='trading@example.com', businessName='Example Supplies', logging='ENABLED').
2. Read `logGroupName` from the response (and from GetProfile / the ListProfiles entry for that profileId): it is `b2bi/<profileId>-Logs` rather than `/aws/vendedlogs/b2bi/profile/<profileId>`.

Cause 2:
1. Create a bucket and PutObject one X12 4010 850 interchange at key `drop/2024-02/order-5120.x12`.
2. CreateTransformer(inputConversion X12 / X12_850 / VERSION_4010, mapping JSONATA `$`), then UpdateTransformer(status='active').
3. Call StartTransformerJob(inputFile={bucketName, key: 'drop/2024-02/'}, outputLocation={bucketName, key: 'parsed/'}, transformerId) and read the error code and message: ResourceNotFoundException / "The S3 object ... does not exist" instead of ValidationException / "inputFile key is not a file name".
