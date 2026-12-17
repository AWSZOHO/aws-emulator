Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: bc483ce7861669408562360f07004edd83f75a05

# A SecretTargetAttachment stack over a secret without a password key never settles: the check is killed at its 60s budget

> _Note: this issue was identified against the code base at commit `bc483ce7861669408562360f07004edd83f75a05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a stack whose AWS::SecretsManager::SecretTargetAttachment points at a secret with no password key never reaches a terminal status.
AWS: the attachment's create is refused and the stack settles (CREATE_FAILED on the attachment, ROLLBACK_COMPLETE on the stack) promptly.
Emulator: recorded behavior only — the check never observes a terminal status; its process outlived the 60s budget and was killed.
Why: a client waiting on the stack hangs and never learns the secret is missing the password key.
Fix: the AWS::SecretsManager::SecretTargetAttachment provisioner's validation and the stack settling/rollback path for it.
Traces: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected
Note: the only evidence is a budget timeout, so the exact refusal AWS returns is not observable from this run; the requirement asserted here is that the stack settles.

## Evidence
Expected (AWS): the stack settles with the attachment refused for the missing password key.
Actual (emulator): `Error: the check timed out: its process outlived its 60s budget and was killed` — no terminal stack status was reached.

## Steps to Reproduce
CreateStack with an AWS::SecretsManager::SecretTargetAttachment whose secret's JSON has no password key, targeting an RDS instance, then poll DescribeStacks -> expect a terminal status rather than an indefinite in-progress stack.
