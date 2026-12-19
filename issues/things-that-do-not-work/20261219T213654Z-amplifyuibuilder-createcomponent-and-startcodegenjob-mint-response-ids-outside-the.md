Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-codegen-job-start-and-read
Issue-Step: setup#2
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-codegen-job-start-and-read amplifyuibuilder-component-list-membership amplifyuibuilder-component-update-then-export
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|CreateComponent|2xx->2xx|$.id
Issue-Key: amplifyuibuilder|StartCodegenJob|2xx->2xx|$.id
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: 33a9ed97950760e770d68ec3d83231a02929dd6d

# CreateComponent and StartCodegenJob mint response ids outside the recorded identifier shape

> _Note: this issue was identified against the code base at commit `33a9ed97950760e770d68ec3d83231a02929dd6d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComponent

## Description
This issue carries TWO causes. Both are the same fault — a create/start handler answers the recorded status with the recorded payload, but the identifier it mints for the new resource is not an acceptable instance of the identifier shape the recorded create response carries. They are bundled because they share one service (amplifyuibuilder), one id minter and one fix site. A fixer must close BOTH before submitting.

Cause 1 of 2: CreateComponent answers 200 with a Component payload whose `$.id` is not an instance of the recorded identifier shape. Representative: fixture amplifyuibuilder-codegen-job-start-and-read, step setup#2 (cluster of 4 steps, also amplifyuibuilder-component-list-membership#setup#2, amplifyuibuilder-component-list-membership#setup#3, amplifyuibuilder-component-update-then-export#setup#2).
  AWS: recorded behavior only. Smithy (services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json): CreateComponent is POST /app/{appId}/environment/{environmentName}/components, http code 200 (codeDefaulted), input { appId @httpLabel @required, environmentName @httpLabel @required, clientToken @httpQuery(clientToken) @idempotencyToken, componentToCreate @httpPayload @required -> CreateComponentData }, output { entity @httpPayload -> Component }, errors InternalServerException(500), InvalidParameterException(400), ResourceConflictException(409), ServiceQuotaExceededException(402), @idempotent. The response body IS the Component, so the asserted `$.id` is `Component$id`: @required targeting `Uuid`, doc "The unique ID of the component." Shape `Uuid` is a bare {"type": "string"} with NO @length, NO @pattern and no format trait, so the model states nothing at all about the id's spelling and the recording is the only source of the requirement. The corpus records the create response's `id` as a shaped value (`<shaped-not-asserted>`) and asserts the served value against that recorded shape, not against one run's literal. The 200 status and every other Component member agree with the recording.
  Emulator: answers 200 and the replay reports `$.id: value_mismatch (expected '<shaped-not-asserted>', got 'ebc5cd92-0bcc-49f4-948c-d9639b0ebb52')`. That literal is THIS run's value and is NOT the requirement; it is quoted only to identify the value space the emulator draws from — a canonical lower-case RFC 4122 version-4 UUID (8-4-4-4-12 hex with the version and variant nibbles set) minted by the service's one shared id minter. No other key, and not the status, diverges on this step. Hypothesis: the identifier the recorded wire carries for a newly created component is not drawn the way the emulator draws one, so the minted value is not an instance of the recorded identifier shape; neither the model nor the recording states the generator, so only the divergence itself is asserted.
  Why: the id a create hands back is the only handle a client has on the new component. GetComponent, UpdateComponent and DeleteComponent address it through the @httpLabel `id` in their URIs, ListComponents and ExportComponents project it, and the component ARN the tagging surface parses is built from it. A client that stores the create's id, or that correlates it against ids recorded from the real service, is handed an identifier from a different value space than AWS issues, so request sequences recorded against AWS do not replay.
  Fix: the component create handler's id minting and the Component payload serializer that reports it — specifically the shared minter the create calls, not the handler's own body assembly.
  Traces: amplifyuibuilder-codegen-job-start-and-read#setup#2 (representative), amplifyuibuilder-component-list-membership#setup#2, amplifyuibuilder-component-list-membership#setup#3, amplifyuibuilder-component-update-then-export#setup#2.

Cause 2 of 2: StartCodegenJob answers 200 with a CodegenJob payload whose `$.id` is not an instance of the recorded identifier shape. Fixture amplifyuibuilder-codegen-job-start-and-read, step task#3 (cluster of 1).
  AWS: recorded behavior only. Smithy (same model): StartCodegenJob is POST /app/{appId}/environment/{environmentName}/codegen-jobs, http code 200 (codeDefaulted), input { appId @httpLabel @required -> AppId (@length 1..20, @pattern ^d[a-z0-9]+$), environmentName @httpLabel @required, clientToken @httpQuery(clientToken) @idempotencyToken, codegenJobToCreate @httpPayload @required -> StartCodegenJobData }, output { entity @httpPayload -> CodegenJob }, errors InternalServerException(500), InvalidParameterException(400), ThrottlingException(429). The response body IS the CodegenJob, so the asserted `$.id` is `CodegenJob$id`: @required targeting the same bare `Uuid` string shape, doc "The unique ID for the code generation job." Again the model constrains nothing about its spelling, so the recorded shaped value is the only statement of the requirement. The 200 status and every other CodegenJob member agree with the recording.
  Emulator: answers 200 and the replay reports `$.id: value_mismatch (expected '<shaped-not-asserted>', got 'cac73374-3a4f-4846-8644-a907872a52a7')`. Again a per-run value, quoted only to show the value space: a canonical version-4 UUID from the same shared minter. Status and all other keys match.
  Why: the codegen job id is the handle GetCodegenJob's @httpLabel `id` takes and the key ListCodegenJobs projects; a client that polls the job it just started, or that replays a sequence recorded against AWS, addresses an identifier from a value space the service does not issue.
  Fix: the codegen-job start handler's id minting and the CodegenJob payload serializer — the same shared minter as Cause 1, so one change to the minter closes both, but each must be re-replayed.
  Traces: amplifyuibuilder-codegen-job-start-and-read#task#3.

Related open issues that do NOT cover these causes: "CreateForm mints a form id outside the recorded identifier shape" (20261217T045535Z-amplifyuibuilder-createform-mints-a-form-id-outside-the-recorded.md) carries the same fault for CreateForm only and does not carry either replay key here; the replay reports both clusters with an empty `owned_by` and an empty `stub_path`, so no open issue carries them. "CreateForm body-rejection document words the admitted enum values differently from the recorded refusal" (20261213T022536Z-...) and "TagResource accepts reserved aws: tag keys instead of refusing them with InvalidParameterException" (20261216T210421Z-...) are unrelated. A resolved issue that once named generated component or codegen-job ids (20261212T101707Z-amplifyuibuilder-generated-resource-ids-in-createcomponent-and-startcodegenjob-responses.md, status fixed) does not cover these failures either, since the replay still reports them.

Code: services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs lines 1716-1731 (`mint_unused_id`, whose doc states it is "the one place the minting rule lives: every resource of this service that is addressed by (appId, environmentName, id) mints its id the same way") and 1749-1767 (`next_uuid`, whose doc states the id is "a version 4 UUID whose 122 free bits are the leading bits of a SHA-256 digest over this store's seed, a counter and the clock" and that it is "[s]hared by every `Uuid` this service mints — a component id and a codegen job id are drawn from the same counter"); the layout is rendered by ::service_common::uuid_from_random_bytes. The per-kind component and codegen-job minters delegate to those.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true ("/__admin/health answered 200 and the :38075 data listener accepts"), bootstrap_signal false, 16 fixtures replayed, 138 steps total, 130 passed, 8 mismatched, 0 blocked, 0 errored, score 94.2%, 5 divergence clusters.

Cause 1 cluster (representative, bundle representative):
- operation CreateComponent, service amplifyuibuilder, fixture amplifyuibuilder-codegen-job-start-and-read, step setup#2
- divergence_key: service=amplifyuibuilder|CreateComponent|status=200->200|keys=$.id
- verdict mismatch; expected_status 200, actual_status 200 (the status MATCHES)
- detail: "$.id: value_mismatch (expected '<shaped-not-asserted>', got 'ebc5cd92-0bcc-49f4-948c-d9639b0ebb52')"
- affected_count 4: amplifyuibuilder-codegen-job-start-and-read#setup#2, amplifyuibuilder-component-list-membership#setup#2, amplifyuibuilder-component-list-membership#setup#3, amplifyuibuilder-component-update-then-export#setup#2
- stub_path empty; owned_by empty (no open issue carries this replay key)

Cause 2 cluster:
- operation StartCodegenJob, service amplifyuibuilder, fixture amplifyuibuilder-codegen-job-start-and-read, step task#3
- divergence_key: service=amplifyuibuilder|StartCodegenJob|status=200->200|keys=$.id
- verdict mismatch; expected_status 200, actual_status 200
- detail: "$.id: value_mismatch (expected '<shaped-not-asserted>', got 'cac73374-3a4f-4846-8644-a907872a52a7')"
- affected_count 1
- stub_path empty; owned_by empty

Expected vs actual for both: expected an `id` that is an instance of the shape the recorded 200 create/start response carries; actual a store-minted canonical version-4 UUID. The status, the error-free outcome and every other member of each payload agree with the recording, so the divergence is confined to the identifier's value space. The quoted UUIDs are per-run values and are not themselves requirements.

Model evidence (smithy_query, model_path services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json):
- CreateComponent: POST /app/{appId}/environment/{environmentName}/components, code 200 (codeDefaulted), output { entity @httpPayload -> Component }, @idempotent.
- StartCodegenJob: POST /app/{appId}/environment/{environmentName}/codegen-jobs, code 200 (codeDefaulted), output { entity @httpPayload -> CodegenJob }.
- shape Component: member `id` @required -> Uuid, doc "The unique ID of the component."
- shape CodegenJob: member `id` @required -> Uuid, doc "The unique ID for the code generation job."
- shape Uuid: { "type": "string" } — no length, no pattern, no format trait, so the model constrains nothing about either id's spelling and the recording is the only source of the requirement.

Code evidence: services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs — `mint_unused_id` (l.1716-1731) draws every candidate from `next_uuid` (l.1749-1767), the one generator behind every `Uuid` this service mints, shared by component and codegen-job ids alike.

## Steps to Reproduce
1. Build the emulator from this checkout and boot it (the replay reports /__admin/health 200 and the data listener accepting).
2. Replay fixture amplifyuibuilder-codegen-job-start-and-read from trace set simparity-wire-aws-v1.
3. Cause 1 — step setup#2 issues POST /app/{appId}/environment/{environmentName}/components with a valid componentToCreate payload. The emulator answers 200 and the response payload's `$.id` fails the corpus's shaped-id assertion: detail "$.id: value_mismatch (expected '<shaped-not-asserted>', got '<a version-4 UUID minted by the store>')". Verdict mismatch, expected status 200, actual status 200, sole diverging key `$.id`; cluster key service=amplifyuibuilder|CreateComponent|status=200->200|keys=$.id, 4 steps affected (the same step also occurs as amplifyuibuilder-component-list-membership#setup#2, #setup#3 and amplifyuibuilder-component-update-then-export#setup#2).
4. Cause 2 — step task#3 of the same fixture issues POST /app/{appId}/environment/{environmentName}/codegen-jobs with a valid codegenJobToCreate payload. The emulator answers 200 and the response payload's `$.id` fails the same shaped-id assertion: detail "$.id: value_mismatch (expected '<shaped-not-asserted>', got '<a version-4 UUID minted by the store>')". Verdict mismatch, expected status 200, actual status 200; cluster key service=amplifyuibuilder|StartCodegenJob|status=200->200|keys=$.id, 1 step affected.
5. Re-replay BOTH amplifyuibuilder-codegen-job-start-and-read#setup#2 and amplifyuibuilder-codegen-job-start-and-read#task#3 after a fix to confirm each served id is an instance of the recorded identifier shape; also re-replay amplifyuibuilder-component-list-membership and amplifyuibuilder-component-update-then-export for the rest of Cause 1's cluster.
