Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__cloudwatch.deployment-watched-by-a-breaching-alarm-is-withheld-from-its-environment appconfig__cloudwatch.composite-alarm-monitor-needs-unscoped-describe-alarms appconfig__cloudwatch.composite-alarm-rule-decides-deployment-rollback appconfig__cloudwatch.deleted-monitor-alarm-deployment-rejected appconfig__cloudwatch.canary-10-percent-20-minutes-first-exponential-step-then-insufficient-data-rollback appconfig__cloudwatch.linear-20-percent-every-6-minutes-first-step-then-alarm-rollback appconfig__cloudwatch.alarm-with-actions-disabled-does-not-roll-back-deployment
Issue-Key: appconfig__cloudwatch.deployment-watched-by-a-breaching-alarm-is-withheld-from-its-environment|_wait_deployment#31|AssertionError|raise AssertionError(f"deployment {number} still {dep['State']!r} at the deadline")
Issue-Key: appconfig__cloudwatch.composite-alarm-monitor-needs-unscoped-describe-alarms|_deploy#34|Timeout|time.sleep(pause)
Issue-Key: appconfig__cloudwatch.composite-alarm-rule-decides-deployment-rollback|_deploy_all#30|Timeout|time.sleep(pause)
Issue-Key: appconfig__cloudwatch.deleted-monitor-alarm-deployment-rejected|_run_deployments#31|Timeout|time.sleep(pause)
Issue-Key: appconfig__cloudwatch.canary-10-percent-20-minutes-first-exponential-step-then-insufficient-data-rollback|run#33|AssertionError|assert elapsed >= _STEP_S - 60, (
Issue-Key: appconfig__cloudwatch.linear-20-percent-every-6-minutes-first-step-then-alarm-rollback|run#32|AssertionError|assert elapsed >= _STEP_S - 60, (
Issue-Key: appconfig__cloudwatch.alarm-with-actions-disabled-does-not-roll-back-deployment|run#31|AssertionError|assert ("ROLLBACK_COMPLETED", "CLOUDWATCH_ALARM") in _events(rolled), (
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.appconfigdata#AppConfigData com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# appconfig__cloudwatch: a monitored deployment never settles, rollout steps ignore the strategy's growth interval, and ROLLBACK_COMPLETED is attributed to APPCONFIG instead of the alarm (3 causes)

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDeployment, GetDeployment

## Description
Three net-new root causes under `### appconfig__cloudwatch` (3/10 passing).

Cause 1 of 3: a deployment into an environment with CloudWatch alarm Monitors never reaches a terminal state.
AWS: recorded behavior only — a monitored deployment progresses through its growth steps, bakes, and ends COMPLETE (or ROLLED_BACK when the alarm is in ALARM); the recordings then grade what the data plane serves, whether a deleted monitor alarm refuses the deployment, and how a composite alarm's rule decides the rollback.
Emulator: the deployment stalls. One check observes it still 'BAKING' at the deadline; three more are killed at the harness's 60 s budget while polling GetDeployment for a terminal state, so nothing after the poll is graded.
Why: every client that waits for a monitored deployment to finish hangs — a deployment pipeline that polls GetDeployment never returns, and no monitored rollout can be exercised end to end.
Fix: the deployment state machine's bake/monitor stage — a monitored deployment must leave BAKING for COMPLETE (or ROLLED_BACK) rather than parking there.
Traces: appconfig__cloudwatch.deployment-watched-by-a-breaching-alarm-is-withheld-from-its-environment, appconfig__cloudwatch.composite-alarm-monitor-needs-unscoped-describe-alarms, appconfig__cloudwatch.composite-alarm-rule-decides-deployment-rollback, appconfig__cloudwatch.deleted-monitor-alarm-deployment-rejected.

Cause 2 of 3: rollout steps are not paced by the deployment strategy's growth interval.
AWS: recorded behavior only — a strategy's DeploymentDurationInMinutes and GrowthType/GrowthFactor set the interval between growth steps, so the FIRST step of a 20-minute EXPONENTIAL 10% canary appears about 240 s after the start, and the first step of a 6-minute-per-step LINEAR 20% rollout about 360 s after it. (The model bounds DeploymentDurationInMinutes to 0..1440 minutes and GrowthFactor to 1..100.)
Emulator: the first step is observed 10 s after the start in both strategies — the rollout advances on an internal flat tick rather than on the declared interval.
Why: a client that uses the growth interval as its observation window (to sample metrics per step, or to cancel before the next step) has no window at all; the declared duration is ignored.
Fix: the deployment rollout scheduler — derive each growth step's instant from DeploymentDurationInMinutes/GrowthType/GrowthFactor. The open issue 20261202T014924Z-appconfig-getdeployment-serves-deployment-state-as-complete-instead.md and the resolved pacing issues in this service's history describe different symptoms and carry neither of these check ids.
Traces: appconfig__cloudwatch.canary-10-percent-20-minutes-first-exponential-step-then-insufficient-data-rollback, appconfig__cloudwatch.linear-20-percent-every-6-minutes-first-step-then-alarm-rollback.

Cause 3 of 3: the ROLLBACK_COMPLETED deployment event is attributed to APPCONFIG rather than to the alarm that caused it.
AWS: recorded behavior only — when a CloudWatch alarm rolls a deployment back, BOTH the ROLLBACK_STARTED and the ROLLBACK_COMPLETED entries of Deployment$EventLog carry TriggeredBy 'CLOUDWATCH_ALARM'.
Emulator: the event log reads [('DEPLOYMENT_STARTED','USER'), ('ROLLBACK_STARTED','CLOUDWATCH_ALARM'), ('ROLLBACK_COMPLETED','APPCONFIG')] — the completion is mis-attributed.
Why: a client auditing why a rollout was withdrawn (and distinguishing an alarm-driven rollback from a service-initiated one) reads the wrong cause for the terminal event.
Fix: the EventLog construction in the rollback path of the deployment state machine.
Traces: appconfig__cloudwatch.alarm-with-actions-disabled-does-not-roll-back-deployment.

## Evidence
Cause 1:
  "AssertionError: deployment 1 still 'BAKING' at the deadline"
  "Error: Check timed out after 60.0s" for composite-alarm-monitor-needs-unscoped-describe-alarms, composite-alarm-rule-decides-deployment-rollback and deleted-monitor-alarm-deployment-rejected, each of which polls GetDeployment for a terminal state before any graded assertion.

Cause 2:
  "AssertionError: the first 10% step came 10s after the start, before one 240s interval"
  "AssertionError: the first 20% step came 10s after the start, before the six-minute interval"

Cause 3:
  "AssertionError: the armed rollback must be triggered by the alarm; event log [('DEPLOYMENT_STARTED', 'USER'), ('ROLLBACK_STARTED', 'CLOUDWATCH_ALARM'), ('ROLLBACK_COMPLETED', 'APPCONFIG')]" — expected ('ROLLBACK_COMPLETED', 'CLOUDWATCH_ALARM') in the log.

Smithy (services/service-com-amazonaws-appconfig-amazonappconfig): StartDeployment/GetDeployment output Deployment carries EventLog (DeploymentEvents), PercentageComplete (Percentage, @range 1..100), DeploymentDurationInMinutes and FinalBakeTimeInMinutes (@range 0..1440), GrowthType and GrowthFactor (@range 1..100), State (DeploymentState).

## Steps to Reproduce
Cause 1: create an environment with a Monitors entry naming a CloudWatch alarm (plain or composite) and a monitor role, StartDeployment, then poll GetDeployment — the deployment parks in BAKING and never reaches COMPLETE/ROLLED_BACK.
Cause 2: CreateDeploymentStrategy with DeploymentDurationInMinutes=20, GrowthType=EXPONENTIAL, GrowthFactor=10 (and separately LINEAR 20% over 30 minutes), StartDeployment and time the first PercentageComplete change — it occurs ~10 s in, not after the strategy's growth interval.
Cause 3: monitor a deployment with an alarm, drive the alarm into ALARM so the rollback fires, then read Deployment$EventLog — ROLLBACK_COMPLETED carries TriggeredBy 'APPCONFIG'.
