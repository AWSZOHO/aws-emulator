Issue-Source: trace-sweep-divergence
Issue-Trace: codepipeline-gpn-traj-creation-run-failed-at-source-read-path
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codepipeline-gpn-traj-creation-run-failed-at-source-read-path list-action-executions-latest-execution-id-pattern list-deploy-action-execution-targets-pipeline-name-pattern list-pipeline-executions-succeeded-in-stage-name-length manual-stage-rollback-to-earlier-run pipeline-untag-removes-only-named-keys put-action-revision-action-name-length put-action-revision-starts-run-on-new-object-version stop-execution-abandons-pending-approval
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline|GetPipelineState|2xx->2xx|$.stageStates[*].actionStates[*].entityUrl
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 3311207f587dc973db5bbc40b104a15bb5e8a8fc

# codepipeline GetPipelineState actionState entityUrl points at a host the emulator does not serve

> _Note: this issue was identified against the code base at commit `3311207f587dc973db5bbc40b104a15bb5e8a8fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPipelineState

## Description
GetPipelineState projects every reported action's deep link (`stageStates[].actionStates[].entityUrl`) by resolving the action type's `entityUrlTemplate` with its `{Console}` point hard-bound to the PUBLIC AWS management console host, instead of the console/endpoint host the environment serving the response actually announces. The handler states this choice explicitly: `services/service-com-amazonaws-codepipeline-codepipeline-20150709/src/ops/get_pipeline_state.rs:214-218` comments that "its console point resolves to a console and never to this service's own endpoint", and passes only the request Region into `crate::state::stage_states(...)` (same file, 220-234). The result is that a 200 GetPipelineState response hands a client an absolute URL on a host this deployment does not serve, for every action category the catalog gives a template to. 2 causes.

Cause 1 of 2: GetPipelineState emits off-host entityUrl values for CodeCommit-source and Lambda-invoke actions, and the CodeCommit link additionally fails the recorded link's shape.
- AWS: Smithy: GetPipelineState output `stageStates` -> `StageStateList`/`StageState.actionStates` -> `ActionState.entityUrl`, documented "A URL link for more information about the state of the action, such as a deployment group details page." The model puts no constraint on the member, so this is recorded behavior only: the recording does not assert the link's literal text (it is recorded as `<shaped-not-asserted>`) but does assert its shape, namely that the deep link resolve on the console host the responding environment announces for itself. HTTP status is 200 on both sides; no error code is involved.
- Emulator: for the pipeline's Source stage it serves `entityUrl` = `https://console.aws.amazon.com/codesuite/codecommit/repositories/<repositoryName>/browse/<branchName>?region=<region>` (replay verdict `value_mismatch` against the shaped assertion), and for the Deploy/Invoke stage `https://console.aws.amazon.com/lambda/home?region=<region>#/functions/<functionName>` (replay verdict `host_not_own`). The repository name, branch, function name and region are values taken from the pipeline declaration and the request; the fixed part that diverges is the `https://console.aws.amazon.com` authority, which is a host this emulator neither serves nor is reached on.
- Why: a client that follows `entityUrl` to inspect an action it just read the state of leaves the emulated environment entirely and lands on the real AWS console, where the named repository, function and pipeline do not exist. Tooling that asserts the deep link is reachable, or that scrapes/derives the environment's console base from it, is driven off the emulator; in an offline or network-isolated environment the link simply does not resolve.
- Fix: the action-state projection that resolves the catalog's URL templates — `crate::state::stage_states` (called from `src/ops/get_pipeline_state.rs`), specifically the substitution of the template's `{Console}` point, which must resolve against the host the environment announces rather than a compiled-in public console authority.
- Traces: fixture `codepipeline-gpn-traj-creation-run-failed-at-source-read-path`, step `task#10` (members `$.stageStates[0].actionStates[0].entityUrl` and `$.stageStates[1].actionStates[0].entityUrl`).

Cause 2 of 2: the same off-host resolution for S3-source actions, reproduced across nine recorded setup steps in nine fixtures.
- AWS: Smithy: same member, `ActionState.entityUrl` on GetPipelineState's output; recorded behavior only for the value. For an `S3`/`Source` action the recording carries `https://console.aws.amazon.com/s3/home?region=<region>#` — the fixed text is the console deep-link form `/s3/home?region=...#` and the only variable part is the Region taken from the request. Status 200 on both sides.
- Emulator: serves a character-identical string, so the text itself is not what diverges here: the replay verdict is `host_not_own`, i.e. the emulator announced an authority other than the one it is reached on. The emulator resolves the S3 action type's `{Console}` point to the public console authority instead of its own, so the link it publishes names a host it does not serve.
- Why: identical consequence to Cause 1, and it is the common case rather than an edge — every S3-source pipeline's state carries it, which is why one cluster covers nine recorded steps across nine different fixtures. A client cannot distinguish an emulator-served deep link from a real one and will dereference it against real AWS.
- Fix: same component as Cause 1 — the `{Console}` resolution inside the action-state projection; fixing it once should close both causes, but each must be re-replayed because they exercise different action categories (S3 source vs CodeCommit source / Lambda invoke).
- Traces: fixture `list-action-executions-latest-execution-id-pattern`, step `setup#7`, plus the cluster's other members `list-deploy-action-execution-targets-pipeline-name-pattern#setup#7`, `list-pipeline-executions-succeeded-in-stage-name-length#setup#7`, `manual-stage-rollback-to-earlier-run#setup#8`, `manual-stage-rollback-to-earlier-run#setup#14`, `pipeline-untag-removes-only-named-keys#setup#8`, `put-action-revision-action-name-length#setup#7`, `put-action-revision-starts-run-on-new-object-version#setup#8`, `stop-execution-abandons-pending-approval#setup#8`.

No open issue owns either cause: the replay report leaves `owned_by` empty for both clusters, and no open codepipeline issue mentions `entityUrl` or GetPipelineState. The nearest neighbours are `20261215T110052Z-codepipeline-listactiontypes-catalog-reopens-built-in-entries-served.md` and `20261219T212954Z-codepipeline-listruletypes-built-in-rule-type-catalog-diverges.md`, which concern how the ACTION/RULE TYPE CATALOG serves its templates from ListActionTypes/ListRuleTypes (including that it pre-resolves `{Console}`/`{Region}` there) — they do not cover GetPipelineState's projection of a running action's state, which is a different operation, a different output shape and a different code path.

## Evidence
Cause 1 — fixture codepipeline-gpn-traj-creation-run-failed-at-source-read-path, step task#10, GetPipelineState, expected status 200, actual status 200:
  $.stageStates[0].actionStates[0].entityUrl: value_mismatch — expected '<shaped-not-asserted>' (link must resolve on the responding environment's own console host), got 'https://console.aws.amazon.com/codesuite/codecommit/repositories/sim2real-probe-gpn-rd-repo-f6908f1a/browse/main?region=us-west-2'
  $.stageStates[1].actionStates[0].entityUrl: host_not_own — expected '<shaped-not-asserted>', got 'https://console.aws.amazon.com/lambda/home?region=us-west-2#/functions/sim2real-probe-gpn-rd-launch-d1ca35af'
(the repo name, branch, function name and region above are this run's values filling the template; the diverging fixed part is the 'https://console.aws.amazon.com' authority)

Cause 2 — fixture list-action-executions-latest-execution-id-pattern, step setup#7, GetPipelineState, expected status 200, actual status 200, 9 affected steps:
  $.stageStates[0].actionStates[0].entityUrl: host_not_own — expected 'https://console.aws.amazon.com/s3/home?region=us-west-2#', got 'https://console.aws.amazon.com/s3/home?region=us-west-2#' (strings equal; the emulator announced an authority it does not serve rather than its own)

Source of the behavior: services/service-com-amazonaws-codepipeline-codepipeline-20150709/src/ops/get_pipeline_state.rs lines 214-234 — the handler passes only the request Region to crate::state::stage_states and documents that the template's console point "resolves to a console and never to this service's own endpoint".

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture 'codepipeline-gpn-traj-creation-run-failed-at-source-read-path' and inspect step 'task#10' (GetPipelineState on a pipeline with a CodeCommit Source stage and a Lambda Invoke stage). Compare $.stageStates[0].actionStates[0].entityUrl and $.stageStates[1].actionStates[0].entityUrl against the recorded response: both are served on the public console authority instead of the environment's own.
4. Cause 2: replay fixture 'list-action-executions-latest-execution-id-pattern' and inspect step 'setup#7' (GetPipelineState on a pipeline with an S3 Source action); the same divergence appears in the eight other affected steps listed in the issue body.
5. Equivalent by hand: CreatePipeline with an S3 (or CodeCommit) source action, then call GetPipelineState on it and read stageStates[].actionStates[].entityUrl — the host is console.aws.amazon.com, not the host the call was made against.
