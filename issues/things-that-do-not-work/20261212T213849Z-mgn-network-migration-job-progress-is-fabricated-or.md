Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-network-migration-code-generation-on-mapped-execution
Issue-Step: task#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-network-migration-code-generation-on-mapped-execution
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListNetworkMigrationMappings|2xx->2xx|$.items[*].progress.steps[*]
Issue-Key: mgn|ListNetworkMigrationMappings|2xx->2xx|$.items[*].progress.totalStepCount
Issue-Key: mgn|ListNetworkMigrationCodeGenerations|2xx->2xx|$.items[*].progress
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 806cc9e45513c5c144e047fd4f300cdc0675b5cb

# mgn network-migration job progress is fabricated or omitted

> _Note: this issue was identified against the code base at commit `806cc9e45513c5c144e047fd4f300cdc0675b5cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListNetworkMigrationMappings

## Description
The per-job `progress` projection the mgn network-migration list operations serve does not follow the job's own pipeline: a mapping job is given a generic multi-step list that is not its own, and a code-generation job is given no progress at all. This is ONE bundle of 2 causes; BOTH must be closed before this issue is submitted.

Cause 1 of 2 - ListNetworkMigrationMappings serves the wrong step list and step count for a mapping job.
AWS: recorded behavior only. The on-disk Smithy model's `NetworkMigrationMappingJobDetails` (the member shape of `NetworkMigrationMappingsList`, the `items` of ListNetworkMigrationMappings -> @http POST /network-migration/ListNetworkMigrationMappings code 200) models jobID, networkMigrationExecutionID, networkMigrationDefinitionID, createdAt, endedAt, status (NetworkMigrationJobStatus: PENDING/STARTED/SUCCEEDED/FAILED) and statusDetails, and NO `progress` member - so the wire requirement here comes from the recording, which both sides do emit. The recording shows a mapping job's `progress` as: `totalStepCount` equal to the number of entries in `steps`; `steps` being the MAPPING pipeline's own fixed, ordered step names, each with its own status; and the segment counters (totalSegmentCount, runningSegmentCount, succeededSegmentCount, failedSegmentCount) populated only on the segment-based steps and null on the others.
Emulator: 200 on both sides, but it reports `totalStepCount` 5 against a recorded 2, substitutes a different pipeline's steps at and after index 1 (serving 'Translating', then extra entries 'Linking Segments' and 'Validating', where the mapping job's second and last step is 'Saving'), and fills segment counters with 0 on steps where the recording has them null.
Why: a client polling a mapping job's progress sees a step count and step names that belong to another job type, so a progress bar or step-by-step UI driven off `steps[i].name` / `totalStepCount` renders phases the job never runs and never reaches its final step; a client distinguishing 'no segments' (null) from 'zero segments' (0) also reads the wrong answer.
Fix: the ListNetworkMigrationMappings projection must build `progress` from the mapping job's own step pipeline in state (step names, order and per-step segment counters, with totalStepCount derived from the list it emits), rather than from one shared hard-coded step list.
Traces: mgn-network-migration-code-generation-on-mapped-execution#task#11.

Cause 2 of 2 - ListNetworkMigrationCodeGenerations omits `progress` entirely.
AWS: recorded behavior only. The on-disk model's `NetworkMigrationCodeGenerationJobDetails` (member shape of `NetworkMigrationCodeGenerationsList`, the `items` of ListNetworkMigrationCodeGenerations -> @http POST /network-migration/ListNetworkMigrationCodeGenerations code 200) models jobID, execution/definition ids, createdAt, endedAt, status, statusDetails and codeGenerationOutputFormatStatusDetailsMap, and NO `progress` member; the recording shows each code-generation job item carrying `progress` with `totalStepCount` matching its `steps` list and the code-generation pipeline's own fixed, ordered steps (for a CDK_L1 generation: Preparing, Loading Segments, Splitting Segments, Generating CDK L1, Synthesizing CDK L1, Saving CDK L1), each with a status, segment counters present on the segment-based steps and null elsewhere.
Emulator: 200, but `$.items[0].progress` is absent from the listed job.
Why: a client that polls code-generation progress gets no progress structure at all, so it cannot report which generation phase a job is in and a deserializer expecting the member sees it unset for every job.
Fix: the ListNetworkMigrationCodeGenerations projection must emit the job's `progress` from its code-generation step pipeline in state, the same component as cause 1.
Traces: mgn-network-migration-code-generation-on-mapped-execution#task#13.

The step names and counts above are the pipelines' fixed values, not per-run data; job ids, execution ids and timestamps in the recording ARE per-run and are not requirements.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout. Both clusters are reported with no owning issue and no blocking stub.

Cause 1 - mgn-network-migration-code-generation-on-mapped-execution#task#11, ListNetworkMigrationMappings, expected 200 / got 200:
  $.items[0].progress.totalStepCount: value_mismatch (expected 2, got 5)
  $.items[0].progress.steps[1]: extra (expected {'name': 'Saving', 'status': 'SUCCEEDED', 'totalSegmentCount': None, 'runningSegmentCount': None, 'succeededSegmentCount': None, 'failedSegmentCount': None}, got {'name': 'Translating', 'status': 'SUCCEEDED', 'totalSegmentCount': 0, 'runningSegmentCount': 0, 'succeededSegmentCount': 0, 'failedSegmentCount': 0})
  $.items[0].progress.steps[2]: extra (expected None, got {'name': 'Linking Segments', 'status': 'SUCCEEDED'})
  $.items[0].progress.steps[3]: extra (expected None, got {'name': 'Validating', 'status': 'SUCCEEDED'})
  divergence_key: service=mgn|ListNetworkMigrationMappings|status=200->200|keys=$.items[0].progress.steps[1],$.items[0].progress.steps[2],$.items[0].progress.steps[3],$.items[0].progress.totalStepCount

Cause 2 - mgn-network-migration-code-generation-on-mapped-execution#task#13, ListNetworkMigrationCodeGenerations, expected 200 / got 200:
  $.items[0].progress: missing (expected {'totalStepCount': 6, 'steps': [Preparing, Loading Segments, Splitting Segments, Generating CDK L1, Synthesizing CDK L1, Saving CDK L1 - each status SUCCEEDED, segment counters 0 on 'Loading Segments', 'Generating CDK L1' and 'Synthesizing CDK L1' and null on the rest]}, got None)
  divergence_key: service=mgn|ListNetworkMigrationCodeGenerations|status=200->200|keys=$.items[0].progress

## Steps to Reproduce
1. git clone the repo and build the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus against it.
3. Representative step: fixture mgn-network-migration-code-generation-on-mapped-execution, step task#11 - create a network-migration definition, start a mapping job on an execution, then POST /network-migration/ListNetworkMigrationMappings: the listed job's progress reports totalStepCount 5 with a generic step list (Translating / Linking Segments / Validating) instead of the mapping pipeline's 2 steps ending in 'Saving'.
4. Same fixture, step task#13 - POST /network-migration/StartNetworkMigrationCodeGeneration for that execution, then POST /network-migration/ListNetworkMigrationCodeGenerations: the listed job has no `progress` member at all.
5. Re-replay both fixture#step pairs listed in Traces / trace_ids to confirm both causes are closed.
