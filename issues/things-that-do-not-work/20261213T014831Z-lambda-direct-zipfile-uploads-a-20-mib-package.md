Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.create-function-twenty-mib-zipfile-runs-with-matching-code-size lambda.update-function-code-twenty-mib-zip-runs-and-publishes-its-own-sha256 lambda.publish-layer-version-twenty-mib-zipfile-serves-its-bytes lambda.update-function-code-zip-over-the-direct-upload-request-ceiling-rejected lambda.zipfile-just-over-fifty-mib-rejected-on-create-and-update
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|CreateFunction|413
Issue-Key: lambda|UpdateFunctionCode|413
Issue-Key: lambda|PublishLayerVersion|413
Issue-Key: lambda.update-function-code-zip-over-the-direct-upload-request-ceiling-rejected|run#19|AssertionError|assert got == want, f"a {len(oversized)}-byte zip was answered {got!r}, expected {want!r}"
Issue-Key: lambda.zipfile-just-over-fifty-mib-rejected-on-create-and-update|_poll_settled#13|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 0d95e0d5a13d0c0f973fb89b60d222926c05f3e3

# lambda: direct ZipFile uploads — a 20 MiB package is refused with a bare HTTP 413, the over-ceiling refusal carries no error code, and a ~50 MiB package never leaves Pending (3 causes)

> _Note: this issue was identified against the code base at commit `0d95e0d5a13d0c0f973fb89b60d222926c05f3e3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateFunctionCode

## Description
Three net-new causes in the Lambda code-package upload path. Related but NOT covered by the open issue 20261110T000000Z-lambda-oversize-createfunction-request-refused-without-an-error-code.md (that one owns lambda.account-settings-limits-drive-enforcement only) or by 20261107T212447Z-lambda-6-net-new-causes-timeout-error-text-oversize.md; neither owns the replay keys listed here.

Cause 1 of 3: a 20 MiB direct ZipFile upload is refused outright with a bare HTTP 413.
AWS: CreateFunction (POST /2015-03-31/functions), UpdateFunctionCode (PUT /2015-03-31/functions/{FunctionName}/code) and PublishLayerVersion (POST /2018-10-31/layers/{LayerName}/versions) all accept a base64 ZipFile/Content.ZipFile blob in the request body. Smithy: UpdateFunctionCode.ZipFile -> Blob (no @length), PublishLayerVersion.Content -> LayerVersionContentInput, CreateFunction.Code -> FunctionCode; none of the three models a size ceiling, and the only size-related modelled errors are CodeStorageExceededException (400) and InvalidParameterValueException (400). AWS's documented direct-upload limit is 50 MB of zipped package, so a 20 MiB package must be accepted and the function/layer created, with CodeSize reporting the package's byte count and CodeSha256 the package's own digest. Recorded behavior: all three calls succeed on real AWS.
Emulator: every one of the three operations answers `botocore.exceptions.ClientError: An error occurred (413) when calling the <Op> operation:` — an HTTP 413 whose error code is the literal status string and whose message is empty. No function, version or layer version is created.
Why: a client cannot deploy any realistically sized deployment package. Every SDK surfaces the failure as an unmodelled `413` ClientError rather than a retriable/actionable Lambda error, so packaging, layer publishing and code-update flows all break at a size far below AWS's limit.
Fix: the HTTP body/request-size ceiling applied in front of the Lambda control-plane handlers for CreateFunction, UpdateFunctionCode and PublishLayerVersion — it must admit at least AWS's 50 MB zipped direct-upload size before the handler runs.
Traces: lambda.create-function-twenty-mib-zipfile-runs-with-matching-code-size, lambda.update-function-code-twenty-mib-zip-runs-and-publishes-its-own-sha256, lambda.publish-layer-version-twenty-mib-zipfile-serves-its-bytes.

Cause 2 of 3: a request that genuinely exceeds the direct-upload ceiling is refused with an empty error code and message.
AWS: recorded behavior only (no modelled shape — the Smithy model has no RequestEntityTooLargeException; the closest modelled shapes are RequestTooLargeException and InvalidRequestContentException, neither of which AWS uses here). The recording shows HTTP 413 with error code `RequestEntityTooLargeException` and message `Request must be smaller than <ceiling> bytes for the <OperationName> operation`. Fixed text: "Request must be smaller than " ... " bytes for the " ... " operation"; variable parts: the ceiling in bytes (70167211 for the direct-upload request ceiling) and the operation name taken from the request.
Emulator: answers `('413', '', 413)` — status 413 with the error code set to the string "413" and an empty message.
Why: a client cannot distinguish "your package is too big" from an arbitrary proxy/gateway refusal; the error code SDKs match on is absent, so no retry/compaction logic fires and the message naming the actual limit never reaches the caller.
Fix: the request-size guard's error serializer for UpdateFunctionCode (and its siblings) must emit the error code and the limit-naming message, not a bare status.
Traces: lambda.update-function-code-zip-over-the-direct-upload-request-ceiling-rejected.

Cause 3 of 3: a function created from a package near the 50 MiB limit never leaves State=Pending.
AWS: Smithy: CreateFunction output FunctionConfiguration.State -> State enum with StateReason/StateReasonCode; AWS transitions a newly created zip function from Pending to Active (or to Failed with a StateReasonCode) and the transition is what makes the function invocable. Recorded behavior: the function settles before the check's next step.
Emulator: the function's State is still `'Pending'` with no LastUpdateStatus when the check's settle poll gives up (`function not settled within -30.6s: 'Pending'/None`; the budget had already been consumed by the refused uploads of Cause 1, so the poll observed Pending and never saw a transition).
Why: a client that waits on the FunctionActive condition — as every SDK waiter and every deployment tool does — blocks forever, and the function can never be invoked.
Fix: the state machine that advances a newly created/updated function out of Pending in the Lambda function state store.
Traces: lambda.zipfile-just-over-fifty-mib-rejected-on-create-and-update.

## Evidence
Cause 1 — expected: CreateFunction/UpdateFunctionCode/PublishLayerVersion accept a 20 MiB ZipFile and report the package's CodeSize and CodeSha256. Actual: `botocore.exceptions.ClientError: An error occurred (413) when calling the CreateFunction operation:` / `... the UpdateFunctionCode operation:` / `... the PublishLayerVersion operation:` (empty message).

Cause 2 — expected `('RequestEntityTooLargeException', 'Request must be smaller than 70167211 bytes for the UpdateFunctionCode operation', 413)`; actual `('413', '', 413)` for a 56623409-byte zip.

Cause 3 — `AssertionError: function not settled within -30.603858723999565s: 'Pending'/None` — the last observed State was Pending, never Active or Failed.

## Steps to Reproduce
1. Build a ~20 MiB zip deployment package.
2. CreateFunction with Code.ZipFile set to it -> emulator answers HTTP 413 with error code "413" and no message (AWS creates the function).
3. Repeat with UpdateFunctionCode(ZipFile=...) and PublishLayerVersion(Content={'ZipFile': ...}) -> same bare 413.
4. Send an UpdateFunctionCode whose request body exceeds the direct-upload request ceiling -> emulator answers ('413','',413) instead of RequestEntityTooLargeException with the message naming the limit and the operation.
5. Create a function from a ~50 MiB package and poll GetFunctionConfiguration -> State stays 'Pending'.
