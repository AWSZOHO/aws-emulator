Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-microvms-image-version-read-pattern-edge
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-microvms-image-version-read-pattern-edge lambda-microvms-image-version-read-length-edges lambda-microvms-image-version-update-length-edges
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms|GetMicrovmImageVersion|4xx->4xx|$.message
Issue-Key: lambda-microvms|GetMicrovmImageVersion|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda-microvms|GetMicrovmImageVersion|4xx->4xx|status
Issue-Key: lambda-microvms|UpdateMicrovmImageVersion|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: f837b5fb4f05511f5c5232286eaee7d79e22e997

# imageVersion path-label refusals diverge: a well-formed absent label is refused 400 instead of 404, and the over-length refusal uses the generic constraint message

> _Note: this issue was identified against the code base at commit `f837b5fb4f05511f5c5232286eaee7d79e22e997`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMicrovmImageVersion

## Description
The two version-addressed operations that take `imageVersion` as a path label judge that label by a rule of the emulator's own invention instead of the one the model and the recordings state, so BOTH ends of the label's value range are answered wrongly: a label that is perfectly well formed for this API but names no existing version is refused as a bad request (400) instead of reported absent (404), and a label past the modelled maximum is refused with the framework's generic constraint sentence instead of this refusal's own AWS wording. Three causes, one shared root: `imageVersion` is gated on a `major.minor` shape test and on the framework's @length walk, where AWS gates it on the modelled constraints alone and then on existence.

Cause 1 of 3: GetMicrovmImageVersion — a well-formed, absent `imageVersion` is refused 400 ValidationException instead of answered 404 ResourceNotFoundException.
  AWS: Smithy GetMicrovmImageVersion (GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}) models `imageVersion` -> NonBlankString, @httpLabel @required, @length {min:1, max:2048}, @pattern `^[^\s]+$`; the operation binds ResourceNotFoundException (@error client, @httpError 404) and ValidationException (@error client, @httpError 400). Any non-blank value with no whitespace and at most 2048 characters therefore SATISFIES every constraint the model states — the model nowhere narrows the label to a `major.minor` pair. The recorded response for such a label that no image holds is HTTP 404, `$headers.x-amzn-errortype` the ResourceNotFoundException form, and `$.message` = `MicroVMImage not found for MicroVMImage: ` + the `imageIdentifier` exactly as the request spelled it + `, Version: ` + the `imageVersion` exactly as the request sent it (message wording: recorded behavior only; the model documents ResourceNotFoundException merely as "The specified resource does not exist.").
  Emulator: HTTP 400 ValidationException, `$headers.x-amzn-errortype` = `ValidationException:http://internal.amazon.com/coral/com.amazonaws.lambda.microvms/`, `$.message` = `Invalid microVMImageVersion '<the label>'`. The handler rejects the label on form before any lookup: a label that is not two non-empty all-decimal components separated by one `.` is declared unaddressable, so a one-component label such as `12` can never reach the version lookup.
  Why: a client cannot distinguish "this version does not exist (yet)" from "this input can never be accepted". A 400 is a terminal, non-retryable verdict, so an SDK caller polling for a version it is building, or probing whether a version exists before creating it, is driven down the ValidationException branch and aborts for a version string the service would have accepted; conversely the create-on-missing / wait-for-missing branch keyed on ResourceNotFoundException is never reached.
  Fix: the GetMicrovmImageVersion handler's label validation — the `major.minor` form test (`crate::state::is_addressable_image_version`, called before the version lookup) must not be a validation gate. A label satisfying the modelled @length/@pattern must fall through to the lookup and, when nothing is held under it, be answered by this read's own 404 sentence (`version_address_image_not_found_message`). Reserve `Invalid microVMImageVersion '<value>'` for labels the recordings actually show refused.
  Traces: lambda-microvms-image-version-read-pattern-edge#task#2 (expected 404, got 400; diverging keys status, $.message, $headers.x-amzn-errortype).

Cause 2 of 3: GetMicrovmImageVersion — an over-length `imageVersion` is refused 400 with the framework's generic constraint sentence instead of AWS's `Invalid microVMImageVersion '<value>'`.
  AWS: same operation and same modelled label (@length {min:1, max:2048}, @pattern `^[^\s]+$`, ValidationException @httpError 400). The recorded response for a label past the 2048 maximum is HTTP 400 whose `$.message` is exactly `Invalid microVMImageVersion '` + the label as sent + `'` — fixed text `Invalid microVMImageVersion '` and the closing `'`, one variable part, the `imageVersion` value taken verbatim from the request path label (recorded behavior only for the wording; the 400 class is modelled). AWS does NOT answer the generic multi-clause `<N> validation error(s) detected: Value '…' at 'imageVersion' failed to satisfy constraint: …` form for this label.
  Emulator: HTTP 400 with the correct ValidationException error type — status and class are already right — but `$.message` is a value_mismatch against that template. Hypothesis (not stated by the model or the recording): the label never reaches the handler's own wording at all, because the framework's validating walk fails the @length 2048 maximum first and renders its generic constraint clause (the service only restores the elided value through `src/service/submitted_values.rs`, it does not reword the clause), so the operation's own `invalid_image_version_message` is bypassed exactly for the values that are over-long.
  Why: a client that matches on the service's documented refusal text, or that surfaces it to an operator, gets a sentence AWS never sends for this condition; the operation's refusal vocabulary becomes inconsistent with itself (a mis-shaped label gets AWS's sentence, an over-long one does not).
  Fix: GetMicrovmImageVersion's request validation / refusal rendering — the `imageVersion` label's own refusal must own the message for every value it rejects, including values past the modelled maximum, so that a 400 on this label always reads `Invalid microVMImageVersion '<the label exactly as sent>'` rather than the framework's generic constraint report. Code: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/state.rs:396 (`invalid_image_version_message`) and services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/service/submitted_values.rs:1-44.
  Traces: lambda-microvms-image-version-read-length-edges#task#5 (expected 400, got 400; only $.message diverges).

Cause 3 of 3: UpdateMicrovmImageVersion — the same over-length `imageVersion` refusal, same wrong message.
  AWS: Smithy UpdateMicrovmImageVersion (PATCH /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}) models the identical `imageVersion` -> NonBlankString @httpLabel @required @length {min:1, max:2048} @pattern `^[^\s]+$`, and binds ValidationException @httpError 400 and ResourceNotFoundException @httpError 404. Recorded: HTTP 400 with `$.message` = `Invalid microVMImageVersion '<the label as sent>'`, same template as Cause 2.
  Emulator: HTTP 400 (status and error type correct) with `$.message` a value_mismatch against that template, the same substitution as Cause 2.
  Why/Fix: as Cause 2, in UpdateMicrovmImageVersion's label validation; both handlers should share ONE `imageVersion` label validator and ONE refusal message builder so they cannot drift from each other or from the read path.
  Traces: lambda-microvms-image-version-update-length-edges#task#5 (expected 400, got 400; only $.message diverges).

Relation to already-filed issues: 20261217T061416Z-lambda-microvms-over-long-imageversion-path-label-answered-404-instead.md (FIXED/resolved) covered the STATUS of Causes 2 and 3 — those two steps now do answer 400, so only the message remains, which that issue does not cover and which a resolved issue cannot own. 20261217T023028Z-lambda-microvms-validationexception-messages-for-image-and-version-identifiers-truncate.md (resolved) covered the over-long `imageIdentifier` label (task#1/task#3 of the same two fixtures), not the `imageVersion` label. Cause 1 is net-new in every respect: it is the OPPOSITE direction, a 400 where AWS sends 404, and the replay reports all three clusters unowned.

All three causes must be closed before this is submitted: Cause 1 changes a status and error class, Causes 2 and 3 change only `$.message`.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (41 fixtures, 232 steps, 14 mismatched).

Cause 1 — GetMicrovmImageVersion, lambda-microvms-image-version-read-pattern-edge#task#2 (1 affected step):
  status: expected 404, got 400
  $headers.x-amzn-errortype: expected the ResourceNotFoundException form, got `ValidationException:http://internal.amazon.com/coral/com.amazonaws.lambda.microvms/`
  $.message: expected `MicroVMImage not found for MicroVMImage: sim2real-probe-absent-version-pattern, Version: 12`; got `Invalid microVMImageVersion '12'`
  divergence_key: service=lambda-microvms|GetMicrovmImageVersion|status=404->400|keys=$.message,$headers.x-amzn-errortype,status
  Message-template split: FIXED text `MicroVMImage not found for MicroVMImage: ` and `, Version: `; VARIABLE parts the `imageIdentifier` as the request spelled it and the `imageVersion` as sent. `sim2real-probe-absent-version-pattern` and `12` are this run's values for those variables, not literals of the template. The emulator's `Invalid microVMImageVersion '12'` is the wrong refusal entirely here, not a mis-filled template.

Cause 2 — GetMicrovmImageVersion, lambda-microvms-image-version-read-length-edges#task#5 (1 affected step):
  status: expected 400, got 400 — correct; $headers.x-amzn-errortype not reported diverging — correct.
  $.message: value_mismatch. Expected `Invalid microVMImageVersion '<imageVersion>'` where the quoted part is the over-long label exactly as sent (this run's filler is a run of `1` digits past the modelled 2048 maximum). The emulator's text is not that template.
  divergence_key: service=lambda-microvms|GetMicrovmImageVersion|status=400->400|keys=$.message

Cause 3 — UpdateMicrovmImageVersion, lambda-microvms-image-version-update-length-edges#task#5 (1 affected step):
  status: expected 400, got 400; only `$.message` diverges, the same way and against the same template as Cause 2.
  divergence_key: service=lambda-microvms|UpdateMicrovmImageVersion|status=400->400|keys=$.message

Smithy grounding (model: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/smithy-model/com-amazonaws-lambdamicrovms-lambdamicrovms.json): GetMicrovmImageVersion.imageVersion and UpdateMicrovmImageVersion.imageVersion both -> NonBlankString, @httpLabel @required, @length {min:1, max:2048}, @pattern `^[^\s]+$`; both operations bind ValidationException (client, httpError 400) and ResourceNotFoundException (client, httpError 404). Nothing in the model restricts the label to `major.minor`.

Emulator source: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/ops/get_microvm_image_version.rs:264-273 rejects the label on `crate::state::is_addressable_image_version` before the lookup; services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/state.rs:380-387 defines that test as "two non-empty all-decimal components separated by one `.`"; src/state.rs:396-398 is the `Invalid microVMImageVersion '<value>'` builder; src/service/submitted_values.rs serves every operation behind the framework's generic constraint walk and only restores elided values in its clauses.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (simparity-wire-aws-v1).
2. Cause 1: GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion} with an `imageVersion` that satisfies the modelled constraints (non-blank, no whitespace, <= 2048 characters) but is NOT of the form `<digits>.<digits>` and that no image holds — fixture lambda-microvms-image-version-read-pattern-edge, step task#2. Observe HTTP 400 ValidationException `Invalid microVMImageVersion '<label>'` instead of HTTP 404 ResourceNotFoundException `MicroVMImage not found for MicroVMImage: <imageIdentifier as sent>, Version: <imageVersion as sent>`.
3. Cause 2: GET the same URI with an `imageVersion` longer than the modelled 2048-character maximum — fixture lambda-microvms-image-version-read-length-edges, step task#5. Observe the 400 is correct but `$.message` is not `Invalid microVMImageVersion '<the label exactly as sent>'`.
4. Cause 3: PATCH /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion} with the same over-long label — fixture lambda-microvms-image-version-update-length-edges, step task#5. Observe the same message substitution.
5. Re-replay all three fixture#step pairs: Cause 1 must answer 404 with the not-found sentence, and Causes 2 and 3 must answer 400 with `Invalid microVMImageVersion '<value>'`, before this is closed.
