Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sns__ssm.run-command-task-notification-without-its-own-role-rejected
Issue-Key: sns__ssm.run-command-task-notification-without-its-own-role-rejected|run#19|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.ssm#AmazonSSM
Issue-Commit: 8adc569ad4617e2ff6201f7761fbec4bb5466b44

# sns__ssm: REOPENS the NotificationConfig/ServiceRoleArn cross-check — RegisterTaskWithMaintenanceWindow now refuses, but with a non-AWS error code and message

> _Note: this issue was identified against the code base at commit `8adc569ad4617e2ff6201f7761fbec4bb5466b44`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskWithMaintenanceWindow

## Description
REOPENS 20261127T125407Z-sns-ssm-a-run-command-maintenance-window-task.md: its fix left the call refused. Not a new defect class — that issue's fix added the cross-check, so the call is now refused as AWS refuses it, but the refusal it emits is the emulator's own invention rather than AWS's.

Cause 1 of 1: RegisterTaskWithMaintenanceWindow refuses a RUN_COMMAND task whose TaskInvocationParameters.RunCommand carries a NotificationConfig with no ServiceRoleArn of its own under the wrong error code and the wrong message.

AWS: Smithy (com.amazonaws.ssm#AmazonSSM, RegisterTaskWithMaintenanceWindow) models only DoesNotExistException, FeatureNotAvailableException, IdempotentParameterMismatch, InternalServerError and ResourceLimitExceededException — it models NO error for this cross-member rule, so this is recorded behavior only: AWS refuses the request with HTTP 400, error code `ValidationException`, message `ServiceRoleArn of RunCommandInvocationParameter is required if NotificationConfig is specified`. That message is entirely FIXED text — it names the input member (`ServiceRoleArn`) and the shape it belongs to (`RunCommandInvocationParameter`) from the model, and carries no value taken from the request or from emulator state, so there is nothing in it to template per run. The task is not registered and the window still lists zero tasks.

Emulator: answers a refusal, but with error code `InvalidNotificationConfig` and message `ServiceRoleArn is a required parameter to enable notification.` — a different error class (InvalidNotificationConfig is SSM's code for a NotificationArn that is not a usable SNS topic, not for a missing role on a maintenance-window task) and emulator-authored wording. Note the sibling already-filed issue 20261208T153933Z-ssm-sendcommand-s-invalidnotificationconfig-message-for-a-non.md, which reports the same habit of re-wording InvalidNotificationConfig on SendCommand; this one additionally uses that code where AWS uses ValidationException.

Why: a client that branches on the error code — retry/repair on ValidationException for a malformed request versus treat InvalidNotificationConfig as an unusable SNS target — takes the wrong branch and reports the wrong remediation to its operator. Error-message assertions and operator runbooks keyed on AWS's sentence do not match, and the refusal points at the notification target rather than at the missing role that actually caused it.

Fix: the NotificationConfig/ServiceRoleArn cross-check in the RegisterTaskWithMaintenanceWindow handler — it must raise the ValidationException class with AWS's fixed sentence instead of constructing an InvalidNotificationConfig.

Traces: sns__ssm.run-command-task-notification-without-its-own-role-rejected. Note that the check fails on its first assertion, so the rest of that check (the refused task must not appear on the window; an accepted task must keep the window task's own ServiceRoleArn while the command parameters keep the notification role and the NotificationConfig verbatim) is still unverified and must also hold once the refusal is corrected.

## Evidence
Failing check sns__ssm.run-command-task-notification-without-its-own-role-rejected:

  AssertionError: a notification with no notification role answered ('InvalidNotificationConfig', 'ServiceRoleArn is a required parameter to enable notification.')

Asserted (AWS): ('ValidationException', 'ServiceRoleArn of RunCommandInvocationParameter is required if NotificationConfig is specified')
Actual (emulator): ('InvalidNotificationConfig', 'ServiceRoleArn is a required parameter to enable notification.')

The window id, target id, topic ARN and role ARNs in the reproduction are minted per run and are not part of the requirement; the HTTP 400, the code `ValidationException` and the quoted sentence are.

## Steps to Reproduce
1. CreateMaintenanceWindow (any valid Schedule/Duration/Cutoff) and RegisterTargetWithMaintenanceWindow with ResourceType INSTANCE.
2. Create an SNS topic and two IAM roles trusted by ssm.amazonaws.com: a publisher role and an operator role.
3. Call RegisterTaskWithMaintenanceWindow with WindowId=<window>, Targets=[{Key: WindowTargetIds, Values: [<target>]}], TaskArn='AWS-RunShellScript', TaskType='RUN_COMMAND', ServiceRoleArn=<operator role>, Priority=2, MaxConcurrency='1', MaxErrors='0', and TaskInvocationParameters={RunCommand: {Parameters: {commands: ['uptime']}, NotificationConfig: {NotificationArn: <topic>, NotificationEvents: ['Success','Failed'], NotificationType: 'Invocation'}}} — i.e. a NotificationConfig with no ServiceRoleArn inside RunCommand.
4. Observed: 400 InvalidNotificationConfig 'ServiceRoleArn is a required parameter to enable notification.'. Expected: 400 ValidationException 'ServiceRoleArn of RunCommandInvocationParameter is required if NotificationConfig is specified'.
5. Then DescribeMaintenanceWindowTasks(WindowId=<window>) must still list zero tasks.
