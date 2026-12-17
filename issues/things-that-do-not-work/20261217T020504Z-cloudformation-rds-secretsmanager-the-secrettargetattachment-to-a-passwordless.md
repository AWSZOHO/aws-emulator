Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: ac99f90b8f7e21ade2b771a3e552926632cf4b6c

# cloudformation__rds__secretsmanager: the SecretTargetAttachment-to-a-passwordless-secret rollback never settles, so the refusal reaches no verdict (1 cause)

> _Note: this issue was identified against the code base at commit `ac99f90b8f7e21ade2b771a3e552926632cf4b6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the stack whose AWS::SecretsManager::SecretTargetAttachment points at a secret with no password key never reaches a terminal CloudFormation state, so the refusal and rollback the check grades never happen.
AWS: recorded behavior only (CloudFormation resource behavior is not in the RDS Smithy model). Against AWS the stack settles in a terminal state from the set the check waits on — CREATE_FAILED / ROLLBACK_COMPLETE for the attachment that cannot be made — and DescribeStackEvents records the failing resource with the reason.
Emulator: the check is killed at its 60 s budget with no assertion having fired. The stack never leaves its non-terminal state, so neither the refusal nor the rollback can be graded.
Why: a client that deploys this stack waits indefinitely on a stack status that never becomes terminal; it can neither proceed nor learn why the attachment failed. Open issue 20261113T072129Z-cloudformation-rds-secretsmanager-aws-secretsmanager-secrettargetattachment-is-inert records SecretTargetAttachment being inert from two sibling checks, but it does not carry this check's replay key, so this is reported as its own work item.
Fix: the AWS::SecretsManager::SecretTargetAttachment resource handler and the stack state machine behind it — a resource whose target secret carries no password key must fail the resource and drive the stack to a terminal rollback state rather than remaining in progress.
Traces: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected.

## Evidence
cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected — Error: the check timed out: its process outlived its 60s budget and was killed.

The check's own terminal-state set is {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED, DELETE_COMPLETE, DELETE_FAILED, UPDATE_COMPLETE, UPDATE_ROLLBACK_COMPLETE, UPDATE_FAILED, UPDATE_ROLLBACK_FAILED, IMPORT_COMPLETE, IMPORT_ROLLBACK_COMPLETE, IMPORT_ROLLBACK_FAILED}; none was ever reached.

## Steps to Reproduce
1. Create a Secrets Manager secret whose JSON value has no 'password' key.
2. CreateStack with a template declaring an AWS::RDS::DBInstance and an AWS::SecretsManager::SecretTargetAttachment binding that secret to the instance.
3. Poll DescribeStacks for a terminal StackStatus — the stack never reaches one, so the expected CREATE_FAILED / ROLLBACK_COMPLETE and its failure reason are never observable.
