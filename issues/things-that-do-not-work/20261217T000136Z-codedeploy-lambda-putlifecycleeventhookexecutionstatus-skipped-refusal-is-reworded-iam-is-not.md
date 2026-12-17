Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codedeploy__lambda.hook-reported-skipped-status-rejected-until-succeeded codedeploy__lambda.hook-role-without-report-permission-denied-and-traffic-held codedeploy__lambda.hook-second-report-after-failed-rejected-as-already-completed
Issue-Key: codedeploy__lambda.hook-reported-skipped-status-rejected-until-succeeded|run#33|AssertionError|assert got == ("InvalidLifecycleEventHookExecutionStatusException",
Issue-Key: codedeploy__lambda.hook-role-without-report-permission-denied-and-traffic-held|run#32|AssertionError|assert report.get("answer") == "refused", (
Issue-Related: 20261217T000136Z-codedeploy-missing-auto-scaling-hooks-missing-semantic-refusals.md
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: e6bdf7bc09e99b7ec9f685bb2db162498aca3371

# PutLifecycleEventHookExecutionStatus: Skipped refusal is reworded, IAM is not enforced on the hook's report, and the hook's first report is refused as already completed (3 causes)

> _Note: this issue was identified against the code base at commit `e6bdf7bc09e99b7ec9f685bb2db162498aca3371`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutLifecycleEventHookExecutionStatus

## Description
This bundle has 3 net-new root causes around the Lambda BeforeAllowTraffic hook's status report. All three must be closed before submitting.

Cause 1 of 3 — the refusal of a Skipped report is the emulator's own sentence.
AWS: Smithy PutLifecycleEventHookExecutionStatus.status -> LifecycleEventStatus (Pending, InProgress, Succeeded, Failed, Skipped, Unknown) and binds InvalidLifecycleEventHookExecutionStatusException (errorKind client, httpError 400). A report of 'Skipped' — inside the enum but not a terminal hook result — is refused 400 with the message `Unsupported Container lifecycle event hook execution status Skipped` (fixed text plus the status value from the request), the deployment keeps running and the alias stays on the old version; only a Succeeded report for the same execution lets traffic move.
Emulator: 400 InvalidLifecycleEventHookExecutionStatusException with `The lifecycle event hook execution status Skipped is invalid: it should be Succeeded or Failed`.
Why: the message is part of the contract; hooks and log scrapers matching CodeDeploy's sentence do not match. (Related but a different replay key: the open issue 20261216T220230Z-codedeploy-lambda-sqs-putlifecycleeventhookexecutionstatus-refuses-an-out-of.md, which covers an OUT-OF-enum value.)
Fix: the PutLifecycleEventHookExecutionStatus handler's status validation message.
Traces: codedeploy__lambda.hook-reported-skipped-status-rejected-until-succeeded.

Cause 2 of 3 — a hook whose role lacks codedeploy:PutLifecycleEventHookExecutionStatus is allowed to report.
AWS: recorded behavior (IAM authorization). When the hook function's execution role does not allow codedeploy:PutLifecycleEventHookExecutionStatus on the deployment group, the call is refused 400 AccessDeniedException with IAM's template `User: <assumed-role session arn> is not authorized to perform: codedeploy:PutLifecycleEventHookExecutionStatus on resource: <deploymentgroup arn> because no identity-based policy allows the codedeploy:PutLifecycleEventHookExecutionStatus action. Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<authorization id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization id>` — fixed text with the session ARN, the `arn:<partition>:codedeploy:<region>:<account>:deploymentgroup:<app>/<dg>` resource, the region and the per-request authorization id interpolated; the alias stays on the old version and the deployment does not advance. Granting the action lets the identical report through (200, echoing the execution id) and traffic shifts.
Emulator: the report is ACCEPTED ('accepted') although the role has no such grant.
Why: authorization is not evaluated for this operation, so a client cannot verify the least-privilege policy its hook needs, and an unauthorized caller can complete a traffic shift.
Fix: the PutLifecycleEventHookExecutionStatus handler's authorization check against the deployment group's ARN.
Traces: codedeploy__lambda.hook-role-without-report-permission-denied-and-traffic-held.

Cause 3 of 3 — the hook's FIRST report is refused as already completed, because the emulator finishes the lifecycle events itself.
AWS: Smithy PutLifecycleEventHookExecutionStatus binds LifecycleEventAlreadyCompletedException (client, 400). Recorded behavior: the hook's first report for the issued execution is accepted and echoes lifecycleEventHookExecutionId — a 'Failed' report is accepted, fails the deployment and holds traffic on the old version. Only a SECOND report for that finished execution is refused, 400 LifecycleEventAlreadyCompletedException with the message `The deployment <deploymentId> is already in state FAILED` (fixed text `The deployment ` + the deployment id + ` is already in state ` + the deployment's state), and it changes nothing.
Emulator: the FIRST report is refused 400 LifecycleEventAlreadyCompletedException `The lifecycle events of deployment <deploymentId> have already completed with it` — the deployment's lifecycle events have already been completed without waiting for the hook, and the message is the emulator's own wording rather than the 'is already in state <STATE>' sentence.
Why: the hook gate cannot work at all — traffic shifts without the hook's verdict and the hook's own report errors; a client also cannot distinguish a genuine duplicate report, whose message AWS keys to the deployment's state.
Fix: the lifecycle-event progression for Lambda deployments with Hooks (hold the hook event until it is reported) and the LifecycleEventAlreadyCompletedException message.
Traces: codedeploy__lambda.hook-second-report-after-failed-rejected-as-already-completed.

## Evidence
Replayed the behavioral suite against the booted emulator: service codedeploy__lambda 1/4.

Cause 1: AssertionError: a Skipped report answered ('InvalidLifecycleEventHookExecutionStatusException', 'The lifecycle event hook execution status Skipped is invalid: it should be Succeeded or Failed'); expected the same code with 'Unsupported Container lifecycle event hook execution status Skipped'.

Cause 2: AssertionError: the hook's report under a role without the permission was 'accepted'; expected answer 'refused' with code AccessDeniedException and IAM's not-authorized sentence for codedeploy:PutLifecycleEventHookExecutionStatus on arn:<partition>:codedeploy:<region>:<account>:deploymentgroup:<app>/<dg>.

Cause 3: botocore.errorfactory.LifecycleEventAlreadyCompletedException: An error occurred (LifecycleEventAlreadyCompletedException) when calling the PutLifecycleEventHookExecutionStatus operation: 'The lifecycle events of deployment <id> have already completed with it' — raised on the hook's FIRST ('Failed') report, which AWS accepts with a 200 echoing the execution id.

## Steps to Reproduce
1. Boot the emulator; point codedeploy, lambda, logs and iam SDK clients at it.
2. Set up a Lambda application/deployment group (BLUE_GREEN, WITH_TRAFFIC_CONTROL) whose AppSpec Hooks name a BeforeAllowTraffic function, and start a deployment shifting the alias 1->2.
3. Cause 1: PutLifecycleEventHookExecutionStatus(deploymentId, lifecycleEventHookExecutionId=<issued id>, status='Skipped'). Expect 400 / 'Unsupported Container lifecycle event hook execution status Skipped'; observe the emulator's 'is invalid: it should be Succeeded or Failed' sentence.
4. Cause 2: let the hook (whose role lacks codedeploy:PutLifecycleEventHookExecutionStatus) report Succeeded. Expect 400 AccessDeniedException with IAM's sentence and the alias unmoved; observe the report accepted. Then grant the action and repeat: the identical report must be accepted and echo the execution id.
5. Cause 3: report status='Failed' once with the issued execution id. Expect 200 echoing the id and the deployment to end Failed; observe LifecycleEventAlreadyCompletedException. A SECOND report must then be refused with 'The deployment <id> is already in state FAILED'.
6. Re-replay the checks in trace_ids.
