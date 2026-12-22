Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-microvms-microvm-identifier-length-bound
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-microvms-microvm-identifier-length-bound lambda-microvms-suspend-identifier-length-edge lambdamicrovms-resume-microvm-identifier-length-edge lambdamicrovms-terminate-microvm-identifier-length-edge
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms|GetMicrovm|4xx->4xx|$.message
Issue-Key: lambda-microvms|SuspendMicrovm|4xx->4xx|$.message
Issue-Key: lambda-microvms|ResumeMicrovm|4xx->4xx|$.message
Issue-Key: lambda-microvms|TerminateMicrovm|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: 97aa4c0809c183c2dbcae0e0960eadc5c76c4aa7

# ResourceNotFoundException message quotes a mangled microVM identifier on lifecycle operations

> _Note: this issue was identified against the code base at commit `97aa4c0809c183c2dbcae0e0960eadc5c76c4aa7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMicrovm

## Description
Every operation that addresses a MicroVM by its `microvmIdentifier` path label answers a maximum-length, well-formed-but-absent identifier with the right error class (404 ResourceNotFoundException) but with an identifier span in `$.message` that is NOT the identifier the request carried. The message template is fixed text `MicroVM not found: ` followed by ONE variable part, the microVM identifier exactly as the request addressed the resource by; the replay comparator resolves that variable part for the run (it reports it as the shaped token `<invalid-microvm-id>`) and in all four operations the emulator's span fails to equal it, while the fixed text and the status are already correct.

This bundles the FOUR microVM-instance (lifecycle) operations that exhibit it. It is NOT covered by the open issue 20261217T023028Z-lambda-microvms-validationexception-messages-for-image-and-version-identifiers-truncate.md: that one is about 400 ValidationException messages on the image/version/tagging surface appending a `... [N bytes]` marker, and it states explicitly that the microVM-instance operations are covered separately. It is also distinct from 20261217T061416Z-lambda-microvms-over-long-imageversion-path-label-answered-404-instead.md, which is about a wrong STATUS on an imageVersion label; here the status is correct and only the message text diverges.

Hypothesis (not stated by the model or the recording): the lifecycle lookup path rewrites the identifier before it reaches the message builder rather than passing through the label as received — the GetMicrovm rendering ends in a 64-hex-character digest appended after a truncated run of padding, which is the signature of a shorten-to-256-by-hashing step, not of a verbatim echo.

Cause 1 of 4: GetMicrovm — maximum-length absent microVM identifier.
  AWS: Smithy GetMicrovm.microvmIdentifier -> MicrovmIdentifier, @httpLabel @required, @length min 1 max 256; modeled errors include ResourceNotFoundException (@error client, @httpError 404) and ValidationException (400). Recorded response: 404 whose `$.message` is `MicroVM not found: ` + the identifier the request sent (the comparator reports that span as `<invalid-microvm-id>`); the message text itself is recorded behavior only, the model documents ResourceNotFoundException merely as "The specified resource does not exist."
  Emulator: 404 (status and error class correct), but `$.message` reads `MicroVM not found: sim2real-probe-mvm-xxxx…xxxx<64 hex characters>` — an identifier span the comparator reports as value_mismatch against the one the request carried.
  Why: a client that parses or surfaces the service message to report which MicroVM it failed to find is shown an identifier it never sent, so error reporting and any id round-trip through the message break.
  Fix: the GetMicrovm handler's not-found path and the shared not-found message builder it calls — the identifier must be interpolated as the request's path label was received, with no truncation, padding-collapse or digest substitution.
  Traces: lambda-microvms-microvm-identifier-length-bound#task#2. Code: services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/ops/get_microvm.rs:186-198 and services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/state.rs:1099-1101 (`microvm_not_found_message`).

Cause 2 of 4: SuspendMicrovm — same message, same edge.
  AWS: Smithy SuspendMicrovm.microvmIdentifier -> MicrovmIdentifier @httpLabel @required @length 1..256; POST /2025-09-09/microvms/{microvmIdentifier}/suspend; ResourceNotFoundException @httpError 404. Recorded: 404 with `MicroVM not found: ` + the identifier as sent.
  Emulator: 404 with `MicroVM not found: microvm-0000…0000` — the identifier span does not equal the one the request carried.
  Why/Fix: as Cause 1, in the SuspendMicrovm handler's not-found path.
  Traces: lambda-microvms-suspend-identifier-length-edge#task#2.

Cause 3 of 4: ResumeMicrovm — same message, same edge.
  AWS: Smithy ResumeMicrovm.microvmIdentifier @httpLabel @required @length 1..256; POST /2025-09-09/microvms/{microvmIdentifier}/resume; ResourceNotFoundException @httpError 404. Recorded: 404 with `MicroVM not found: ` + the identifier as sent.
  Emulator: 404 with `MicroVM not found: sim2real-probe-mvm-<run token>xxxx…xxxx`, which the comparator reports as value_mismatch against the request's identifier.
  Why/Fix: as Cause 1, in the ResumeMicrovm handler's not-found path.
  Traces: lambdamicrovms-resume-microvm-identifier-length-edge#task#2.

Cause 4 of 4: TerminateMicrovm — same message, same edge.
  AWS: Smithy TerminateMicrovm.microvmIdentifier @httpLabel @required @length 1..256; DELETE /2025-09-09/microvms/{microvmIdentifier}; ResourceNotFoundException @httpError 404. Recorded: 404 with `MicroVM not found: ` + the identifier as sent.
  Emulator: 404 with `MicroVM not found: sim2real-probe-mvm-<run token>xxxx…xxxx`, value_mismatch on the identifier span.
  Why/Fix: as Cause 1, in the TerminateMicrovm handler's not-found path.
  Traces: lambdamicrovms-terminate-microvm-identifier-length-edge#task#2.

All four causes must be closed — the status is already right in every one, so only `$.message` has to change, and the fix is one shared rule: the fixed text `MicroVM not found: ` plus the request's identifier verbatim.

## Evidence
Representative (Cause 1, GetMicrovm, lambda-microvms-microvm-identifier-length-bound#task#2): expected status 404, actual status 404 — only `$.message` diverges.

Expected ($.message): `MicroVM not found: <invalid-microvm-id>` (the bracketed token is how the replay comparator names the identifier the request carried for this run; the fixed text is `MicroVM not found: `).
Actual ($.message):   `MicroVM not found: sim2real-probe-mvm-xxxxxxxx…xxxxxxx7f0f22d045add0951c7d648211fb3c735ff3ac04b6befd26b8fbdc5669e83c15`

The other three clusters are the same verdict on the same key:
- SuspendMicrovm, lambda-microvms-suspend-identifier-length-edge#task#2: expected `MicroVM not found: <invalid-microvm-id>`, got `MicroVM not found: microvm-00000000…0000` (404 -> 404, keys=$.message).
- ResumeMicrovm, lambdamicrovms-resume-microvm-identifier-length-edge#task#2: expected `MicroVM not found: <invalid-microvm-id>`, got `MicroVM not found: sim2real-probe-mvm-95ff9085xxxx…xxxx` (404 -> 404, keys=$.message).
- TerminateMicrovm, lambdamicrovms-terminate-microvm-identifier-length-edge#task#2: expected `MicroVM not found: <invalid-microvm-id>`, got `MicroVM not found: sim2real-probe-mvm-75cab586xxxx…xxxx` (404 -> 404, keys=$.message).

Divergence keys reported by the replay: `service=lambda-microvms|GetMicrovm|status=404->404|keys=$.message`, `…|SuspendMicrovm|…`, `…|ResumeMicrovm|…`, `…|TerminateMicrovm|…`.

Note on what is and is not a requirement here: the per-run tokens (`95ff9085`, `75cab586`, the 64-hex tail) and the padding fillers are values the request supplies, not part of the template. The requirement is the template — fixed text `MicroVM not found: ` plus the identifier the request carried, reproduced as received — and the 404 ResourceNotFoundException class that carries it.

Smithy grounding: MicrovmIdentifier @length {min:1, max:256}; ResourceNotFoundException @error client @httpError 404 on GetMicrovm, SuspendMicrovm, ResumeMicrovm and TerminateMicrovm. Emulator source: the single builder `microvm_not_found_message` (state.rs:1099) is reached from each lifecycle handler's not-found branch.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (simparity-wire-aws-v1).
2. Cause 1: GET /2025-09-09/microvms/{microvmIdentifier} with a maximum-length (256-character), well-formed but absent microVM identifier — fixture lambda-microvms-microvm-identifier-length-bound, step task#2.
3. Observe the response is 404 ResourceNotFoundException as expected, but `$.message` quotes an identifier that is not the one the request path carried.
4. Repeat for each bundled cause with the fixture#step pairs in trace_ids: lambda-microvms-suspend-identifier-length-edge#task#2 (POST …/suspend), lambdamicrovms-resume-microvm-identifier-length-edge#task#2 (POST …/resume), lambdamicrovms-terminate-microvm-identifier-length-edge#task#2 (DELETE …).
5. All four must answer `MicroVM not found: <the identifier exactly as the request sent it>` before this is closed.
