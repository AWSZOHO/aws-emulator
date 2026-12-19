Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__cloudwatch.composite-alarm-monitor-needs-unscoped-describe-alarms appconfig__cloudwatch.composite-alarm-rule-decides-deployment-rollback appconfig__cloudwatch.deleted-monitor-alarm-deployment-rejected appconfig__cloudwatch.deployment-time-is-a-processing-window-that-completes-under-an-ok-alarm
Issue-Key: appconfig__cloudwatch.composite-alarm-monitor-needs-unscoped-describe-alarms|run#37|AssertionError|assert scoped["State"] == "ROLLED_BACK", (
Issue-Key: appconfig__cloudwatch.composite-alarm-rule-decides-deployment-rollback|run#33|AssertionError|assert _rolled_back_by(either) == (
Issue-Key: appconfig__cloudwatch.deleted-monitor-alarm-deployment-rejected|run#35|AssertionError|assert _last_rollback(gone) == (
Issue-Key: appconfig__cloudwatch.deployment-time-is-a-processing-window-that-completes-under-an-ok-alarm|run#32|AssertionError|assert kinds[-1] == "DEPLOYMENT_COMPLETED" and not any(k.startswith("ROLLBACK") for k in kinds), (
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 3e810eaf742efa623d720ec9437c18f415caef2c

# AppConfig deployment monitoring: 4 net-new causes — monitor-role permissions unevaluated, bare-ARN rollback descriptions, deleted monitor misattributed, completion event not last

> _Note: this issue was identified against the code base at commit `3e810eaf742efa623d720ec9437c18f415caef2c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDeployment

## Description
Four independent defects in how this emulator's AppConfig monitors an environment's CloudWatch `Monitors` while a deployment is in flight, and in what the deployment's `EventLog` then reports. All four are grounded in failing behavioral checks under the `appconfig__cloudwatch` heading; none of them is covered by an open issue (the suite marked no appconfig check ALREADY FILED or OWNED).

Cause 1 of 4 — the monitor role's PERMISSIONS policy is never evaluated, so a role that cannot read the monitored alarm still monitors it and the deployment completes.
AWS: an environment `Monitor` carries `AlarmArn` plus `AlarmRoleArn`, "ARN of an Identity and Access Management (IAM) role for AppConfig to monitor AlarmArn" (Smithy: appconfig `Monitor$AlarmRoleArn`). AppConfig reads the monitored alarm through that role with cloudwatch:DescribeAlarms; a role whose only grant is cloudwatch:DescribeAlarms on the specific alarm ARNs cannot read a COMPOSITE alarm monitor, so AppConfig reports the monitor as missing and rolls the deployment back: `Deployment$State` = `ROLLED_BACK` (Smithy: `DeploymentState` = BAKING|VALIDATING|DEPLOYING|COMPLETE|ROLLING_BACK|ROLLED_BACK|REVERTED) with a `ROLLBACK_COMPLETED` event whose `TriggeredBy` is `APPCONFIG` (Smithy: `TriggeredBy` = USER|APPCONFIG|CLOUDWATCH_ALARM|INTERNAL_ERROR) and whose `Description` is "The following CloudWatch monitors do not exist: [<AlarmArn>]" — fixed text, the one variable part being the monitored alarm ARN from the environment's `Monitors`. Widening the SAME role's grant to Resource "*" is the only change needed for the redeploy to end `COMPLETE`. Recorded behavior shows the same scoped role DOES read a plain metric alarm, so this is specific to what the role is allowed, not to the role existing.
Emulator: the deployment under the ARN-scoped monitor role ends `COMPLETE` ('the composite monitor read through a scoped DescribeAlarms ended COMPLETE, expected ROLLED_BACK'). The monitor engine only asks whether the role's TRUST policy lets `appconfig.amazonaws.com` assume it and never looks at the role's identity policy at all, so every assumable role reads every alarm.
Why: a client that scopes its monitor role too narrowly is told in AWS that its monitors do not exist and that its rollout was rolled back; against the emulator the same rollout reports a successful, monitored deployment. An integration test for a least-privilege monitor role passes here and fails in AWS, and a rollout that AWS refuses to leave unmonitored is reported healthy.
Fix: the monitor-readability decision in the AppConfig service's alarm-monitor state component (`MonitorHealth::read` / `Breach`), which must treat an alarm the monitor role is not permitted to DescribeAlarms as unreadable, exactly as it already treats a role whose trust policy withholds the grant.

Cause 2 of 4 — the rollback event's `Description` is the bare alarm ARN instead of AppConfig's sentence.
AWS: when a monitored alarm is in ALARM, the deployment's `ROLLBACK_COMPLETED` event carries `TriggeredBy` `CLOUDWATCH_ALARM` and `Description` "The following CloudWatch monitors are in alarm: [<AlarmArn>]" — recorded behavior; the fixed text is "The following CloudWatch monitors are in alarm: [" + "]" and the only variable part is the monitored alarm's ARN taken from the environment's `Monitors` (a list of ARNs when more than one monitor breached). The model only says descriptions "include, but are not limited to … the Amazon Web Services account or the Amazon CloudWatch alarm ARN that initiated a rollback" (Smithy: `DeploymentEvent$Description`, @length 0..1024), which the recording resolves: the ARN appears INSIDE that sentence, never as the whole description.
Emulator: `Description` is the alarm ARN alone, e.g. the OR-composite rollback reads ('CLOUDWATCH_ALARM', 'arn:aws:cloudwatch:<region>:<account>:alarm:<alarm-name>') where AWS reads ('CLOUDWATCH_ALARM', 'The following CloudWatch monitors are in alarm: [arn:aws:cloudwatch:<region>:<account>:alarm:<alarm-name>]'). The description builder returns `alarm_arn.clone()` for the alarming case.
Why: operators and tooling read this description to learn WHY a rollout was rolled back and which monitors fired; a bare ARN does not say that the monitors were in alarm, and any consumer matching AWS's sentence (dashboards, runbooks, log parsers, the AppConfig console text) sees nothing it recognises.
Fix: the rollback description produced by the AppConfig alarm-monitor state component, for the alarming breach.

Cause 3 of 4 — a monitor whose alarm no longer exists is attributed to the alarm instead of to AppConfig.
AWS: if the alarm an environment monitor names has been deleted, the alarm said nothing; AppConfig itself ends the deployment. The `ROLLBACK_COMPLETED` event reads `TriggeredBy` `APPCONFIG` with `Description` "The following CloudWatch monitors do not exist: [<AlarmArn>]" (recorded behavior; fixed text with the monitored ARN as its only variable part). Recreating an alarm with the same name restores the same ARN and the redeploy ends `COMPLETE`.
Emulator: the deleted-alarm rollback reads ('CLOUDWATCH_ALARM', 'arn:aws:cloudwatch:<region>:<account>:alarm:<alarm-name>') — the wrong `TriggeredBy` member AND the bare-ARN description of Cause 2. The engine maps its `Unreadable` breach (no alarm with that ARN) onto `CLOUDWATCH_ALARM`.
Why: a client distinguishing "my alarm fired" from "my monitor configuration points at nothing" — the distinction `TriggeredBy` exists to carry — cannot tell the two apart here, so a broken monitor wiring is reported as a genuine alarm breach.
Fix: the breach-to-`TriggeredBy` mapping and description in the AppConfig alarm-monitor state component.

Cause 4 of 4 — the final PERCENTAGE_UPDATED is not ordered before DEPLOYMENT_COMPLETED.
AWS: for a LINEAR strategy with a growth factor of 50% over a deployment duration window and a final bake time of 0, the event log holds DEPLOYMENT_STARTED, two PERCENTAGE_UPDATED steps (50% then 100%) and DEPLOYMENT_COMPLETED, and the log ORDERED BY `DeploymentEvent$OccurredAt` ends with DEPLOYMENT_COMPLETED: the step that reaches every target precedes completion, and `EventLog` is served newest-first ("The most recent events are displayed first", Smithy: `Deployment$EventLog`). Recorded behavior confirms the completion event is the newest one.
Emulator: ordering the served `EventLog` by `OccurredAt` yields ['DEPLOYMENT_STARTED', 'PERCENTAGE_UPDATED', 'DEPLOYMENT_COMPLETED', 'PERCENTAGE_UPDATED'] — the 100% step is stamped at an instant not strictly earlier than the completion instant (the rollout's last step falls due at exactly the rollout end, which with a zero bake time is also the completion instant), and the newest-first log presents the completion event as newer than the 100% step. The deployment itself reports `COMPLETE` with PercentageComplete 100.0, so only the event instants/order diverge.
Why: a client that reconstructs a rollout's timeline by sorting the event log on `OccurredAt` concludes the deployment completed while it was still at 50% and that a growth step happened after completion — exactly the shape that distinguishes a healthy rollout from an anomalous one.
Fix: the deployment clock in the AppConfig deployment state component, which must make the completion instant strictly later than the last rollout step's instant (and keep the completion event newest in the newest-first log).

## Evidence
Failing checks, with the suite's reported detail:

1) appconfig__cloudwatch.composite-alarm-monitor-needs-unscoped-describe-alarms [mismatch]
   AssertionError: the composite monitor read through a scoped DescribeAlarms ended 'COMPLETE', expected ROLLED_BACK
   Expected: State='ROLLED_BACK' and ROLLBACK_COMPLETED = ('APPCONFIG', 'The following CloudWatch monitors do not exist: [<composite alarm ARN>]'), while the twin environment whose role grants DescribeAlarms on '*' ends ('COMPLETE', no rollback) and the same scoped role watching a metric alarm in ALARM ends ('ROLLED_BACK', ('CLOUDWATCH_ALARM', 'The following CloudWatch monitors are in alarm: [<metric alarm ARN>]')). Environments then read {open: ReadyForDeployment, scoped: RolledBack, metric: RolledBack}; after widening the scoped role to '*', the redeploy ends COMPLETE.
   Actual: the scoped-role deployment ended COMPLETE (no rollback at all).

2) appconfig__cloudwatch.composite-alarm-rule-decides-deployment-rollback [mismatch]
   AssertionError: the OR composite rollback reads ('CLOUDWATCH_ALARM', 'arn:aws:cloudwatch:us-west-2:000000000000:alarm:sim2real-xsvc-acrule-any-27137aeac89e')
   Expected: ('CLOUDWATCH_ALARM', 'The following CloudWatch monitors are in alarm: [<composite alarm ARN>]'). The State ROLLED_BACK and the AND-composite control ('COMPLETE', None) were correct; only the Description diverges. (ARN shown is this run's generated alarm — the requirement is the sentence with the request's/state's ARN inside it, not that literal value.)

3) appconfig__cloudwatch.deleted-monitor-alarm-deployment-rejected [mismatch]
   AssertionError: the deleted-alarm rollback reads ('CLOUDWATCH_ALARM', 'arn:aws:cloudwatch:us-west-2:000000000000:alarm:sim2real-xsvc-acdm-gone-de6945124732')
   Expected: ('APPCONFIG', 'The following CloudWatch monitors do not exist: [<deleted alarm ARN>]'). State ROLLED_BACK and the live-alarm twin ('COMPLETE', None) were correct; both the TriggeredBy member and the Description diverge.

4) appconfig__cloudwatch.deployment-time-is-a-processing-window-that-completes-under-an-ok-alarm [mismatch]
   AssertionError: the window must end in DEPLOYMENT_COMPLETED with no rollback: ['DEPLOYMENT_STARTED', 'PERCENTAGE_UPDATED', 'DEPLOYMENT_COMPLETED', 'PERCENTAGE_UPDATED']
   Expected: with the log sorted ascending by OccurredAt, exactly 100/GrowthFactor PERCENTAGE_UPDATED events and DEPLOYMENT_COMPLETED last, with no ROLLBACK_* event. The step count, PercentageComplete 100.0, State COMPLETE and the elapsed window were all correct; only the relative instants/order of the final percentage step and the completion event diverge.

Code the behavior is produced by (citations, not a patch):
- services/service-com-amazonaws-appconfig-amazonappconfig/src/state/alarm_monitors.rs:22-27 (module doc) — readability is decided from the monitor role's TRUST policy only; the role's permissions policy is never consulted (Cause 1).
- services/service-com-amazonaws-appconfig-amazonappconfig/src/state/alarm_monitors.rs:136-143 — `Breach::description()` returns `alarm_arn.clone()` for the alarming and unreadable breaches (Cause 2).
- services/service-com-amazonaws-appconfig-amazonappconfig/src/state/alarm_monitors.rs:118-125 — `Breach::triggered_by()` maps `Unreadable` (no such alarm) to CLOUDWATCH_ALARM (Cause 3).
- services/service-com-amazonaws-appconfig-amazonappconfig/src/state.rs:3060-3078 and 3189-3205 — the last rollout step falls due at started_at + window while completion_due = rollout_end + bake (= the same instant when bake is 0), and the completion event is pushed after it (Cause 4).

## Steps to Reproduce
Cause 1: create two metric alarms (one notBreaching → OK, one breaching → ALARM) and a composite alarm over the OK one; create two IAM roles trusting appconfig.amazonaws.com, one granted cloudwatch:DescribeAlarms on Resource '*' and one granted it only on the three alarm ARNs. Create one application with three environments monitoring (composite, open role), (composite, scoped role) and (metric-in-ALARM, scoped role), a hosted configuration version, and a strategy with DeploymentDurationInMinutes=0, GrowthFactor=100, FinalBakeTimeInMinutes=1, ReplicateTo=NONE. StartDeployment into each and GetDeployment until State is COMPLETE or ROLLED_BACK. AWS: open=COMPLETE, scoped=ROLLED_BACK with ('APPCONFIG','The following CloudWatch monitors do not exist: [<composite ARN>]'), metric=ROLLED_BACK with ('CLOUDWATCH_ALARM','The following CloudWatch monitors are in alarm: [<metric ARN>]'). Emulator: scoped=COMPLETE. Then widen the scoped role to '*' and redeploy: AWS ends COMPLETE.

Cause 2: create an OK metric alarm and an ALARM metric alarm, a composite alarm with rule ALARM("ok") OR ALARM("alarm") (settles ALARM) and another with AND (settles OK); monitor each from its own environment with a role granted DescribeAlarms on '*'; StartDeployment into both. Read the ROLLBACK_COMPLETED event of the OR environment's deployment: its Description is the bare ARN instead of 'The following CloudWatch monitors are in alarm: [<arn>]'.

Cause 3: create two OK metric alarms, monitor one from each of two environments, DeleteAlarms on one, then StartDeployment into both. GetEnvironment still shows the monitor unchanged. Read the rolled-back deployment's ROLLBACK_COMPLETED: TriggeredBy is CLOUDWATCH_ALARM with a bare ARN instead of APPCONFIG with 'The following CloudWatch monitors do not exist: [<arn>]'. Recreate the alarm under the same name and redeploy: AWS ends COMPLETE.

Cause 4: create a strategy with GrowthType=LINEAR, GrowthFactor=50, DeploymentDurationInMinutes>0, FinalBakeTimeInMinutes=0, and an environment monitoring an alarm held OK; StartDeployment and poll GetDeployment until COMPLETE. Sort EventLog by OccurredAt: the emulator yields DEPLOYMENT_STARTED, PERCENTAGE_UPDATED, DEPLOYMENT_COMPLETED, PERCENTAGE_UPDATED instead of ending with DEPLOYMENT_COMPLETED.
