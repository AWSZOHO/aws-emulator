Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 84ac47bce046c7a13e4529b856e5c9f518b4fd7e

# cloudformation__rds__secretsmanager: the SecretTargetAttachment stack over a secret with no password key never settles, so the check is killed at its budget

> _Note: this issue was identified against the code base at commit `84ac47bce046c7a13e4529b856e5c9f518b4fd7e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause, grounded in a failing behavioral check this report marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: a stack that attaches an AWS::SecretsManager::SecretTargetAttachment to a secret whose SecretString carries no password key never reaches a terminal stack status, so the check's bounded DescribeStacks poll never ends and the run is killed at its budget.
  AWS: recorded behavior only (the Smithy model does not state settlement timing). The recording the check replays has the stack reach a TERMINAL status from the check's set {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED, DELETE_COMPLETE, DELETE_FAILED, UPDATE_*, IMPORT_*} and report the attachment's refusal in CloudFormation's handler-failure reason form `Resource handler returned message: "<message>" (RequestToken: <uuid>, HandlerErrorCode: <Code>)` — the check compiles exactly that regex to read it. Every CloudFormation create ends in a terminal status; an indefinitely IN_PROGRESS stack is not an AWS outcome.
  Emulator: no terminal status is reached — `the check timed out: its process outlived its 60s budget and was killed`. Other RDS and Secrets Manager deploy checks in the same suite settle inside the same budget, so this is this provisioning path hanging rather than a blanket budget problem.
  Why: a client waiting on the stack (CreateStack plus any waiter) never returns and never learns that the target attachment was refused; a refusal that AWS surfaces as a failed resource with a readable reason becomes an indefinite wait, and the stack is left mid-provision with its DB instance and secret unresolved.
  Fix: the AWS::SecretsManager::SecretTargetAttachment provisioning path and the stack state machine that consumes its outcome — the refusal must be reported as a resource failure that drives the stack to a terminal failed/rolled-back status carrying the handler-failure reason.
  Note: the open issue 20261113T072129Z-cloudformation-rds-secretsmanager-aws-secretsmanager-secrettargetattachment-is-inert.md owns the sibling checks of this service (the attachment being inert); the report marks THIS check neither OWNED nor ALREADY FILED, and the divergence here is that the stack never settles at all.

Traces: behavioral check cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected (its terminal-status set and `_HANDLER_REASON` regex appear at lines 362977-362988 of the replay report).

## Evidence
Behavioral check cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected [mismatch], replayed against the emulator.

Sequence: CreateStack with an RDS DB instance, a Secrets Manager secret whose SecretString lacks a password key, and an AWS::SecretsManager::SecretTargetAttachment binding them, then poll DescribeStacks until the status is terminal.
  Expected (AWS, recorded): the stack reaches a terminal status (a failure/rollback) and the attachment's event reason is of the form `Resource handler returned message: "<message>" (RequestToken: <uuid>, HandlerErrorCode: <Code>)`.
  Actual (emulator): no terminal status within the run; `Error: the check timed out: its process outlived its 60s budget and was killed`.

The secret name, DB instance identifier, stack name, request tokens and timings in the run are per-run values; the requirement is that the stack reaches a terminal status carrying the resource's failure reason.

## Steps to Reproduce
1. CreateStack with a template containing an AWS::RDS::DBInstance, an AWS::SecretsManager::Secret whose SecretString is a JSON document WITHOUT a password key, and an AWS::SecretsManager::SecretTargetAttachment whose SecretId/TargetId reference them (TargetType AWS::RDS::DBInstance).
2. Poll DescribeStacks(StackName=<stack>) for a terminal StackStatus. AWS settles into a failure/rollback terminal status; the emulator never leaves the in-progress state.
3. DescribeStackEvents(StackName=<stack>) — AWS shows the attachment failing with a `Resource handler returned message: "..." (RequestToken: ..., HandlerErrorCode: ...)` reason.
4. Re-replay behavioral check cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected to confirm the fix.
