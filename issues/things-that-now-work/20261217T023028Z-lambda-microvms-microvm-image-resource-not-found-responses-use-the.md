Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-microvms-update-image-base-length-edges
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-microvms-update-image-base-length-edges lambdamicrovms-update-image-base-whitespace lambdamicrovms-image-build-read-whitespace lambdamicrovms-run-microvm-pattern-edges
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms|UpdateMicrovmImage|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda-microvms|UpdateMicrovmImage|4xx->4xx|status
Issue-Key: lambda-microvms|GetMicrovmImageBuild|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda-microvms|GetMicrovmImageBuild|4xx->4xx|status
Issue-Key: lambda-microvms|RunMicrovm|4xx->4xx|$.message
Issue-Related: 20261217T023028Z-lambda-microvms-microvm-and-build-operations-truncate-the-rejected-identifier.md
Issue-Related: 20261217T023028Z-lambda-microvms-validationexception-messages-for-image-and-version-identifiers-truncate.md
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: 4b0bee0e311f30513a8a7fcd88f7e784d2be9ed0

# MicroVM image resource-not-found responses use the wrong status, error code and wording

> _Note: this issue was identified against the code base at commit `4b0bee0e311f30513a8a7fcd88f7e784d2be9ed0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateMicrovmImage

## Description
Three operations answer a request that names a non-existent microVM image / version / build with the wrong HTTP status, the wrong modelled error, or the wrong message wording. Two of the three change the status a client sees, so a client's error-handling branch takes the wrong path.

Cause 1 of 3: UpdateMicrovmImage against an image that does not exist returns 404 ResourceNotFoundException where AWS returns 400.
  AWS: recorded response is HTTP 400 with `$.message` == `MicroVM image not found: <imageArn>` — fixed text `MicroVM image not found: ` plus the image ARN resolved from the request's `imageIdentifier`. Smithy: UpdateMicrovmImage (PUT /2025-09-09/microvm-images/{imageIdentifier}) binds both ValidationException @httpError 400 and ResourceNotFoundException @httpError 404, and the recording shows AWS classifies this condition as the 400 one. The model does not name the message string, so the wording is recorded behavior only.
  Emulator: HTTP 404 with `x-amzn-errortype: ResourceNotFoundException:http://internal.amazon.com/coral/com.amazonaws.lambda.microvms/` and `$.message` == `MicroVMImage not found for MicroVMImageID: <imageArn>` — wrong status, wrong error shape, and a different message template (`MicroVMImage not found for MicroVMImageID: ` instead of `MicroVM image not found: `).
  Why: an SDK caller retries/branches on ResourceNotFoundException vs ValidationException; a 404 where AWS sends 400 sends an update of a missing image down the "resource may appear later" path instead of being reported as a bad request, and the differing message breaks any text assertion.
  Fix: the UpdateMicrovmImage handler's image-lookup failure path — raise the 400-classified error with AWS's wording rather than the 404 ResourceNotFoundException.
  Traces: lambda-microvms-update-image-base-length-edges#task#2 (cluster also covers lambda-microvms-update-image-base-length-edges#task#4 and lambdamicrovms-update-image-base-whitespace#task#3).

Cause 2 of 3: GetMicrovmImageBuild against a missing build returns 403 AccessDeniedException where AWS returns 404.
  AWS: recorded response is HTTP 404 with `$.message` == `Build not found for MicroVMImageID: <imageArn>, VersionID: <imageVersion>, BuildID: <buildId>` — fixed text `Build not found for MicroVMImageID: `, `, VersionID: `, `, BuildID: `, with the three variable parts taken straight from the request's path labels. Smithy: GetMicrovmImageBuild (GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}/builds/{buildId}) binds ResourceNotFoundException @httpError 404 and AccessDeniedException @httpError 403.
  Emulator: HTTP 403 with `x-amzn-errortype: AccessDeniedException:...` and `$.message` == `User: arn:aws:iam::<account>:user/<principal> is not authorized to perform: lambda:GetMicrovmImageBuild on resource: <imageArn>`. A missing resource is being reported as an authorization failure.
  Why: this is the most damaging of the three — a client sees "not authorized" and surfaces a credentials/IAM problem to the operator, when the real condition is simply that the build does not exist. Retry and alerting logic diverges completely.
  Fix: the GetMicrovmImageBuild handler — a build whose image/version/build triple is absent from state must raise ResourceNotFoundException (404) with the recorded wording; AccessDeniedException must be reserved for genuine authorization denials.
  Traces: lambdamicrovms-image-build-read-whitespace#task#3.

Cause 3 of 3: RunMicrovm version-not-found message uses the wrong template.
  AWS: recorded response is HTTP 404 with `$.message` == `No version found for MicroVmImage <imageArn> and version <imageVersion>` — fixed text `No version found for MicroVmImage ` and ` and version `, with the ARN and the version taken from the request. Smithy: RunMicrovm (POST /2025-09-09/microvms) binds ResourceNotFoundException @httpError 404; `imageIdentifier` is @required @length 1..256 and `imageVersion` is @length 1..2048 @pattern `^[^\s]+$`.
  Emulator: HTTP 404 (status and error type correct) but `$.message` == `MicroVMImage not found for MicroVMImage: <imageArn>, Version: <imageVersion>` — a different fixed-text template, and it blames the image rather than the version.
  Why: the two conditions are distinct (image absent vs image present with no such version); a client reading the message cannot tell which, and a text assertion fails.
  Fix: the RunMicrovm handler's version-resolution failure path — emit AWS's `No version found for MicroVmImage <arn> and version <version>` template, distinct from the image-absent message.
  Traces: lambdamicrovms-run-microvm-pattern-edges#task#2.

## Evidence
Cause 1 — UpdateMicrovmImage, fixture lambda-microvms-update-image-base-length-edges step task#2:
  status: expected 400, got 404
  $.message: expected `MicroVM image not found: arn:aws:lambda:<region>:<account>:microvm-image:<name>`
             got      `MicroVMImage not found for MicroVMImageID: arn:aws:lambda:<region>:<account>:microvm-image:<name>`
  $headers.x-amzn-errortype: got `ResourceNotFoundException:http://internal.amazon.com/coral/com.amazonaws.lambda.microvms/`
  Cluster also covers lambda-microvms-update-image-base-length-edges#task#4 and lambdamicrovms-update-image-base-whitespace#task#3 (3 affected steps).

Cause 2 — GetMicrovmImageBuild, fixture lambdamicrovms-image-build-read-whitespace step task#3:
  status: expected 404, got 403
  $.message: expected `Build not found for MicroVMImageID: <imageArn>, VersionID: <imageVersion>, BuildID: <buildId>`
             got      `User: arn:aws:iam::<account>:user/<principal> is not authorized to perform: lambda:GetMicrovmImageBuild on resource: <imageArn>`
  $headers.x-amzn-errortype: got `AccessDeniedException:http://internal.amazon.com/coral/com.amazonaws.lambda.microvms/`

Cause 3 — RunMicrovm, fixture lambdamicrovms-run-microvm-pattern-edges step task#2:
  status: 404 expected AND returned (correct)
  $.message: expected `No version found for MicroVmImage <imageArn> and version <imageVersion>`
             got      `MicroVMImage not found for MicroVMImage: <imageArn>, Version: <imageVersion>`

Smithy grounding: ResourceNotFoundException @error client @httpError 404, AccessDeniedException @error client @httpError 403 and ValidationException @error client @httpError 400 are all bound to UpdateMicrovmImage, GetMicrovmImageBuild and RunMicrovm; the message strings are recorded behavior only. ARNs, account ids and generated names shown above are placeholders for request/state-derived values, not literal requirements.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (simparity-wire-aws-v1).
2. Cause 1: PUT /2025-09-09/microvm-images/{imageIdentifier} naming a microVM image that does not exist — fixture lambda-microvms-update-image-base-length-edges, step task#2. Observe 404 ResourceNotFoundException instead of 400 with `MicroVM image not found: <imageArn>`.
3. Cause 2: GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}/builds/{buildId} for an absent image/build — fixture lambdamicrovms-image-build-read-whitespace, step task#3. Observe 403 AccessDeniedException instead of 404 `Build not found for MicroVMImageID: ..., VersionID: ..., BuildID: ...`.
4. Cause 3: POST /2025-09-09/microvms with an imageIdentifier whose requested imageVersion does not exist — fixture lambdamicrovms-run-microvm-pattern-edges, step task#2. Observe the 404 message uses the `MicroVMImage not found for MicroVMImage: ..., Version: ...` template instead of `No version found for MicroVmImage ... and version ...`.
5. All three must match AWS's status, error type and message template before this is closed.
