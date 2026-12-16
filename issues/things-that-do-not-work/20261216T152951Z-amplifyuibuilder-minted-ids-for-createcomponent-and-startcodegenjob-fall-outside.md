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
Issue-Commit: b2a21c15c5343a3c3dd9cd3448abe1da2e31c70e

# Minted ids for CreateComponent and StartCodegenJob fall outside the recorded identifier shape

> _Note: this issue was identified against the code base at commit `b2a21c15c5343a3c3dd9cd3448abe1da2e31c70e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComponent

## Description
This issue carries TWO causes. Both are the same fault seen on two different creates of this service: the resource id the create hands back is drawn from a value space that is not an instance of the identifier shape the recorded create response carries. Both causes must be closed before submitting, and each must be re-replayed on its own fixture step.

Cause 1 of 2: CreateComponent answers 200 with a Component payload whose `$.id` is not an acceptable instance of the identifier shape the recorded create response carries. Fixture amplifyuibuilder-codegen-job-start-and-read, step setup#2 (cluster of 4: also amplifyuibuilder-component-list-membership#setup#2, amplifyuibuilder-component-list-membership#setup#3, amplifyuibuilder-component-update-then-export#setup#2).
  AWS: recorded behavior only. Smithy (model services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json): CreateComponent is POST /app/{appId}/environment/{environmentName}/components, http code 200 (defaulted), output member `entity` @httpPayload -> Component, so the response body IS the Component and the asserted `$.id` is `Component$id`. `Component$id` is @required targeting `Uuid`, and shape `Uuid` is a bare `{"type": "string"}` with NO @length, NO @pattern and no format trait, so the model states no id format at all and the recording is the only source of the requirement. The corpus records the create response's `id` as a shaped value (`<shaped-not-asserted>`) and asserts the served value against that shape rather than against one run's literal. The status (200) and every other Component member agree with the recording.
  Emulator: answers 200 with the component payload, and the replay reports `$.id: value_mismatch (expected '<shaped-not-asserted>', got 'e396e48d-0aea-493a-9f99-8db83de70f21')`. That literal is THIS run's value and is NOT the requirement; it is quoted only to identify the value space the emulator draws from — a canonical lower-case RFC 4122 version-4 UUID (8-4-4-4-12 hex with the version/variant nibbles set) minted by the service's one shared id minter. No other key and not the status diverge on this step. Hypothesis: the identifier the recorded wire carries for a newly created component is not drawn the way the emulator draws one, so the minted value is not an instance of the recorded identifier shape; neither the model nor the recording states the generator, so only the divergence itself is asserted.
  Why: the id a create hands back is the only handle a client has on the new component. GetComponent, UpdateComponent and DeleteComponent all address it through the @httpLabel `id` in their URIs, the component ARN the tagging surface parses is built from it, and ListComponents/ExportComponents project it. A client that stores the create's id, or that correlates it against ids recorded from the real service, is handed an identifier from a different value space than AWS issues, so request sequences recorded against AWS do not replay.
  Fix: the component create handler's id minting and the Component payload serializer that reports it — specifically the shared minter the create calls, not the handler's own body assembly.

Cause 2 of 2: StartCodegenJob answers 200 with a CodegenJob payload whose `$.id` is not an acceptable instance of the identifier shape the recorded start response carries. Fixture amplifyuibuilder-codegen-job-start-and-read, step task#3 (cluster of 1).
  AWS: recorded behavior only. Smithy (same model): StartCodegenJob is POST /app/{appId}/environment/{environmentName}/codegen-jobs, http code 200 (defaulted), output member `entity` @httpPayload -> CodegenJob, so the asserted `$.id` is `CodegenJob$id`, @required targeting the same bare `Uuid` string shape — no length, no pattern, no format trait. The corpus records the started job's `id` as a shaped value (`<shaped-not-asserted>`). The status (200) and every other CodegenJob member agree with the recording.
  Emulator: answers 200 with the codegen-job payload, and the replay reports `$.id: value_mismatch (expected '<shaped-not-asserted>', got '1da8fabb-e986-4c81-8bcf-9d40e398b331')` — again THIS run's literal, quoted only to name the value space: the same store-minted canonical version-4 UUID. No other key and not the status diverge.
  Why: the started job's id is the handle GetCodegenJob is polled with (and the one ListCodegenJobs projects), so a client that starts a job and then reads it back with an id correlated against AWS-recorded ids addresses nothing.
  Fix: the codegen-job start handler's id minting and the CodegenJob payload serializer that reports it — the same shared minter.

Shared root: both creates draw from one generator. The resolved (fixed) issue "Generated resource ids in CreateComponent and StartCodegenJob responses diverge from the recorded wire" (20261212T101707Z-amplifyuibuilder-generated-resource-ids-in-createcomponent-and-startcodegenjob-responses.md) named these same two operations, but it is RESOLVED and both clusters still diverge on this checkout with an empty `owned_by` and an empty `stub_path`, so no open issue carries either replay key. The open issue "CreateForm returns a generated form id the recorded wire does not match" (20261213T185248Z-amplifyuibuilder-createform-returns-a-generated-form-id-the-recorded.md) carries the CreateForm cluster of the same fault and does NOT carry these two keys.

Traces: amplifyuibuilder-codegen-job-start-and-read#setup#2 (CreateComponent, cluster of 4) and amplifyuibuilder-codegen-job-start-and-read#task#3 (StartCodegenJob, cluster of 1). Code: services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs lines 1716-1731 (`mint_unused_id`, whose doc states it is "the one place the minting rule lives: every resource of this service that is addressed by (appId, environmentName, id) mints its id the same way") and 1749 onward (`next_uuid`, whose doc states the id is "a version 4 UUID whose 122 free bits are the leading bits of a SHA-256 digest over this store's seed, a counter and the clock" and that it is "shared by every `Uuid` this service mints"). The per-kind `mint_component_id` / codegen-job counterpart delegate to those.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true ("/__admin/health answered 200 and the :44933 data listener accepts"), bootstrap_signal false, 16 fixtures replayed, 138 steps total, 113 passed, 12 mismatched, 13 blocked, 0 errored, score 81.9%, 8 divergence clusters.

Cause 1 cluster (representative):
- operation CreateComponent, service amplifyuibuilder, fixture amplifyuibuilder-codegen-job-start-and-read, step setup#2
- divergence_key: service=amplifyuibuilder|CreateComponent|status=200->200|keys=$.id
- verdict mismatch; expected_status 200, actual_status 200 (the status MATCHES)
- detail: "$.id: value_mismatch (expected '<shaped-not-asserted>', got 'e396e48d-0aea-493a-9f99-8db83de70f21')"
- affected_count 4: amplifyuibuilder-codegen-job-start-and-read#setup#2, amplifyuibuilder-component-list-membership#setup#2, amplifyuibuilder-component-list-membership#setup#3, amplifyuibuilder-component-update-then-export#setup#2
- stub_path empty; owned_by empty (no open issue carries this replay key)

Cause 2 cluster:
- operation StartCodegenJob, service amplifyuibuilder, fixture amplifyuibuilder-codegen-job-start-and-read, step task#3
- divergence_key: service=amplifyuibuilder|StartCodegenJob|status=200->200|keys=$.id
- verdict mismatch; expected_status 200, actual_status 200
- detail: "$.id: value_mismatch (expected '<shaped-not-asserted>', got '1da8fabb-e986-4c81-8bcf-9d40e398b331')"
- affected_count 1; stub_path empty; owned_by empty

Expected vs actual, both causes: expected an `id` that is an instance of the shape the recorded 200 create response carries; actual a store-minted canonical version-4 UUID. The status, the error-free outcome and every other member of each payload agree with the recording, so each divergence is confined to the identifier's value space. The two quoted UUIDs are per-run values and are not themselves requirements.

Model evidence (smithy_query, model_path services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json):
- CreateComponent: POST /app/{appId}/environment/{environmentName}/components, code 200 (codeDefaulted), input { appId @httpLabel @required, environmentName @httpLabel @required, clientToken @httpQuery(clientToken) @idempotencyToken, componentToCreate @httpPayload @required -> CreateComponentData }, output { entity @httpPayload -> Component }, errors InternalServerException(500), InvalidParameterException(400), ResourceConflictException(409), ServiceQuotaExceededException(402), @idempotent.
- StartCodegenJob: POST /app/{appId}/environment/{environmentName}/codegen-jobs, code 200 (codeDefaulted), output { entity @httpPayload -> CodegenJob }, errors InternalServerException(500), InvalidParameterException(400), ThrottlingException(429).
- shape Component: member `id` @required -> Uuid, doc "The unique ID of the component."
- shape CodegenJob: member `id` @required -> Uuid, doc "The unique ID for the code generation job."
- shape Uuid: { "type": "string" } — no length, no pattern, no format trait, so the model constrains nothing about the id's spelling and the recording is the only source of the requirement.

Code evidence: services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs — `mint_unused_id` (l.1716-1731) draws every candidate from `next_uuid` (l.1749 onward); `next_uuid`'s doc confirms one shared generator behind every `Uuid` this service mints ("a component id and a codegen job id are drawn from the same counter"), which is why both causes travel together.

## Steps to Reproduce
1. Build the emulator from this checkout and boot it (the replay reports /__admin/health 200 and the data listener accepting).
2. Replay fixture amplifyuibuilder-codegen-job-start-and-read from trace set simparity-wire-aws-v1.
3. Cause 1 — step setup#2 issues POST /app/{appId}/environment/{environmentName}/components with a valid componentToCreate payload. The emulator answers 200 and the response payload's `$.id` fails the corpus's shaped-id assertion: detail "$.id: value_mismatch (expected '<shaped-not-asserted>', got '<a version-4 UUID minted by the store>')". The step reports verdict mismatch with expected status 200 and actual status 200, the sole diverging key being `$.id`; cluster key service=amplifyuibuilder|CreateComponent|status=200->200|keys=$.id, 4 steps affected (also amplifyuibuilder-component-list-membership#setup#2 and #setup#3, amplifyuibuilder-component-update-then-export#setup#2).
4. Cause 2 — step task#3 of the same fixture issues POST /app/{appId}/environment/{environmentName}/codegen-jobs with a valid codegenJobToCreate payload. The emulator answers 200 and the payload's `$.id` fails the same shaped-id assertion: detail "$.id: value_mismatch (expected '<shaped-not-asserted>', got '<a version-4 UUID minted by the store>')"; cluster key service=amplifyuibuilder|StartCodegenJob|status=200->200|keys=$.id, 1 step affected.
5. Re-replay BOTH steps after a fix: the shared minter means one edit may close both, but each cause must be confirmed on its own step.
