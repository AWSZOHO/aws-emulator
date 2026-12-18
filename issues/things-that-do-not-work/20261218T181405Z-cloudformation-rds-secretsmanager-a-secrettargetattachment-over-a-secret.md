Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 7d4df423a1d9583c90b56f6658fd098638406a82

# cloudformation__rds__secretsmanager: a SecretTargetAttachment over a secret with no password key never fails the stack, so neither the handler refusal nor the rollback ever settles

> _Note: this issue was identified against the code base at commit `7d4df423a1d9583c90b56f6658fd098638406a82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a stack whose AWS::SecretsManager::SecretTargetAttachment points at a secret that carries no password key never reaches a terminal stack status, so the refusal and the rollback it should drive are never observable.

AWS: an AWS::SecretsManager::SecretTargetAttachment whose TargetType is an RDS instance and whose SecretId names a secret whose SecretString has no password key is refused by the resource handler: the resource goes CREATE_FAILED with a ResourceStatusReason of the form 'Resource handler returned message: "<message>" (RequestToken: <uuid>, HandlerErrorCode: <code>)', the stack rolls back and settles in ROLLBACK_COMPLETE. Model: the AWS::SecretsManager::SecretTargetAttachment resource provider stamps the secret with the target's connection details and therefore requires the password key; recorded behavior only for the exact handler message, which the check parses out of ResourceStatusReason rather than hard-coding. The requirement verified here is that EVERY stack status is terminal within a bounded time (CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / DELETE_COMPLETE ...), and that the failing resource reports its handler message and HandlerErrorCode.

Emulator: nothing terminal is ever reached. The check is killed at its 60 s budget with no verdict — the stack's DescribeStacks status never leaves an _IN_PROGRESS state, so the attachment neither succeeds nor fails, and the rollback the refusal should drive never begins. This also means the check's own 1200 s per-stack delete budget is never entered.

Why: a client that deploys this template and polls DescribeStacks (or uses the CFN waiters, or `aws cloudformation deploy`) hangs forever instead of being told its secret lacks a password key. A CI pipeline that gates on stack convergence never gets a signal at all, and the stack cannot be cleaned up because it is permanently mid-operation.

Fix: the AWS::SecretsManager::SecretTargetAttachment resource provider and the CloudFormation stack engine's resource-failure/rollback path — the attachment must validate the target secret's password key, surface a handler failure as CREATE_FAILED with the 'Resource handler returned message: ... (RequestToken: ..., HandlerErrorCode: ...)' reason, and let the stack settle in ROLLBACK_COMPLETE.

Similar open issues exist but none carries this check's replay key and the suite does not mark it owned: 20261113T072129Z-cloudformation-rds-secretsmanager-aws-secretsmanager-secrettargetattachment-is-inert.md (the attachment resource being inert), 20261217T123328Z-cloudformation-rds-secretsmanager-a-secrettargetattachment-stack-over-a-secret-without-a.md, 20261217T171635Z-cloudformation-rds-secretsmanager-an-aws-secretsmanager-secrettargetattachment-to-a-secret-with.md and 20261218T091652Z-cloudformation-rds-secretsmanager-a-secrettargetattachment-to-a-secret.md all describe the same non-settling deploy. Closing this one requires the stack to settle and report the handler refusal.

Traces: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected.

## Evidence
Check: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected
Result: "the check timed out: its process outlived its 60s budget and was killed" — no assertion was ever reached.

Expected (AWS): CreateStack on a template with an RDS DB instance plus an AWS::SecretsManager::SecretTargetAttachment whose SecretId names a secret with no password key →
  - the attachment resource reaches CREATE_FAILED with ResourceStatusReason matching
      ^Resource handler returned message: "(?P<message>.*)" \(RequestToken: [0-9a-f-]+, HandlerErrorCode: (?P<code>[A-Za-z]+)\)$
  - the stack reaches the terminal status ROLLBACK_COMPLETE, and DeleteStack then reaches DELETE_COMPLETE.

Actual (emulator): DescribeStacks never reports any status in the check's terminal set
  {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED, DELETE_COMPLETE, DELETE_FAILED, UPDATE_COMPLETE, UPDATE_ROLLBACK_COMPLETE, UPDATE_FAILED, UPDATE_ROLLBACK_FAILED, IMPORT_COMPLETE, IMPORT_ROLLBACK_COMPLETE, IMPORT_ROLLBACK_FAILED};
the 2 s DescribeStacks poll loop runs until the process is killed, so no refusal, no rollback and no stack event for the attachment is ever produced.

## Steps to Reproduce
1. CreateSecret with a SecretString that deliberately omits the 'password' key (e.g. only {"username": "..."}).
2. CreateStack with a template containing an RDS DB instance and an AWS::SecretsManager::SecretTargetAttachment with TargetType AWS::RDS::DBInstance, TargetId the instance and SecretId that secret.
3. Poll DescribeStacks(StackName=<StackId>) every 2 s: the status never reaches any terminal value, so the handler refusal and the rollback never appear in DescribeStackEvents.
4. Re-replay cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected to confirm.
