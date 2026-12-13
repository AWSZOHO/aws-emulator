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
Issue-Commit: f26fff8e150750042f9b7ce305c2c2a5b63cd839

# CreateForm returns a generated form id the recorded wire does not match

> _Note: this issue was identified against the code base at commit `f26fff8e150750042f9b7ce305c2c2a5b63cd839`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateForm

## Description
This issue carries ONE cause.

Cause 1 of 1: CreateForm answers 200 with a form body whose `$.id` is not an acceptable instance of the identifier shape the recorded create response carries.

AWS: recorded behavior only. Smithy (model services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json): CreateForm is POST /app/{appId}/environment/{environmentName}/forms, http code 200 (defaulted), output member `entity` @httpPayload -> Form, so the response body IS the Form and the asserted `$.id` is `Form$id`. `Form$id` is @required targeting `Uuid`, and shape `Uuid` is a bare `{"type": "string"}` with NO @length, NO @pattern and no format trait, so the model states no id format at all and the recording is the only source of the requirement. The corpus records the create response's `id` as a shaped value (`<shaped-not-asserted>`) and asserts the served value against that shape rather than against one run's literal; everything else about the recorded response — the 200 status and every other Form member — is matched by the emulator.

Emulator: answers 200 with the form payload, and the replay reports `$.id: value_mismatch (expected '<shaped-not-asserted>', got 'f2cf495e-5ceb-4861-b38d-086830dd28ad')`. That value is a canonical lower-case version-4 UUID (8-4-4-4-12 hex, RFC 4122 variant/version nibbles set) drawn from the service's one shared id minter. The quoted UUID is THIS run's value and is not itself the requirement; it is shown only to identify the value space the emulator draws from. No other member of the body and not the status diverge on this step. Hypothesis: the identifier the recorded wire carries for a newly created form is not drawn the way the emulator draws one, so the minted value is not an instance of the recorded identifier shape; neither the model nor the recording states the generator, so only the divergence itself is asserted.

Why: the id a create hands back is the only handle a client has on the new form. Every subsequent addressing of it — GetForm, UpdateForm, DeleteForm and the @httpLabel `id` in their URIs, plus the form ARN the tagging surface parses — is built from that value, and ExportForms/ListForms project it. A client that stores the create's id, or that correlates it against ids recorded from the real service, is handed an identifier from a different value space than AWS issues, so recorded-against-AWS request sequences do not replay.

Fix: the form create handler's id minting and the Form payload serializer that reports it — specifically the shared minter the create calls, not the handler's own body assembly. This is the same shared generator behind the open issue "Generated resource ids in CreateComponent and StartCodegenJob responses diverge from the recorded wire" (20261212T101707Z-amplifyuibuilder-generated-resource-ids-in-createcomponent-and-startcodegenjob-responses.md), which covers CreateComponent and StartCodegenJob and does NOT carry this cluster's replay key (CreateForm); the replay reports this cluster with an empty `owned_by` and an empty `stub_path`, so no open issue owns it and no unimplemented operation blocks it. A fix to the minter may close all three, but this cause must be re-replayed on its own fixture to confirm it.

Traces: amplifyuibuilder-form-create-list-export#task#2 (cluster of 1). Code: services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs lines 1388-1393 (`mint_form_id`), 1665-1680 (`mint_unused_id`) and 1682 onward (`next_uuid`), whose own doc states the id is "a version 4 UUID whose 122 free bits are the leading bits of a SHA-256 digest over this store's seed, a counter and the clock" — confirming one generator behind every `Uuid` this service mints.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true, bootstrap_signal false, 138 steps total, 109 passed, 16 mismatched, 13 blocked, score 79.0%, 10 divergence clusters.

The cluster filed here:
- operation CreateForm, service amplifyuibuilder, fixture amplifyuibuilder-form-create-list-export, step task#2
- divergence_key: service=amplifyuibuilder|CreateForm|status=200->200|keys=$.id
- verdict mismatch; expected_status 200, actual_status 200 (the status MATCHES)
- detail: "$.id: value_mismatch (expected '<shaped-not-asserted>', got 'f2cf495e-5ceb-4861-b38d-086830dd28ad')"
- affected_count 1; stub_path empty; owned_by empty (no open issue carries this replay key)

Expected vs actual: expected a form `id` that is an instance of the shape the recorded CreateForm 200 carries; actual a store-minted canonical version-4 UUID. The status, the error-free outcome and every other member of the payload agree with the recording, so the divergence is confined to the identifier's value space.

Model evidence (smithy_query, model_path services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json):
- CreateForm: POST /app/{appId}/environment/{environmentName}/forms, input { appId @httpLabel @required, environmentName @httpLabel @required, clientToken @httpQuery(clientToken) @idempotencyToken, formToCreate @httpPayload @required -> CreateFormData }, output { entity @httpPayload -> Form }, errors InternalServerException(500), InvalidParameterException(400), ResourceConflictException(409), ServiceQuotaExceededException(402), @idempotent.
- shape Form: member `id` @required -> Uuid, doc "The unique ID of the form."
- shape Uuid: { "type": "string" } — no length, no pattern, no format trait.

Code evidence: services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs — `mint_form_id` (l.1388-1393) delegates to `mint_unused_id` (l.1665-1680), which draws every candidate from `next_uuid` (l.1682 onward); `mint_unused_id`'s doc states it is "the one place the minting rule lives: every resource of this service that is addressed by (appId, environmentName, id) mints its id the same way".

## Steps to Reproduce
1. Build the emulator from this checkout and boot it (replay reports /__admin/health 200 and the data listener accepting).
2. Replay fixture amplifyuibuilder-form-create-list-export from trace set simparity-wire-aws-v1.
3. Step task#2 issues POST /app/{appId}/environment/{environmentName}/forms with a valid formToCreate payload.
4. The emulator answers 200 and the response payload's `$.id` fails the corpus's shaped-id assertion: detail "$.id: value_mismatch (expected '<shaped-not-asserted>', got '<a version-4 UUID minted by the store>')".
5. The step reports verdict `mismatch` with expected status 200 and actual status 200, the sole diverging key being `$.id`; cluster key service=amplifyuibuilder|CreateForm|status=200->200|keys=$.id, 1 step affected.
