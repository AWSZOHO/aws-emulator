Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: d46682dab242f98eddde7ec051be6f9466c66675

# An AWS::SecretsManager::SecretTargetAttachment to a secret with no password key never fails, so the stack never rolls back and never settles

> _Note: this issue was identified against the code base at commit `d46682dab242f98eddde7ec051be6f9466c66675`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a stack containing an AWS::SecretsManager::SecretTargetAttachment whose target secret holds only a "username" key (no "password") never produces the resource's CREATE_FAILED event and never reaches a terminal stack status.

AWS: a SecretTargetAttachment merges the target's connection fields into the secret, and requires both keys to be present first. Attaching a secret that lacks them is refused and the resource goes CREATE_FAILED with the fixed reason 'The keys "username" and "password" must exist in the secret to attach a target.' and HandlerErrorCode InvalidRequest — the message is fixed text with no request-derived parts. CloudFormation then rolls the stack back to the terminal status ROLLBACK_COMPLETE, the refused secret gains no connection fields (it still reads exactly {"username": ...} and carries a single version staged ["AWSCURRENT"]), and the rollback removes the DB instance and both secrets, after which DescribeDBInstances answers DBInstanceNotFound "DBInstance <id> not found." and DescribeSecret answers ResourceNotFoundException "Secrets Manager can't find the specified secret.". The sibling attachment to a complete secret completes and merges username, password, engine, host, port and dbInstanceIdentifier. (Reference: AWS::SecretsManager::SecretTargetAttachment resource documentation; the per-run secret name, DB identifier, host and port are values from the request and the emulator's state, not part of the requirement.)

Emulator: the check never observes any of that. It polls stack events for the UserOnlyAttachment row's CREATE_FAILED and polls DescribeStacks for a terminal status, and the emulator emits neither: the check is killed with "Error: the check timed out: its process outlived its 60s budget and was killed". Sibling checks in this same service deploy an equivalent RDS instance + secret + attachment stack and answer inside the same budget (they fail on assertions, not on time), so the stack is wedged rather than merely slow. Hypothesis: the attachment handler is inert — it neither validates the target secret's keys nor reports a failure — so no CREATE_FAILED is recorded and the rollback that would settle the stack is never started.

Why: a client deploying a database stack with a SecretTargetAttachment over an incomplete secret is never told the attachment is invalid. Waiters hang instead of returning ROLLBACK_COMPLETE, the operator never sees the 'The keys "username" and "password" must exist in the secret to attach a target.' reason, and the stack is left with no terminal status to delete or retry from, while an application reading the secret finds no connection fields and no error explaining why.

Fix: the AWS::SecretsManager::SecretTargetAttachment resource handler in the CloudFormation provisioner — it must pre-validate that the target secret carries both "username" and "password", fail the resource with that message and HandlerErrorCode InvalidRequest when it does not, and let the stack roll back to ROLLBACK_COMPLETE (removing the instance and both secrets).

Traces: behavioral check cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected. Related but not covering it: the open 20261113T072129Z-cloudformation-rds-secretsmanager-aws-secretsmanager-secrettargetattachment-is-inert.md records the attachment not merging fields and Ref returning a logical name; this check fails on the stack never settling and no refusal ever being emitted, and that issue does not carry its replay key.

## Evidence
Expected (AWS): stack events show ConnAttachment CREATE_COMPLETE, Gate CREATE_COMPLETE, UserOnlyAttachment CREATE_FAILED, Db DELETE_COMPLETE, UserOnlySecret DELETE_COMPLETE in that order; the UserOnlyAttachment reason is 'The keys "username" and "password" must exist in the secret to attach a target.' with HandlerErrorCode InvalidRequest; DescribeStacks ends at ROLLBACK_COMPLETE; the user-only secret still reads {"username": "probe"} with versions [["AWSCURRENT"]]; afterwards DescribeDBInstances raises DBInstanceNotFound ("DBInstance <id> not found.") and DescribeSecret raises ResourceNotFoundException ("Secrets Manager can't find the specified secret.").

Actual (emulator): no UserOnlyAttachment CREATE_FAILED event and no terminal StackStatus are ever returned; the check is killed by its runtime budget — "Error: the check timed out: its process outlived its 60s budget and was killed" — with every assertion unreached.

## Steps to Reproduce
1. Create a stack containing: an RDS DB subnet group and a mysql db.t3.micro AWS::RDS::DBInstance, a full secret (username+generated password), a second secret holding only {"username": "probe"}, an AWS::SecretsManager::SecretTargetAttachment binding the full secret to the instance, a wait-condition Gate, and a second SecretTargetAttachment (UserOnlyAttachment) binding the password-less secret to the same instance.
2. Poll DescribeStackEvents for the UserOnlyAttachment row with ResourceStatus CREATE_FAILED, then DescribeStacks for a terminal StackStatus.
3. Observe the emulator emits no CREATE_FAILED for UserOnlyAttachment and never settles the stack (AWS fails that resource with 'The keys "username" and "password" must exist in the secret to attach a target.' / InvalidRequest and ends at ROLLBACK_COMPLETE).
