Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__scheduler.schedule-on-project-arn-starts-build-with-input-overrides codebuild__scheduler.schedule-on-never-created-project-arn-dead-letters-not-found codebuild__scheduler.schedule-role-scoped-to-other-project-start-build-denied
Issue-Key: codebuild__scheduler.schedule-on-project-arn-starts-build-with-input-overrides|_await_build#16|AssertionError|raise AssertionError(f"no finished build of the project within {cap_s}s; ids={ids!r}")
Issue-Key: codebuild__scheduler.schedule-on-never-created-project-arn-dead-letters-not-found|run#18|AssertionError|raise AssertionError(f"build marks {marks!r}, not-found dead letters {dead!r} by the deadline")
Issue-Key: codebuild__scheduler.schedule-role-scoped-to-other-project-start-build-denied|run#20|AssertionError|raise AssertionError(f"build marks {marks!r}, denied dead letters {dead!r} by the deadline")
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.scheduler#AWSChronosService
Issue-Commit: ebf7eb769b29483587fbc5c881961ef8144e24b9

# codebuild__scheduler: an EventBridge Scheduler schedule whose universal target is codebuild:StartBuild starts no build, and a failing invocation produces no dead-letter message

> _Note: this issue was identified against the code base at commit `ebf7eb769b29483587fbc5c881961ef8144e24b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
2 causes.

Cause 1 of 2: a schedule whose universal target is arn:aws:scheduler:::aws-sdk:codebuild:startBuild never starts a build.
AWS: recorded behavior — when the schedule fires, Scheduler calls CodeBuild StartBuild with the target's Input as the request body, so the named project gains a build whose overrides (for example environmentVariablesOverride) come from that Input, and the build runs to completion.
Emulator: no build of the project ever appears — ListBuildsForProject stays empty for the whole window ("no finished build of the project within 600s; ids=[]"), so neither the invocation nor the forwarded overrides are observable.
Why: every scheduled-build pattern (nightly builds, cron-driven CI) is inert, and a client has no signal that the target was never called.
Fix: the Scheduler invocation path for universal (aws-sdk) targets — dispatch the StartBuild call with the target Input when a schedule fires.
Traces: codebuild__scheduler.schedule-on-project-arn-starts-build-with-input-overrides.

Cause 2 of 2: an invocation that cannot succeed produces no dead-letter message.
AWS: recorded behavior — when the target call fails because the project ARN names a project that was never created (ResourceNotFoundException) or because the schedule's role is scoped to another project (AccessDeniedException), Scheduler retries and then delivers the failed invocation to the schedule's DeadLetterConfig queue, where the message carries the failure; no build is started in either case.
Emulator: both the build marks and the dead-letter queue are empty at the deadline ("build marks [], not-found dead letters []" / "build marks [], denied dead letters []"), so a permanently failing schedule is silent — indistinguishable from one that never fired and from one that succeeded.
Why: the documented way to detect a broken schedule (its DLQ) yields nothing, so misconfigured targets and roles go unnoticed.
Fix: the Scheduler invocation path's failure handling — classify the target call's error and publish the failed invocation to the configured dead-letter queue.
Traces: codebuild__scheduler.schedule-on-never-created-project-arn-dead-letters-not-found, codebuild__scheduler.schedule-role-scoped-to-other-project-start-build-denied.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), service codebuild__scheduler, 0/3 passed:
- schedule-on-project-arn-starts-build-with-input-overrides: "AssertionError: no finished build of the project within 600s; ids=[]".
- schedule-on-never-created-project-arn-dead-letters-not-found: "AssertionError: build marks [], not-found dead letters [] by the deadline".
- schedule-role-scoped-to-other-project-start-build-denied: "AssertionError: build marks [], denied dead letters [] by the deadline".
A related open issue, 20261217T010516Z-iam-kms-scheduler-eventbridge-scheduler-never-calls-kms-for-a-customer.md, reports Scheduler not calling a downstream service for customer-key schedules; it carries none of these replay keys.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create a CodeBuild project and a Scheduler schedule with Target {Arn: 'arn:aws:scheduler:::aws-sdk:codebuild:startBuild', RoleArn: <role>, Input: '{"projectName":"<p>","environmentVariablesOverride":[...]}'} on a rate/at expression, and wait for the window — ListBuildsForProject stays empty.
3. Repeat with a project ARN that names a project that was never created, and with a role scoped to another project, each with a DeadLetterConfig SQS queue — ReceiveMessage returns nothing.
4. Re-replay the three check ids in trace_ids.
