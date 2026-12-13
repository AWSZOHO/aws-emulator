Issue-Source: trace-sweep-divergence
Issue-Trace: codepipeline-gpn-traj-creation-run-failed-at-source-read-path
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codepipeline-gpn-traj-creation-run-failed-at-source-read-path
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline|GetPipelineState|2xx->2xx|$.stageStates[*].actionStates[*].entityUrl
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 7b20a58c3f6296f9bcefadf670f304fb553393eb

# codepipeline GetPipelineState serves action entityUrl pointing at the emulator's own listener instead of an AWS console deep link

> _Note: this issue was identified against the code base at commit `7b20a58c3f6296f9bcefadf670f304fb553393eb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPipelineState

## Description
1 cause.

Cause 1 of 1: GetPipelineState resolves each action state's entityUrl against the emulator's local data-listener address rather than the AWS console base, so every action deep link in the pipeline state points at the emulator host instead of at a console URL.

AWS: Smithy (com.amazonaws.codepipeline#CodePipeline_20150709): GetPipelineState output stageStates -> StageState.actionStates -> ActionState, whose member entityUrl targets Url (@length 1..2048) and is documented as "A URL link for more information about the state of the action, such as a deployment group details page". AWS builds that value by resolving the action type's settings.entityUrlTemplate (ActionTypeSettings.entityUrlTemplate, same Url shape) for the action's provider: the {Console} placeholder expands to the AWS management console base for the pipeline's partition, {Region} to the pipeline's region, and {Config:<Name>} placeholders to values from the action's configuration. For an AWS/Source/CodeCommit action the resolved link is therefore a console codesuite/codecommit repository-browse URL on the console host, and for an AWS/Invoke|Deploy/Lambda action a console lambda/home function URL on that same host — i.e. the host component is always the AWS console endpoint, never the CodePipeline API endpoint the client called. The fixture asserts the shape of this member rather than one account's literal URL ('<shaped-not-asserted>'), so the requirement is the form of the URL (console host + the provider's documented path and query, with the repository/branch/function values taken from the action configuration and the region from the pipeline), not any one recorded string.

Emulator: GetPipelineState answers 200 but serves entityUrl with the emulator's own data listener as the authority — e.g. stageStates[0].actionStates[0].entityUrl = 'https://127.0.0.1:44329/codesuite/codecommit/repositories/<repo>/browse/main?region=us-west-2' and stageStates[1].actionStates[0].entityUrl = 'https://127.0.0.1:44329/lambda/home?region=us-west-2#/functions/<function>'. The path and query are the console ones, so only the base is wrong: the template's {Console} placeholder is expanded to the emulator's own announced address instead of a console base. (The host/port themselves are per-environment values and are not the requirement; the defect is that the authority is the emulator endpoint at all rather than a console endpoint.)

Why: a client or console-like UI that reads actionStates[].entityUrl to render a "view this action's resource" link follows it back into the emulator's API listener, which serves no console resource, so the link is dead; tooling that parses the URL to recover the console host or to decide which partition/region the resource lives in derives the caller's API endpoint instead. It also leaks the emulator's internal bind address into a modeled response field.

Fix: the GetPipelineState handler's action-state projection — specifically the entityUrl/revisionUrl template resolution it shares with the action-type catalog, which must expand {Console} to a console base for the pipeline's partition rather than to the server's own announced endpoint. Note the already-open issue 20261210T030139Z-codepipeline-read-paths-omit-modeled-members-and-serve.md covers the inverse defect on ListActionTypes (templates served pre-resolved instead of verbatim) and does not carry a key for GetPipelineState entityUrl, so this cluster is unowned by it; a fix should keep the stored templates verbatim on the catalog path while resolving them to a console base here.

Traces: codepipeline-gpn-traj-creation-run-failed-at-source-read-path#task#10.

## Evidence
Cause 1 — fixture codepipeline-gpn-traj-creation-run-failed-at-source-read-path, step task#10, GetPipelineState, expected status 200, actual status 200, verdict mismatch. Divergent keys: $.stageStates[0].actionStates[0].entityUrl — expected '<shaped-not-asserted>' (a console deep link), got 'https://127.0.0.1:44329/codesuite/codecommit/repositories/sim2real-probe-gpn-rd-repo-6758e693/browse/main?region=us-west-2'; $.stageStates[1].actionStates[0].entityUrl — expected '<shaped-not-asserted>', got 'https://127.0.0.1:44329/lambda/home?region=us-west-2#/functions/sim2real-probe-gpn-rd-launch-63a4d63d'. Fixed part of the expected form: the console authority plus the provider's documented path/query ('/codesuite/codecommit/repositories/{repo}/browse/{branch}?region={region}', '/lambda/home?region={region}#/functions/{function}'). Variable parts: repository name, branch, function name (from the action configuration) and region (from the pipeline). The host 127.0.0.1 and port 44329 and the generated repository/function names above are this run's values and are not themselves requirements — the requirement is that the authority is a console endpoint, not the emulator's API listener.

## Steps to Reproduce
1. Replay fixture codepipeline-gpn-traj-creation-run-failed-at-source-read-path against the emulator up to step task#10 (it creates a V2 pipeline with an AWS/Source/CodeCommit action and an AWS Lambda action, starts a run that fails at source, then reads the state).
2. Call GetPipelineState for that pipeline.
3. Read stageStates[0].actionStates[0].entityUrl and stageStates[1].actionStates[0].entityUrl.
4. Observe both URLs use the emulator's data-listener authority (https://<emulator-host>:<port>/...) rather than an AWS console base; AWS returns the same paths/queries resolved against the console endpoint for the pipeline's partition and region.
