Issue-Source: trace-sweep-divergence
Issue-Trace: test-state-map-item-reader-data-utf8-byte-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: test-state-map-item-reader-data-utf8-byte-bound
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions|TestState|2xx->2xx|$.inspectionData.afterItemSelector
Issue-Key: stepfunctions|TestState|2xx->2xx|$.inspectionData.maxConcurrency
Issue-Key: stepfunctions|TestState|4xx->2xx|$.__type
Issue-Key: stepfunctions|TestState|4xx->2xx|$.message
Issue-Key: stepfunctions|TestState|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 4193ba347a4ab902e1c71afa307e4b7875069e1c

# stepfunctions: TestState on a Distributed Map omits Map inspection fields and skips the mapItemReaderData size bound

> _Note: this issue was identified against the code base at commit `4193ba347a4ab902e1c71afa307e4b7875069e1c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestState

## Description
The shared fault is TestState's handling of stateConfiguration.mapItemReaderData for a Map state: the Map-specific inspection output is not produced, and the member's modelled size bound is not enforced. 2 causes.

Cause 1 of 2 — TestState omits the Map inspection fields when mapItemReaderData is supplied.
AWS: Smithy: TestState.stateConfiguration -> TestStateConfiguration.mapItemReaderData -> SensitiveData, "The data read by ItemReader in Distributed Map states as found in its original source"; the output's inspectionData -> InspectionData models afterItemSelector ("An array containing the inputs for each Map iteration, transformed by the ItemSelector specified in a Map state") and maxConcurrency ("The max concurrency of the Map state", @range min 0). For a Map state tested with mapItemReaderData, AWS populates both: afterItemSelector is a JSON array with one element per item read, each element the item after the state's ItemSelector transform, and maxConcurrency is the Map state's effective max concurrency — 0 when the definition sets none.
Emulator: 200, but inspectionData.afterItemSelector and inspectionData.maxConcurrency are both absent (None).
Why: inspecting the per-iteration input and the concurrency the service resolved is the whole point of TestState on a Distributed Map; a caller debugging an ItemSelector sees no transformed items at all and cannot tell an empty transform from an unimplemented one, and tooling that reads maxConcurrency gets nothing instead of 0.
Fix: TestState's handler/response builder for Map states — populate InspectionData.afterItemSelector from the items parsed out of mapItemReaderData after applying the state's ItemSelector, and emit the resolved maxConcurrency (0 when unspecified).
Traces: test-state-map-item-reader-data-utf8-byte-bound#task#1.

Cause 2 of 2 — an over-long mapItemReaderData is accepted instead of refused.
AWS: Smithy: TestStateConfiguration.mapItemReaderData -> SensitiveData @length 0..262144, and TestState models ValidationException (client, HTTP 400). A value whose UTF-8 encoding exceeds 262144 bytes is refused with 400, __type "com.amazon.coral.validate#ValidationException" and the standard constraint sentence "1 validation error detected: Value at 'stateConfiguration.mapItemReaderData' failed to satisfy constraint: Member must have size less than or equal to 262144 bytes in UTF-8 encoding". Fixed text: `1 validation error detected: Value at '` / `' failed to satisfy constraint: Member must have size less than or equal to ` / ` bytes in UTF-8 encoding`; the variable parts are the member path (stateConfiguration.mapItemReaderData) and the modelled limit (262144) — note the bound is counted in UTF-8 BYTES, not characters, so a multi-byte payload under 262144 characters can still exceed it.
Emulator: 200 with a normal TestState result — no __type, no message, no refusal.
Why: a client that depends on AWS rejecting an oversized ItemReader payload gets a success here, so the quota-handling branch is never exercised and the emulator accepts inputs no real account accepts; the byte-vs-character distinction in particular goes untested.
Fix: TestState's input validation — enforce the @length bound on stateConfiguration.mapItemReaderData over the UTF-8 byte length and raise ValidationException with the standard constraint sentence.
Traces: test-state-map-item-reader-data-utf8-byte-bound#task#3.

No open issue covers TestState inspection output or the mapItemReaderData bound; the open Distributed-Map issues (e.g. 20261118T223438Z-stepfunctions-a-distributed-map-with-an-s3-csv.md, 20261211T111532Z-stepfunctions-5-net-new-causes-in-map-map.md) concern Map execution semantics, not TestState.

## Evidence
Cause 1 — test-state-map-item-reader-data-utf8-byte-bound#task#1, TestState: status 200 both sides, but $.inspectionData.afterItemSelector expected '[{"index":0,"id":"k0"}, {"index":1,"id":"k1"}]' (one element per item read, after the ItemSelector transform) and got None; $.inspectionData.maxConcurrency expected 0 and got None.
Cause 2 — test-state-map-item-reader-data-utf8-byte-bound#task#3, TestState: expected status 400 with $.__type 'com.amazon.coral.validate#ValidationException' and $.message "1 validation error detected: Value at 'stateConfiguration.mapItemReaderData' failed to satisfy constraint: Member must have size less than or equal to 262144 bytes in UTF-8 encoding"; got status 200 with neither field.

## Steps to Reproduce
1. Replay the wire corpus (replay_wire_corpus) against the emulator built from this checkout.
2. Cause 1: call TestState with a DISTRIBUTED Map definition that has an ItemSelector, inspectionLevel TRACE, and stateConfiguration.mapItemReaderData holding the source items — the response's inspectionData must carry afterItemSelector (the per-iteration inputs after the ItemSelector) and maxConcurrency (0 when the definition sets none). Fixture test-state-map-item-reader-data-utf8-byte-bound, step task#1.
3. Cause 2: repeat the call with stateConfiguration.mapItemReaderData whose UTF-8 encoding exceeds 262144 bytes — it must answer 400 ValidationException with the constraint sentence quoted in the evidence. Fixture test-state-map-item-reader-data-utf8-byte-bound, step task#3.
