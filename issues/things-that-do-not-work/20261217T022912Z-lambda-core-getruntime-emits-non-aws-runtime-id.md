Issue-Source: trace-sweep-divergence
Issue-Trace: lambdacore-runtime-create-list-delete-lifecycle
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambdacore-runtime-create-list-delete-lifecycle
Issue-Shape-Id: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Key: lambda-core|GetRuntime|2xx->2xx|$.Created
Issue-Key: lambda-core|GetRuntime|2xx->2xx|$.Id
Issue-Key: lambda-core|GetRuntime|2xx->2xx|$.LastModified
Issue-Key: lambda-core|GetRuntime|2xx->2xx|$.PendingDeletionAt
Issue-Finder-Service: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Trace-Services: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Commit: 4b0bee0e311f30513a8a7fcd88f7e784d2be9ed0

# lambda-core GetRuntime emits non-AWS runtime Id and timestamp renderings

> _Note: this issue was identified against the code base at commit `4b0bee0e311f30513a8a7fcd88f7e784d2be9ed0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRuntime

## Description
Two net-new wire divergences where GetRuntime returns HTTP 200 with the right members but renders the service-generated ones in a form AWS does not use. The corpus pins the SHAPE of these members (they are per-run values, so the recording asserts their form rather than their literal text) and the emulator's form does not satisfy it. Both clusters are the same rendering fault reached in two runtime states, and each is a separate cluster to close.

Cause 1 of 2 — GetRuntime on an ACTIVE runtime: Id, Created and LastModified are shaped wrongly.
AWS: Smithy (com.amazonaws.lambdacore) GetRuntimeResponse declares Id (String, 'The unique identifier of the runtime', @notProperty), Created and LastModified (@required, RuntimeTimestamp = string @length(min:1,max:64), 'a timestamp, represented as a string'). The model fixes no @timestampFormat, so the form is recorded behavior only: the recording asserts a shape for all three that the emulator's values fail. Hypothesis: this is the Lambda control plane, which renders a date-time string with millisecond precision and a numeric UTC offset (yyyy-MM-dd'T'HH:mm:ss.SSS+0000) and mints the runtime Id as an opaque service-generated token, so neither a microsecond 'Z'-suffixed instant nor a dense ordinal passes a shape that admits only the recorded form.
Emulator: Id is 'rt-' plus a zero-padded store counter (observed 'rt-0000000000000001'), minted by the store's mint_runtime_id and stored by the CreateRuntime handler (services/service-com-amazonaws-lambdacore-lambdacoreapiservice/src/ops/create_runtime.rs:246), then reported by GetRuntime (src/ops/get_runtime.rs:208-209). Created/LastModified are rendered by state::runtime::timestamp (src/state/runtime.rs:113-117) via aws_smithy_types::DateTime Format::DateTime, which yields a six-digit fractional second and a 'Z' suffix (observed '2026-12-17T02:23:37.656493Z').
Why: a client that parses the timestamp with the strict format its SDK/AWS documents for this API fails to deserialise or rounds wrongly, and an Id that is a dense per-store ordinal is both guessable and collides with ids from another emulator run, so round-tripping or caching an Id behaves differently than against AWS.
Fix: the runtime projection/serialisation path — the id minting in state (mint_runtime_id) and the single timestamp renderer state::runtime::timestamp, which every runtime response reads from.
Traces: lambdacore-runtime-create-list-delete-lifecycle#task#2 (cluster also covers #task#4).

Cause 2 of 2 — GetRuntime on a runtime in PENDING_DELETION: PendingDeletionAt is shaped wrongly too.
AWS: GetRuntimeResponse.PendingDeletionAt -> RuntimeTimestamp ('present only when State is PENDING_DELETION. The date and time at which the runtime will be permanently deleted'), same string form as Created/LastModified; recorded behavior only, shape-asserted by the fixture.
Emulator: after a scheduled delete, the same renderer produces the same non-conforming form for PendingDeletionAt in addition to Created, LastModified and the ordinal Id (observed '2026-12-24T02:23:37.694503Z'), so the deletion-window field a client polls on is unparseable in the same way.
Why: the scheduled-deletion window is exactly the value a client compares against its own clock to decide whether a restore is still possible; a rendering the client's date parser rejects breaks that decision.
Fix: same renderer — once state::runtime::timestamp emits AWS's form, every runtime timestamp member (Created, LastModified, PendingDeletionAt) follows.
Traces: lambdacore-runtime-create-list-delete-lifecycle#task#6.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout (score 87.8%, 15 of 123 steps mismatched).

Cause 1 — lambdacore-runtime-create-list-delete-lifecycle#task#2 (cluster of 2, also #task#4), GetRuntime, expected_status 200 / actual_status 200: $.Created value_mismatch (expected '<shaped-not-asserted>', got '2026-12-17T02:23:37.656493Z'); $.Id value_mismatch (expected '<shaped-not-asserted>', got 'rt-0000000000000001'); $.LastModified value_mismatch (expected '<shaped-not-asserted>', got '2026-12-17T02:23:37.656493Z'). divergence_key service=lambda-core|GetRuntime|status=200->200|keys=$.Created,$.Id,$.LastModified.

Cause 2 — lambdacore-runtime-create-list-delete-lifecycle#task#6, GetRuntime, expected_status 200 / actual_status 200: $.Created, $.Id, $.LastModified as above plus $.PendingDeletionAt value_mismatch (expected '<shaped-not-asserted>', got '2026-12-24T02:23:37.694503Z'). divergence_key service=lambda-core|GetRuntime|status=200->200|keys=$.Created,$.Id,$.LastModified,$.PendingDeletionAt.

The quoted instants and the ordinal are one run's values and are not themselves the requirement; the divergence is that their FORM fails the shape the recording asserts for these members.

## Steps to Reproduce
1. git_clone, then replay_wire_corpus() on trace set simparity-wire-aws-v1.
2. Cause 1: POST /2026-10-01/runtimes to create a runtime, then GET /2026-10-01/runtimes/<name> (fixture lambdacore-runtime-create-list-delete-lifecycle, step task#2; same cluster at step task#4) — inspect $.Id, $.Created and $.LastModified: Id is 'rt-' + a zero-padded store ordinal and the timestamps carry a 6-digit fraction with a 'Z' suffix.
3. Cause 2: DELETE the runtime to schedule its deletion, then GET it again (same fixture, step task#6) — $.PendingDeletionAt is rendered the same non-conforming way alongside the other three members.
