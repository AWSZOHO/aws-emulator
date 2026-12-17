Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-form-create-list-export
Issue-Step: task#2
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-form-create-list-export
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|CreateForm|2xx->2xx|$.id
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: 26dfc47c660c0ca90cebecf7f3dc0074b9264bc6

# CreateForm mints a form id outside the recorded identifier shape

> _Note: this issue was identified against the code base at commit `26dfc47c660c0ca90cebecf7f3dc0074b9264bc6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateForm

## Description
This issue carries ONE cause.

Cause 1 of 1: CreateForm answers 200 with a Form payload whose `$.id` is not an acceptable instance of the identifier shape the recorded create response carries. Fixture amplifyuibuilder-form-create-list-export, step task#2 (cluster of 1).
  AWS: recorded behavior only. Smithy (services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json): CreateForm is POST /app/{appId}/environment/{environmentName}/forms, http code 200 (codeDefaulted), input { appId @httpLabel @required, environmentName @httpLabel @required, clientToken @httpQuery(clientToken) @idempotencyToken, formToCreate @httpPayload @required -> CreateFormData }, output { entity @httpPayload -> Form }, so the response body IS the Form and the asserted `$.id` is `Form$id`. `Form$id` is @required targeting `Uuid` (doc: "The unique ID of the form."), and shape `Uuid` is a bare {"type": "string"} with NO @length, NO @pattern and no format trait, so the model states no id format at all and the recording is the only source of the requirement. The corpus records the create response's `id` as a shaped value (`<shaped-not-asserted>`) and asserts the served value against that shape rather than against one run's literal. The status (200) and every other Form member agree with the recording.
  Emulator: answers 200 with the form payload, and the replay reports `$.id: value_mismatch (expected '<shaped-not-asserted>', got '7ab6a6db-6d85-4b4f-9809-96abf959a978')`. That literal is THIS run's value and is NOT the requirement; it is quoted only to identify the value space the emulator draws from — a canonical lower-case RFC 4122 version-4 UUID (8-4-4-4-12 hex with the version and variant nibbles set) minted by the service's one shared id minter. No other key, and not the status, diverges on this step. Hypothesis: the identifier the recorded wire carries for a newly created form is not drawn the way the emulator draws one, so the minted value is not an instance of the recorded identifier shape; neither the model nor the recording states the generator, so only the divergence itself is asserted.
  Why: the id a create hands back is the only handle a client has on the new form. GetForm, UpdateForm and DeleteForm all address it through the @httpLabel `id` in their URIs, ListForms and ExportForms project it, and the form ARN the tagging surface parses is built from it. A client that stores the create's id, or that correlates it against ids recorded from the real service, is handed an identifier from a different value space than AWS issues, so request sequences recorded against AWS do not replay.
  Fix: the form create handler's id minting and the Form payload serializer that reports it — specifically the shared minter the create calls, not the handler's own body assembly.

Related open issues that do NOT cover this cause: "Minted ids for CreateComponent and StartCodegenJob fall outside the recorded identifier shape" (20261216T152951Z-amplifyuibuilder-minted-ids-for-createcomponent-and-startcodegenjob-fall-outside.md) carries the SAME fault for CreateComponent and StartCodegenJob but does not carry the CreateForm replay key, and the replay reports this cluster with an empty `owned_by` and an empty `stub_path`, so no open issue carries it. "CreateForm body-rejection document words the admitted enum values differently from the recorded refusal" (20261213T022536Z-...) is about the 400 refusal document, not the minted id. A resolved issue that once named a generated form id does not cover it either.

Traces: amplifyuibuilder-form-create-list-export#task#2 (CreateForm, cluster of 1). Code: services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs lines 1716-1731 (`mint_unused_id`, whose doc states it is "the one place the minting rule lives: every resource of this service that is addressed by (appId, environmentName, id) mints its id the same way") and 1749-1767 (`next_uuid`, whose doc states the id is "a version 4 UUID whose 122 free bits are the leading bits of a SHA-256 digest over this store's seed, a counter and the clock" and that it is "[s]hared by every `Uuid` this service mints"); the layout is rendered by ::service_common::uuid_from_random_bytes. The per-kind form-id minter delegates to those.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true ("/__admin/health answered 200 and the :46485 data listener accepts"), bootstrap_signal false, 16 fixtures replayed, 138 steps total, 130 passed, 8 mismatched, 0 blocked, 0 errored, score 94.2%, 5 divergence clusters.

Cause 1 cluster (representative):
- operation CreateForm, service amplifyuibuilder, fixture amplifyuibuilder-form-create-list-export, step task#2
- divergence_key: service=amplifyuibuilder|CreateForm|status=200->200|keys=$.id
- verdict mismatch; expected_status 200, actual_status 200 (the status MATCHES)
- detail: "$.id: value_mismatch (expected '<shaped-not-asserted>', got '7ab6a6db-6d85-4b4f-9809-96abf959a978')"
- affected_count 1
- stub_path empty; owned_by empty (no open issue carries this replay key)

Expected vs actual: expected an `id` that is an instance of the shape the recorded 200 create response carries; actual a store-minted canonical version-4 UUID. The status, the error-free outcome and every other member of the payload agree with the recording, so the divergence is confined to the identifier's value space. The quoted UUID is a per-run value and is not itself a requirement.

Model evidence (smithy_query, model_path services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json):
- CreateForm: POST /app/{appId}/environment/{environmentName}/forms, code 200 (codeDefaulted), output { entity @httpPayload -> Form }, errors InternalServerException(500), InvalidParameterException(400), ResourceConflictException(409), ServiceQuotaExceededException(402), @idempotent.
- shape Form: member `id` @required -> Uuid, doc "The unique ID of the form."
- shape Uuid: { "type": "string" } — no length, no pattern, no format trait, so the model constrains nothing about the id's spelling and the recording is the only source of the requirement.

Code evidence: services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs — `mint_unused_id` (l.1716-1731) draws every candidate from `next_uuid` (l.1749-1767), the one generator behind every `Uuid` this service mints.

## Steps to Reproduce
1. Build the emulator from this checkout and boot it (the replay reports /__admin/health 200 and the data listener accepting).
2. Replay fixture amplifyuibuilder-form-create-list-export from trace set simparity-wire-aws-v1.
3. Step task#2 issues POST /app/{appId}/environment/{environmentName}/forms with a valid formToCreate payload. The emulator answers 200 and the response payload's `$.id` fails the corpus's shaped-id assertion: detail "$.id: value_mismatch (expected '<shaped-not-asserted>', got '<a version-4 UUID minted by the store>')". The step reports verdict mismatch with expected status 200 and actual status 200, the sole diverging key being `$.id`; cluster key service=amplifyuibuilder|CreateForm|status=200->200|keys=$.id, 1 step affected.
4. Re-replay amplifyuibuilder-form-create-list-export#task#2 after a fix to confirm the served form id is an instance of the recorded identifier shape.
