Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.deep-apigatewayv2-3-stagesem-manual-stage-serves-deployment-snapshot
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.deep-apigatewayv2-3-stagesem-manual-stage-serves-deployment-snapshot|run#43|Timeout|pinned_samples.append(_get(pinned_url))
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 5c8463bb73772a0aec29148ce0bf3934685d04d6

# apigatewayv2: the manual-stage deployment-snapshot check still reaches no verdict — its hold window is three times a first Lambda invocation, which outlasts the 60 s cap

> Re-filed from `20261217T015435Z-apigatewayv2-data-plane-3-net-new-causes-websocket.md` (cause 3
> of 3), whose other two causes are fixed. This report carries this check's replay key alone, so
> the cause stays tracked.

## Operation
execute-api Invoke / CreateDeployment / UpdateIntegration

## Description
The contract the check is about IS served today. What it cannot do is reach a verdict inside the
harness's 60 s cap.

AWS: a stage created with an explicit `DeploymentId` and `AutoDeploy` unset serves the
configuration that deployment froze; an `AutoDeploy` `$default` twin has a new deployment released
to it on an `UpdateIntegration` and converges on the new backend; a later
`CreateDeployment(StageName=<pinned stage>)` mints a new id and moves the pinned stage onto the
new snapshot.

Emulator: that is what it does. The data plane serves each stage the configuration its own
`DeploymentId` names (`services/service-com-amazonaws-apigatewayv2-apigatewayv2/src/state.rs`,
`deployable_configuration`, and `src/service/invoke.rs`, `resolve_answer`), and three suites pin
the whole contract end to end — `tests/all/stage_pinned_deployment_snapshot.rs` and
`tests/all/auto_deploy_republishes.rs` in that crate (two Lambda backends told apart by their own
`Environment`, a hold window over several samples, the `DeploymentId` that must not move), and
`core/router/tests/all/apigatewayv2_pinned_stage_snapshot_on_a_started_emulator.rs` over real
sockets on a started emulator.

What the replay shows after the sibling causes were fixed: the check is no longer stuck at its
readiness gate (the symptom the parent issue described). It now gets past both stages serving
marker A and past the `$default` stage converging on marker B, and the 60 s cap fires inside the
HOLD WINDOW, at `run#43 pinned_samples.append(_get(pinned_url))`.

Why: the check holds the pinned stage for three times the autoDeploy latency it MEASURED, and the
latency it measures on this emulator is dominated by the FIRST invocation of the second backend —
the invocation that starts that function's in-process Python runtime
(`services/service-com-amazonaws-lambda-awsgirapiservice`, whose own suites budget as much as
120 s for a first invocation and document it as "the function runtime starting, which happens
once"). Three times that start is already most of the 60 s cap, so the window closes before the
assertions behind it are reached. Nothing in the apigatewayv2 crate shortens it: the gateway
performs one invocation and relays its answer.

## Evidence
- Replay (after the parent issue's causes 1 and 2 were fixed):
  `Check timed out after 60.0s`, first divergence at
  `run#43 pinned_samples.append(_get(pinned_url))` — the hold window, not the readiness gate the
  parent issue named.
- The contract itself: `stage_pinned_deployment_snapshot.rs` and `auto_deploy_republishes.rs`
  (apigatewayv2 crate) and `apigatewayv2_pinned_stage_snapshot_on_a_started_emulator.rs` (router)
  all pass, including the hold window and the `DeploymentId` that must not move.

## Steps to Reproduce
1. Create two Lambda functions A and B that answer their own `MARKER` environment variable.
2. `CreateApi(ProtocolType='HTTP')`; `CreateIntegration(AWS_PROXY -> A)`; `CreateRoute('GET /snap')`;
   grant `lambda:InvokeFunction` to `apigateway.amazonaws.com` on both.
3. `CreateStage('$default', AutoDeploy=true)`; `CreateDeployment()` -> D1;
   `CreateStage('pinned', DeploymentId=D1)`.
4. Poll both stage URLs until each serves marker A, then `UpdateIntegration(IntegrationUri=B)` and
   measure how long the `$default` stage takes to serve marker B. On this emulator that span is
   the first invocation of B, which starts its runtime.
5. Sample the pinned stage for three times that span: on AWS this completes in a second or two,
   here it outlasts the harness's 60 s cap.

## Fix
Shorten the first invocation of a function — the in-process Python runtime start in the AWS Lambda
crate — or give that crate a way to have a function invocable without paying the start on the
first request. The apigatewayv2 data plane and its stage/deployment state need no change for this
check: they already serve each stage the snapshot its `DeploymentId` names.
