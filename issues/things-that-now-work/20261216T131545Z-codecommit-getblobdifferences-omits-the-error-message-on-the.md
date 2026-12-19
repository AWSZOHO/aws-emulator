Issue-Source: trace-sweep-divergence
Issue-Trace: codecommit-blob-differences-after-blob-required
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codecommit-blob-differences-after-blob-required
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit|GetBlobDifferences|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: d007f6638e4311146672ff5926e5159f21782ad2

# CodeCommit GetBlobDifferences omits the error message on the missing-afterBlobId refusal

> _Note: this issue was identified against the code base at commit `d007f6638e4311146672ff5926e5159f21782ad2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBlobDifferences

## Description
One cause.

Cause 1 of 1: GetBlobDifferences rejects a request that omits the required afterBlobId with the right HTTP status and error type but with no error message member at all.

AWS: Smithy: GetBlobDifferences input member afterBlobId targets ObjectId and is @required; the operation's modeled errors include BlobIdRequiredException (errorKind client, httpError 400), whose only member is `message` ("Any message associated with the exception", shape doc: "A blob ID is required, but was not specified."). The recorded response for a call that omits afterBlobId is HTTP 400 carrying the error type plus message 'afterBlobId is required.' — that whole string is fixed text apart from the member name, which is the input member the caller omitted (so the same rule produces 'repositoryName is required.' for the RepositoryNameRequiredException case). AWS always populates `message` on this error class.

Emulator: HTTP 400 (status matches) and the error type matches, but `$.message` is absent from the body entirely (expected 'afterBlobId is required.', got None).

Why: every AWS SDK surfaces this error to the caller as its message string; with the member omitted the client raises an exception whose message is empty, so logs, retries keyed on the human-readable reason, and any user-facing report of a malformed request say nothing about which required member was missing. A shape-strict consumer that models `message` as present also fails to deserialize the error consistently with AWS.

Fix: the GetBlobDifferences input validation must construct BlobIdRequiredException with its `message` populated as '<memberName> is required.' (member name from the omitted required input member) rather than raising the bare error type; if the shared required-member validator drops the message, fix it there so every *RequiredException on this service carries it.

Traces: codecommit-blob-differences-after-blob-required#task#5.

Not covered by the open issue "CodeCommit pull-request and batch operations return the wrong status and response shape" (20261209T140712Z-codecommit-pull-request-and-batch-operations-return-the.md): that bundle's eight causes are status/shape/state faults on other operations and it carries no replay key for this step.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (emulator up; 844 steps, 824 passed, 20 mismatched):
- fixture codecommit-blob-differences-after-blob-required, step task#5, operation GetBlobDifferences, verdict mismatch: expected status 400, got 400; $.message: missing (expected 'afterBlobId is required.', got None).
Smithy model consulted: services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json — GetBlobDifferencesInput.afterBlobId @required; errors include BlobIdRequiredException (client, httpError 400) whose sole member is `message`.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Fixture codecommit-blob-differences-after-blob-required, step task#5: call GetBlobDifferences with a valid repositoryName and no afterBlobId.
3. Observe HTTP 400 with the error type but no `message` member; AWS returns HTTP 400 with message 'afterBlobId is required.'.
