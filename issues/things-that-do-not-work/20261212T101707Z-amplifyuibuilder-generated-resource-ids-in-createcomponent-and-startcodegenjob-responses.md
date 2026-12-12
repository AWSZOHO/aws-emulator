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
Issue-Commit: 99b65e94ad8b38e621a01dbf6c630db673c86240

# Generated resource ids in CreateComponent and StartCodegenJob responses diverge from the recorded wire

> _Note: this issue was identified against the code base at commit `99b65e94ad8b38e621a01dbf6c630db673c86240`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComponent

## Description
This bundle carries TWO causes that share one fault: the identifier the emulator mints for a newly created resource is reported by the corpus as diverging from the identifier the recorded create response carries, on the two create paths that are not already owned by an open issue. Both must be closed before this issue is submitted.

Shared root cause. Both operations return their resource as the HTTP payload (Smithy: CreateComponent output member `entity` @httpPayload -> Component; StartCodegenJob output member `entity` @httpPayload -> CodegenJob), so the asserted `$.id` is the resource's own identifier at the top level of the body. Smithy constrains that member only as `Component$id`/`CodegenJob$id` @required targeting `Uuid`, and `Uuid` is a bare `string` with NO @length and NO @pattern (smithy_query query=shape shape=Component,CodegenJob,Uuid), so the model states no format requirement and this is recorded behavior only: the corpus asserts the create response's `id` against the shape the recorded service returned, and the value the emulator serves fails that assertion while the status (200) and every other member of the body match. The emulator mints both ids from one place, so one fix covers both: every resource of this service draws its id from `mint_unused_id` -> `next_uuid`, which composes a per-store OS seed, a counter and the wall clock, hashes with sha2 and renders a version-4 UUID. Hypothesis: the identifier the recorded wire carries for these two resources is not drawn the way the emulator draws one, so the minted value is not an acceptable instance of the recorded identifier shape; neither the model nor the recording states the generator, so only the divergence itself is asserted here.

Cause 1 of 2 - CreateComponent returns an `id` the corpus does not accept.
AWS: recorded behavior only - a CreateComponent 200 carries the created component's `id` at the top of the payload; the corpus records that value as shaped and asserts the served value against that shape rather than against one run's literal. Model: Component$id @required -> Uuid (unconstrained string).
Emulator: answers 200 with the component body, and `$.id` is reported as `value_mismatch (expected '<shaped-not-asserted>', got 'd9768973-f331-4252-b67b-2a5919a60c59')` - a version-4 UUID produced by the shared id minter. No other member of the response diverges, and the status matches.
Why: a client that stores the id handed back by a create, or that correlates it with an id recorded against the real service, is handed an identifier from a different value space than the one AWS issues; the same create path feeds every subsequent addressing of the component (GetComponent, UpdateComponent, DeleteComponent and the ARN the tagging surface parses), so the identifier space the whole resource is addressed by is the one that diverges.
Fix: the component create handler's id minting and the Component payload serializer that reports it - the shared minter the create calls, not the handler's own body assembly.
Traces: amplifyuibuilder-codegen-job-start-and-read#setup#2 (cluster of 4: also amplifyuibuilder-component-list-membership#setup#2, amplifyuibuilder-component-list-membership#setup#3, amplifyuibuilder-component-update-then-export#setup#2). Code: services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs lines 1195-1200 (`mint_component_id`), 1567-1595 (`mint_unused_id`) and 1596-1617 (`next_uuid`).

Cause 2 of 2 - StartCodegenJob returns an `id` the corpus does not accept.
AWS: recorded behavior only - a StartCodegenJob 200 carries the started job's `id` at the top of the payload, recorded as a shaped value and asserted as a shape. Model: CodegenJob$id @required -> Uuid (unconstrained string); the same id is the @httpLabel `id` GetCodegenJob is addressed by (uri /app/{appId}/environment/{environmentName}/codegen-jobs/{id}).
Emulator: answers 200 with the job body, and `$.id` is reported as `value_mismatch (expected '<shaped-not-asserted>', got 'c9c98cab-de5d-43d3-8161-63d7db9da302')` - again a version-4 UUID from the same shared minter. Status and the rest of the body match.
Why: the job id is the only handle a client has on an asynchronous codegen job; it is what GetCodegenJob and the job's ARN are built from, so a client replaying or comparing recorded job handles cannot match them.
Fix: the codegen-job start handler's id minting and the CodegenJob payload serializer that reports it - the same shared minter as cause 1, so both causes close together.
Traces: amplifyuibuilder-codegen-job-start-and-read#task#3 (cluster of 1). Code: services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs lines 1296-1301 (`mint_codegen_job_id`) and the same `mint_unused_id`/`next_uuid` pair as cause 1.

Neither cause is covered by an open issue. The nearest open issue, "Form and component projections omit the createdAt and modifiedAt the recorded wire returns" (20261209T132111Z-amplifyuibuilder-form-and-component-projections-omit-the-createdat-and.md), claims the key amplifyuibuilder|CreateForm|2xx->2xx|$.id but explicitly excludes the `id` divergence from its causes and says nothing about CreateComponent or StartCodegenJob; "GetCodegenJob settles every codegen job to failed..." covers the job's terminal status, asset and dependencies, not the id the start returns.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true, bootstrap_signal false, 138 steps, 101 passed, 24 mismatched, score 73.2%. Verdict `mismatch` on both clusters below, with the HTTP status matching in both (expected 200, actual 200) and only the `$.id` member diverging. Both clusters carry an empty `owned_by` and an empty `stub_path`, i.e. no open issue carries their replay key and no unimplemented operation blocks them.

- CreateComponent, fixture amplifyuibuilder-codegen-job-start-and-read, step setup#2, cluster key `service=amplifyuibuilder|CreateComponent|status=200->200|keys=$.id`, 4 steps affected:
  "$.id: value_mismatch (expected '<shaped-not-asserted>', got 'd9768973-f331-4252-b67b-2a5919a60c59')"
  affected: amplifyuibuilder-codegen-job-start-and-read#setup#2, amplifyuibuilder-component-list-membership#setup#2, amplifyuibuilder-component-list-membership#setup#3, amplifyuibuilder-component-update-then-export#setup#2.

- StartCodegenJob, fixture amplifyuibuilder-codegen-job-start-and-read, step task#3, cluster key `service=amplifyuibuilder|StartCodegenJob|status=200->200|keys=$.id`, 1 step affected:
  "$.id: value_mismatch (expected '<shaped-not-asserted>', got 'c9c98cab-de5d-43d3-8161-63d7db9da302')"

The quoted UUIDs are this run's values and are NOT the requirement; they are shown only to identify the value space the emulator draws from (canonical lower-case version-4 UUID, 8-4-4-4-12 hex). What is asserted is that the served identifier be an instance of the shape the recorded create response carries.

Model evidence (smithy_query, model_path services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json):
- CreateComponent: POST /app/{appId}/environment/{environmentName}/components, output { entity: Component @httpPayload }, so the body IS the Component and `$.id` is Component$id.
- StartCodegenJob: POST /app/{appId}/environment/{environmentName}/codegen-jobs, output { entity: CodegenJob @httpPayload }, so `$.id` is CodegenJob$id.
- shape Uuid: { "type": "string" } - no length, no pattern, no format trait; the model therefore states no id format and the recording is the only source.

Code evidence: services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs - `mint_component_id` (l.1195-1200) and `mint_codegen_job_id` (l.1296-1301) both delegate to `mint_unused_id` (l.1567-1595), which draws every candidate from `next_uuid` (l.1596-1617); that function's own doc states the id is "laid out as a version 4 UUID" with "the two nibbles RFC 4122 reserves" set, confirming one generator behind both causes.

## Steps to Reproduce
1. Build the emulator from this checkout and boot it.
2. Replay fixture amplifyuibuilder-codegen-job-start-and-read from trace set simparity-wire-aws-v1.
3. Step setup#2 issues POST /app/{appId}/environment/{environmentName}/components with a valid componentToCreate. The emulator answers 200 and the payload's `$.id` fails the corpus's shaped-id assertion (cause 1). The same step occurs in amplifyuibuilder-component-list-membership (setup#2 and setup#3) and amplifyuibuilder-component-update-then-export (setup#2), all with the same result.
4. Step task#3 of the same fixture issues POST /app/{appId}/environment/{environmentName}/codegen-jobs with a valid codegenJobToCreate. The emulator answers 200 and the payload's `$.id` fails the same assertion (cause 2).
5. Both steps report verdict `mismatch` with expected status 200 and actual status 200, the sole diverging key being `$.id`.
