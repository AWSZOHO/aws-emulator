Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-microvms-image-version-read-length-edges
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-microvms-image-version-read-length-edges lambda-microvms-image-version-update-length-edges
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms|GetMicrovmImageVersion|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda-microvms|GetMicrovmImageVersion|4xx->4xx|status
Issue-Key: lambda-microvms|UpdateMicrovmImageVersion|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda-microvms|UpdateMicrovmImageVersion|4xx->4xx|status
Issue-Related: 20261217T023028Z-lambda-microvms-validationexception-messages-for-image-and-version-identifiers-truncate.md
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# Over-long imageVersion path label answered 404 instead of 400 Invalid microVMImageVersion

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMicrovmImageVersion

## Description
Both microVM-image-VERSION operations that take `imageVersion` as a path label FAIL to reject an out-of-bounds version value. Instead of validating the label and answering 400 with AWS's `Invalid microVMImageVersion '<value>'` message, the emulator skips validation, falls through to a state lookup, finds no such version and answers 404 ResourceNotFoundException. The HTTP STATUS CLASS a client sees is wrong in both cases (400 -> 404), the modelled error shape is wrong, and the message is a not-found message rather than an invalid-input one. The two causes below are the same missing check in two handlers, so both must be closed.

Cause 1 of 2: GetMicrovmImageVersion with an over-long `imageVersion`.
  AWS: Smithy GetMicrovmImageVersion (GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}) models `imageVersion` -> NonBlankString, @httpLabel @required, @length {min:1, max:2048}, @pattern `^[^\s]+$`; the operation binds ValidationException @httpError 400 and ResourceNotFoundException @httpError 404. The recorded response for a version value past that bound is HTTP 400 whose `$.message` is `Invalid microVMImageVersion '<imageVersion>'` — fixed text `Invalid microVMImageVersion '` + the version value exactly as the request sent it + `'`. The message wording itself is recorded behavior only (the model does not state it); what the model does state is that this input is a 400-classified ValidationException-family condition, not a 404.
  Emulator: HTTP 404. `status` diverges (expected 400, got 404) and `$headers.x-amzn-errortype` diverges with it — 404 is bound only to ResourceNotFoundException on this operation, so the emulator is reporting the rejected label as a missing resource (Hypothesis: the handler never length-checks the `imageVersion` label and goes straight to the version lookup, which misses). `$.message` likewise diverges from the `Invalid microVMImageVersion '<value>'` template.
  Why: a client distinguishes "you sent an unusable value" from "this version does not exist yet". A 404 where AWS sends 400 drives an SDK caller down the ResourceNotFoundException branch — wait-and-retry / create-on-missing — for an input that can never succeed, so a malformed version id loops instead of surfacing as a bad request, and any assertion on the 400 or on the message text fails.
  Fix: the GetMicrovmImageVersion handler's request validation — validate the `imageVersion` path label against its modelled @length/@pattern BEFORE the version lookup and raise the 400-classified error carrying AWS's `Invalid microVMImageVersion '<value>'` wording; reserve ResourceNotFoundException (404) for a well-formed version that is genuinely absent.
  Traces: lambda-microvms-image-version-read-length-edges#task#5.

Cause 2 of 2: UpdateMicrovmImageVersion with an over-long `imageVersion`.
  AWS: Smithy UpdateMicrovmImageVersion (PATCH /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}) models the same `imageVersion` -> NonBlankString @httpLabel @required @length {min:1, max:2048} @pattern `^[^\s]+$`, and binds ValidationException @httpError 400 plus ResourceNotFoundException @httpError 404. The recorded response is HTTP 400 with `$.message` == `Invalid microVMImageVersion '<imageVersion>'`, same template as Cause 1 — fixed text plus the version value from the request.
  Emulator: HTTP 404 (expected 400), with the matching `$headers.x-amzn-errortype` and `$.message` divergence — again the not-found path instead of the invalid-input path.
  Why: as Cause 1, and worse for a mutating call: a client that treats 404 as "resource not there yet" may re-issue the update, or create the version, on the strength of an input the service would never have accepted.
  Fix: the UpdateMicrovmImageVersion handler's request validation — same path-label check as Cause 1, applied before the version is resolved; both handlers should share one `imageVersion` label validator so they cannot drift.
  Traces: lambda-microvms-image-version-update-length-edges#task#5.

Relation to already-open issues: `20261217T023028Z-lambda-microvms-validationexception-messages-for-image-and-version-identifiers-truncate.md` covers the SAME two fixtures at steps task#1/task#3, but only the over-long `imageIdentifier` label, where the emulator does answer 400 and merely truncates the echoed value; it does not cover the `imageVersion` label, which is not validated at all. `20261217T023028Z-lambda-microvms-microvm-image-resource-not-found-responses-use-the.md` covers wrong-status not-found responses on UpdateMicrovmImage / GetMicrovmImageBuild / RunMicrovm, not these two version-read/version-update steps. Neither issue carries these replay keys (the replay reports both clusters unowned), so neither closes them.

## Evidence
Cause 1 — GetMicrovmImageVersion, fixture lambda-microvms-image-version-read-length-edges step task#5 (1 affected step):
  status: expected 400, got 404
  $headers.x-amzn-errortype: diverged (404 is bound only to ResourceNotFoundException on this operation; AWS's 400 carries the ValidationException-family error type)
  $.message: expected `Invalid microVMImageVersion '<imageVersion>'` where the quoted part is the over-long version value exactly as the request sent it (the recording's value is a long run of `1` digits past the modelled 2048 maximum); got the emulator's resource-not-found message instead.
  divergence_key: service=lambda-microvms|GetMicrovmImageVersion|status=400->404|keys=$.message,$headers.x-amzn-errortype,status

Cause 2 — UpdateMicrovmImageVersion, fixture lambda-microvms-image-version-update-length-edges step task#5 (1 affected step):
  status: expected 400, got 404
  $headers.x-amzn-errortype: diverged, same way
  $.message: expected `Invalid microVMImageVersion '<imageVersion>'` with the same fixed text and the request's version value; got the resource-not-found message.
  divergence_key: service=lambda-microvms|UpdateMicrovmImageVersion|status=400->404|keys=$.message,$headers.x-amzn-errortype,status

Message-template split: FIXED text is `Invalid microVMImageVersion '` and the closing `'`. The only VARIABLE part is the `imageVersion` value, taken verbatim from the request path label. The digit run shown in the recordings is one run's filler for that variable, not a literal requirement.

Smithy grounding: GetMicrovmImageVersion.imageVersion and UpdateMicrovmImageVersion.imageVersion both target NonBlankString with @httpLabel @required @length {min:1, max:2048} @pattern `^[^\s]+$`; both operations bind ValidationException @error client @httpError 400 and ResourceNotFoundException @error client @httpError 404. Immediately adjacent steps in the same two fixtures (task#1/task#3, over-long `imageIdentifier`) DO return 400, which shows the 400 path exists and only the `imageVersion` label escapes validation.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (simparity-wire-aws-v1).
2. Cause 1: GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion} with a well-formed imageIdentifier and an imageVersion longer than the modelled 2048-character maximum — fixture lambda-microvms-image-version-read-length-edges, step task#5. Observe HTTP 404 with a resource-not-found error type and message instead of HTTP 400 with `Invalid microVMImageVersion '<the version exactly as sent>'`.
3. Cause 2: PATCH /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion} with the same over-long imageVersion — fixture lambda-microvms-image-version-update-length-edges, step task#5. Observe the same 404-instead-of-400 substitution.
4. Compare with task#1/task#3 of the same two fixtures, where an over-long imageIdentifier IS rejected with 400: the version label must be validated the same way.
5. Both causes must return AWS's status (400), the 400-classified error type and the `Invalid microVMImageVersion '<value>'` message before this is closed; re-replay both fixture#step pairs to confirm.
