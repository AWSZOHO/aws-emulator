Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-microvms-microvm-identifier-length-bound
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-microvms-microvm-identifier-length-bound lambda-microvms-microvm-list-filter-bounds lambda-microvms-suspend-identifier-length-edge lambdamicrovms-resume-microvm-identifier-length-edge lambdamicrovms-terminate-microvm-identifier-length-edge lambdamicrovms-image-build-list-bounds lambdamicrovms-image-build-read-length-bounds
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms|GetMicrovm|4xx->4xx|$.message
Issue-Key: lambda-microvms|ListMicrovms|4xx->4xx|$.message
Issue-Key: lambda-microvms|SuspendMicrovm|4xx->4xx|$.message
Issue-Key: lambda-microvms|ResumeMicrovm|4xx->4xx|$.message
Issue-Key: lambda-microvms|TerminateMicrovm|4xx->4xx|$.message
Issue-Key: lambda-microvms|ListMicrovmImageBuilds|4xx->4xx|$.message
Issue-Key: lambda-microvms|GetMicrovmImageBuild|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: 4b0bee0e311f30513a8a7fcd88f7e784d2be9ed0

# MicroVM and build operations truncate the rejected identifier in ValidationException messages

> _Note: this issue was identified against the code base at commit `4b0bee0e311f30513a8a7fcd88f7e784d2be9ed0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMicrovm

## Description
Same defect class as the image/version bundle, on the microVM-instance and image-build operations: the emulator's ValidationException message replaces the rejected input value with a shortened prefix plus the invented marker `... [257 bytes]`.

AWS's @length message template is `<N> validation error(s) detected: Value '<the value exactly as sent>' at '<memberName>' failed to satisfy constraint: Member must have length less than or equal to <max>`. The fixed text is `validation error detected: Value '`, `' at '`, `' failed to satisfy constraint: Member must have length less than or equal to `; the variable parts are the error count, the FULL rejected value, the member name and the modelled max. The emulator gets the status (400), the member name and the limit right and only mangles the echoed value.

Cause 1 of 7: GetMicrovm — over-long `microvmIdentifier`.
  AWS: Smithy GetMicrovm.microvmIdentifier -> MicrovmIdentifier, @httpLabel @required, @length min 1 max 256; error ValidationException @httpError 400 (http GET /2025-09-09/microvms/{microvmIdentifier}). Recorded 400 whose message echoes the full 257-char `sim2real-probe-mvm-xxx...` value at `microvmIdentifier`.
  Emulator: 400 with `...Value 'sim2real-probe-mvm-xxx... [257 bytes]' at 'microvmIdentifier'...`.
  Why: a client that reads the service message to report which value was rejected reports a value the caller never sent; an assertion on the documented message text fails.
  Fix: the shared ValidationException message formatter in the lambda-microvms request validator — interpolate the value verbatim, no cap, no byte-count suffix.
  Traces: lambda-microvms-microvm-identifier-length-bound#task#1.

Cause 2 of 7: ListMicrovms — over-long `imageIdentifier` filter.
  AWS: MicrovmImageIdentifier @length max 256; ValidationException 400. Recorded 400 echoes the full `sim2real-probe-img-xxx...` value at `imageIdentifier`.
  Emulator: 400 with `... [257 bytes]` substituted.
  Why/Fix: as Cause 1.
  Traces: lambda-microvms-microvm-list-filter-bounds#task#3.

Cause 3 of 7: SuspendMicrovm — over-long `microvmIdentifier`.
  AWS: MicrovmIdentifier @length max 256; ValidationException 400. Recorded 400 echoes the full `microvm-000...0` value at `microvmIdentifier`.
  Emulator: 400 with `... [257 bytes]` substituted.
  Why/Fix: as Cause 1.
  Traces: lambda-microvms-suspend-identifier-length-edge#task#1.

Cause 4 of 7: ResumeMicrovm — over-long `microvmIdentifier`.
  AWS: MicrovmIdentifier @length max 256; ValidationException 400. Recorded 400 echoes the full value at `microvmIdentifier`.
  Emulator: 400 with `... [257 bytes]` substituted.
  Why/Fix: as Cause 1.
  Traces: lambdamicrovms-resume-microvm-identifier-length-edge#task#1.

Cause 5 of 7: TerminateMicrovm — over-long `microvmIdentifier`.
  AWS: MicrovmIdentifier @length max 256; ValidationException 400. Recorded 400 echoes the full value at `microvmIdentifier`.
  Emulator: 400 with `... [257 bytes]` substituted.
  Why/Fix: as Cause 1.
  Traces: lambdamicrovms-terminate-microvm-identifier-length-edge#task#1.

Cause 6 of 7: ListMicrovmImageBuilds — over-long `imageIdentifier`.
  AWS: MicrovmImageIdentifier @length max 256; ValidationException 400. Recorded 400 echoes the full `ccc...c` value at `imageIdentifier`.
  Emulator: 400 with `... [257 bytes]` substituted.
  Why/Fix: as Cause 1.
  Traces: lambdamicrovms-image-build-list-bounds#task#3.

Cause 7 of 7: GetMicrovmImageBuild — over-long `imageIdentifier`.
  AWS: Smithy GetMicrovmImageBuild.imageIdentifier -> MicrovmImageIdentifier @httpLabel @required @length min 1 max 256; ValidationException @httpError 400. Recorded 400 echoes the full `aaa...a` value at `imageIdentifier`.
  Emulator: 400 with `... [257 bytes]` substituted.
  Why/Fix: as Cause 1.
  Traces: lambdamicrovms-image-build-read-length-bounds#task#1.

## Evidence
Representative (Cause 1, GetMicrovm, lambda-microvms-microvm-identifier-length-bound#task#1): status 400 expected AND returned; only $.message diverges.

Expected ($.message):
  1 validation error detected: Value 'sim2real-probe-mvm-xxxx...621d48977583b05a9efc793a5d07b0277dd38e6b0e33b71fe5f2a970ff6d6f98' at 'microvmIdentifier' failed to satisfy constraint: Member must have length less than or equal to 256

Actual ($.message):
  1 validation error detected: Value 'sim2real-probe-mvm-xxxx...621d48977583b05a9efc793a5d07b0277dd38e6b0e33b71fe5f2a970ff6d6f9... [257 bytes]' at 'microvmIdentifier' failed to satisfy constraint: Member must have length less than or equal to 256

The last character of the value is dropped and `... [257 bytes]` is appended. The same substitution appears in all seven clustered operations (ListMicrovms, SuspendMicrovm, ResumeMicrovm, TerminateMicrovm, ListMicrovmImageBuilds, GetMicrovmImageBuild) at member `microvmIdentifier` or `imageIdentifier`.

Smithy grounding: MicrovmIdentifier @length {min:1, max:256} (GetMicrovm/SuspendMicrovm/ResumeMicrovm/TerminateMicrovm path label); MicrovmImageIdentifier @length {min:1, max:256} (ListMicrovms filter, ListMicrovmImageBuilds, GetMicrovmImageBuild); ValidationException @error client @httpError 400 on every one.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (simparity-wire-aws-v1).
2. Cause 1: GET /2025-09-09/microvms/{microvmIdentifier} with a 257-character microvmIdentifier — fixture lambda-microvms-microvm-identifier-length-bound, step task#1.
3. Observe 400 as expected but $.message quotes a value ending `... [257 bytes]` rather than the identifier exactly as sent.
4. Repeat for the remaining bundled causes via trace_ids: lambda-microvms-microvm-list-filter-bounds#task#3, lambda-microvms-suspend-identifier-length-edge#task#1, lambdamicrovms-resume-microvm-identifier-length-edge#task#1, lambdamicrovms-terminate-microvm-identifier-length-edge#task#1, lambdamicrovms-image-build-list-bounds#task#3, lambdamicrovms-image-build-read-length-bounds#task#1.
5. All seven must echo the rejected value verbatim with no `... [N bytes]` marker before this is closed.
