Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.create-function-non-zip-and-empty-zip-rejected-creating-nothing lambda.publish-layer-version-corrupt-zip-rejected-no-version-minted
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.create-function-non-zip-and-empty-zip-rejected-creating-nothing|_error#6|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {str(result)[:400]}")
Issue-Key: lambda.publish-layer-version-corrupt-zip-rejected-no-version-minted|_error#7|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {str(result)[:400]}")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 5eee52a82cf003e4ac86849d5248e861346184fd

# lambda: inline deployment-package bytes are never checked to be a readable, non-empty zip — CreateFunction and PublishLayerVersion accept a non-archive (2 causes)

> _Note: this issue was identified against the code base at commit `5eee52a82cf003e4ac86849d5248e861346184fd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
Two net-new causes, both grounded in failing behavioral checks of the `lambda` service. They share one missing validation — the emulator never verifies that inline deployment-package bytes (`Code.ZipFile` / `Content.ZipFile`) are a readable, non-empty zip archive — but they are two distinct operations with two distinct refusals, so both must be closed.

Related open issue, which does NOT cover these: `20261128T180100Z-lambda-updatefunctioncode-accepts-a-corrupt-deployment-package.md` carries only the `UpdateFunctionCode` replay key (`lambda.update-function-code-corrupt-zip-rejected-previous-code-keeps-running`). The suite does not report either check below as owned by it, and its prose mention of them is not a replay key, so the two checks here are unfiled work items. A fix that lands only the UpdateFunctionCode path leaves both of these still failing.

--- Cause 1 of 2: CreateFunction accepts a `Code.ZipFile` that is not a zip, and one that is a zip with no entries ---
Failing check: lambda.create-function-non-zip-and-empty-zip-rejected-creating-nothing

AWS: Lambda unzips what a deployment package stores, so bytes that are not a readable zip directory are not a deployment package. Smithy (com.amazonaws.lambda#AWSGirApiService): CreateFunction `Code` -> `FunctionCode` is @required, and the operation models `InvalidParameterValueException` (client, httpError 400); success is HTTP 201. AWS refuses both shapes with `InvalidParameterValueException` and HTTP 400, each with its own message:
  - bytes that are not a readable archive -> fixed text, no variable parts: `Could not unzip uploaded file. Please check your file, then try to upload again.`
  - a syntactically valid zip holding no entries -> fixed text, no variable parts: `Uploaded file must be a non-empty zip`
Nothing is created in either case: a following GetFunction/GetFunctionConfiguration on that name reports `ResourceNotFoundException` (404). The same request carrying a real one-file zip is accepted and the function runs. Recorded behavior confirms the refusal; both message sentences are fixed text and carry no request- or state-derived values.

Emulator: `CreateFunction` with `Code.ZipFile` = non-archive bytes answers HTTP 201 with a full FunctionConfiguration (FunctionName/FunctionArn for the requested name), so the non-archive artifact is adopted and the function exists. The check asserts a refusal and fails with `AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {... 'HTTPStatusCode': 201 ...}, 'FunctionName': ..., 'FunctionArn': 'arn:aws:lambda:us-west-2:000...'}`. The empty-zip half of the same check is never reached because the first assertion already fails.

Why: a client's broken build is accepted at create time instead of being refused at the API boundary. The caller gets a function that exists, reports a CodeSha256 over garbage, and only fails (or silently misbehaves) at invoke time; CI that relies on CreateFunction's 400 to catch a bad artifact passes on a package that can never run, and the two distinct messages a client branches on (unreadable vs. empty archive) are never produced.

Fix: the inline-package validation in CreateFunction's deployment-package resolution — the code path that resolves `PackageMembers::zip_file` for inline bytes. It already enforces the published size ceilings but performs no archive-readability or non-empty-entry check, while the S3-sourced package path beside it does. The check belongs on the shared inline path so it applies to every operation that takes inline bytes; the crate's own test fixture that manufactures arbitrary-length non-archive `package_bytes(n)` has to be migrated to real archives in the same change.

Traces: lambda.create-function-non-zip-and-empty-zip-rejected-creating-nothing

--- Cause 2 of 2: PublishLayerVersion accepts non-archive `Content.ZipFile` and mints a version ---
Failing check: lambda.publish-layer-version-corrupt-zip-rejected-no-version-minted

AWS: Smithy (com.amazonaws.lambda#AWSGirApiService): PublishLayerVersion `Content` -> `LayerVersionContentInput` is @required, the operation models `InvalidParameterValueException` (client, httpError 400), and success is HTTP 201. Bytes that are not a readable zip are refused `InvalidParameterValueException` (400) with the same fixed sentence, no variable parts: `Could not unzip uploaded file. Please check your file, then try to upload again.` No version is minted: ListLayerVersions for that layer name stays empty, and the next valid publish under that name is `Version` 1.

Emulator: `PublishLayerVersion` with non-archive `Content.ZipFile` answers HTTP 201 with a PublishLayerVersionResponse carrying a `Content.Location` and a minted version, so a layer version exists over bytes that cannot be unpacked. The check asserts a refusal and fails with `AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {... 'HTTPStatusCode': 201 ...}, 'Content': {'Location': ...}}`.

Why: a client publishes a layer version over a corrupt artifact and gets a version number back. Every function that then attaches that layer is wired to content that cannot be mounted, and the version numbering of the layer is permanently advanced by a publish AWS would have rejected — so the caller's next good publish is version 2 where AWS gives version 1.

Fix: the same inline deployment-package validation, applied in PublishLayerVersion's content resolution (the shared inline `zip_file` path), refusing before any version is allocated so the layer's version counter is not advanced.

Traces: lambda.publish-layer-version-corrupt-zip-rejected-no-version-minted

## Evidence
Cause 1 — lambda.create-function-non-zip-and-empty-zip-rejected-creating-nothing
Expected: CreateFunction with a non-archive `Code.ZipFile` -> HTTP 400, error code `InvalidParameterValueException`, message `Could not unzip uploaded file. Please check your file, then try to upload again.` (fixed text, no variable parts); with a valid-but-entry-less zip -> HTTP 400, `InvalidParameterValueException`, message `Uploaded file must be a non-empty zip` (fixed text, no variable parts); no function created (GetFunction -> 404 ResourceNotFoundException).
Actual: HTTP 201 with a FunctionConfiguration for the requested name. Replay: `AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'FunctionName': 'sim2real-behav-l8-notzip-...', 'FunctionArn': 'arn:aws:lambda:us-west-2:000...'}` raised from `_refused_create` -> `_error`. (The function name, ARN account/region, request id and date in that line are per-run values, not part of the requirement.)

Cause 2 — lambda.publish-layer-version-corrupt-zip-rejected-no-version-minted
Expected: PublishLayerVersion with a non-archive `Content.ZipFile` -> HTTP 400, error code `InvalidParameterValueException`, message `Could not unzip uploaded file. Please check your file, then try to upload again.` (fixed text, no variable parts); ListLayerVersions for that layer stays empty and the next valid publish is Version 1.
Actual: HTTP 201 with a PublishLayerVersionResponse carrying `Content.Location` and a minted version. Replay: `AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'Content': {'Location': '.../awslambda-us-west-2-layers/snapshots/000000000000/sim...'}}` raised from `run` -> `_error`. (The location host/port, layer name, request id and date are per-run values.)

Both refusals are modeled: CreateFunction and PublishLayerVersion each list InvalidParameterValueException with errorKind client / httpError 400 in the service's Smithy model, and each has an http success code of 201 — which is precisely the status the emulator returned.

## Steps to Reproduce
Cause 1 (CreateFunction):
1. Create an IAM role Lambda can assume.
2. Call `CreateFunction(FunctionName=<new name>, Runtime=python3.12, Role=<role arn>, Handler=index.handler, Code={'ZipFile': b'not-a-zip'})`.
   Expected: HTTP 400 `InvalidParameterValueException` — 'Could not unzip uploaded file. Please check your file, then try to upload again.'
   Actual: HTTP 201 with a FunctionConfiguration.
3. Call `CreateFunction` again with `Code={'ZipFile': <bytes of a zip archive containing zero entries>}`.
   Expected: HTTP 400 `InvalidParameterValueException` — 'Uploaded file must be a non-empty zip'.
4. Call `GetFunction` on each name: expected `ResourceNotFoundException` (404) for both; the emulator returns the created functions.
5. Call `CreateFunction` with a real one-file zip holding `def handler(event, context): ...` and invoke it — this must succeed, and does.

Cause 2 (PublishLayerVersion):
1. Call `PublishLayerVersion(LayerName=<new name>, Content={'ZipFile': b'not-a-zip'})`.
   Expected: HTTP 400 `InvalidParameterValueException` — 'Could not unzip uploaded file. Please check your file, then try to upload again.'
   Actual: HTTP 201 with `Content.Location` and a version number.
2. Call `ListLayerVersions(LayerName=<that name>)`: expected an empty list; the emulator lists the minted version.
3. Call `PublishLayerVersion` with a real zip containing a module: expected `Version` 1; the emulator numbers it 2.
