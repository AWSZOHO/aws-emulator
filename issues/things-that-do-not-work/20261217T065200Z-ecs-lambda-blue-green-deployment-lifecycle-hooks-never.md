Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__lambda.canary-deployment-invokes-production-traffic-shift-hook-at-each-step ecs__lambda.lambda-hook-runs-at-each-configured-stage-with-its-hook-details ecs__lambda.lambda-hook-in-progress-holds-deployment-until-function-succeeds ecs__lambda.continue-with-an-unlisted-hook-id-rejected-while-a-lambda-and-pause-hook-hold-a-stage ecs__lambda.pause-hook-at-test-traffic-shift-rejected-while-lambda-hook-runs-there ecs__lambda.update-service-pause-hook-at-production-traffic-shift-rejected
Issue-Key: ecs__lambda.canary-deployment-invokes-production-traffic-shift-hook-at-each-step|_poll#31|Timeout|value = read()
Issue-Key: ecs__lambda.lambda-hook-runs-at-each-configured-stage-with-its-hook-details|_await#31|Timeout|time.sleep(2)
Issue-Key: ecs__lambda.lambda-hook-in-progress-holds-deployment-until-function-succeeds|_wait_for#29|Timeout|time.sleep(pause_s)
Issue-Key: ecs__lambda.continue-with-an-unlisted-hook-id-rejected-while-a-lambda-and-pause-hook-hold-a-stage|_until#26|Timeout|time.sleep(2)
Issue-Key: ecs__lambda.pause-hook-at-test-traffic-shift-rejected-while-lambda-hook-runs-there|_until#27|Timeout|time.sleep(2)
Issue-Key: ecs__lambda.update-service-pause-hook-at-production-traffic-shift-rejected|_refused#30|AssertionError|raise AssertionError(f"the call was accepted: {answer!r}")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# ecs__lambda: blue/green deployment lifecycle hooks never run, and a PAUSE hook at PRODUCTION_TRAFFIC_SHIFT is accepted instead of refused

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
Two net-new causes in ECS BLUE_GREEN deployment lifecycle hooks.

Cause 1 of 2: no lifecycle hook is ever invoked during a blue/green deployment, so every hook-driven scenario stalls.
AWS: recorded behavior only — a service whose deploymentConfiguration.strategy is BLUE_GREEN and whose lifecycleHooks name a LAMBDA target invokes that function once per configured lifecycleStage with the hook details (deployment id, lifecycle stage, hook execution id), holds the deployment while the hook reports IN_PROGRESS, and advances only when the hook reports a terminal status. A canary deployment invokes the PRODUCTION_TRAFFIC_SHIFT hook at each shift step, and `continue` with a hook id that is not listed is refused.
Emulator: none of these checks reached a graded assertion — each ran out its 60 s budget with no hook invocation observed.
Why: a deployment pipeline that gates on lifecycle hooks (bake tests, traffic-shift approvals) never progresses and never records a hook result.
Fix: the ECS deployment controller's lifecycle-hook dispatch and the deployment state machine that waits on hook status.
Traces: ecs__lambda.canary-deployment-invokes-production-traffic-shift-hook-at-each-step; ecs__lambda.lambda-hook-runs-at-each-configured-stage-with-its-hook-details; ecs__lambda.lambda-hook-in-progress-holds-deployment-until-function-succeeds; ecs__lambda.continue-with-an-unlisted-hook-id-rejected-while-a-lambda-and-pause-hook-hold-a-stage; ecs__lambda.pause-hook-at-test-traffic-shift-rejected-while-lambda-hook-runs-there

Cause 2 of 2: UpdateService with a PAUSE lifecycle hook at PRODUCTION_TRAFFIC_SHIFT is accepted.
AWS: recorded behavior only — a PAUSE-targetType hook is not valid at the PRODUCTION_TRAFFIC_SHIFT stage and UpdateService refuses it with an InvalidParameterException (HTTP 400) naming the invalid stage/targetType pair.
Emulator: the call was accepted and answered the service with deploymentConfiguration.lifecycleHooks [{'targetType': 'PAUSE', 'lifecycleStages': ['PRODUCTION_TRAFFIC_SHIFT']}].
Why: an invalid deployment configuration is persisted and reads back as valid.
Fix: UpdateService's deploymentConfiguration.lifecycleHooks validation.
Traces: ecs__lambda.update-service-pause-hook-at-production-traffic-shift-rejected

## Evidence
Cause 1 — five checks end with `Error: Check timed out after 60.0s` with no hook invocation recorded.
Cause 2 — AssertionError: the call was accepted: {'service': {..., 'deploymentConfiguration': {..., 'strategy': 'BLUE_GREEN', 'bakeTimeInMinutes': 0, 'lifecycleHooks': [{'targetType': 'PAUSE', 'lifecycleStages': ['PRODUCTION_TRAFFIC_SHIFT']}]}, ...}}.

## Steps to Reproduce
1. CreateService/UpdateService with strategy BLUE_GREEN and a lifecycleHook of targetType LAMBDA at TEST_TRAFFIC_SHIFT; trigger a deployment and poll the function's invocation record — AWS invokes it once per stage with the hook details and holds the deployment on IN_PROGRESS.
2. UpdateService with a lifecycleHook {targetType: PAUSE, lifecycleStages: [PRODUCTION_TRAFFIC_SHIFT]} — AWS: 400 InvalidParameterException.
