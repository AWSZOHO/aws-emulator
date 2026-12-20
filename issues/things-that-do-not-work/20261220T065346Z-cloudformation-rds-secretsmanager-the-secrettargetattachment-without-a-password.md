Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 7784c47a258ecd7a6f758ec3f3a4c4d55f0dc842

# cloudformation__rds__secretsmanager: the SecretTargetAttachment-without-a-password-key scenario never reaches a verdict — the stack's create does not progress and the check is killed at its budget

> _Note: this issue was identified against the code base at commit `7784c47a258ecd7a6f758ec3f3a4c4d55f0dc842`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CloudFormation stack combining two Secrets Manager secrets, an RDS DB instance, a WaitCondition gate and two AWS::SecretsManager::SecretTargetAttachment resources never progresses far enough for a client to observe any of the scenario, so the check reaches no verdict at all.

AWS: recorded behavior only — the suite records this stack settling. CreateStack is accepted; the DB instance reaches DBInstanceStatus "available" with the template's engine, class, subnet group, master username and PubliclyAccessible=false; the attachment to the complete secret lands first and merges the instance's connection fields into it (username, password, engine, host, port, dbInstanceIdentifier); the WaitCondition gate then holds the stack so the control can be read, and SignalResource releases it. The second attachment, pointed at a secret carrying only a username and no password key, then fails: the resource records CREATE_FAILED, the user-only secret gains no connection fields and keeps a single AWSCURRENT version, the stack settles ROLLBACK_COMPLETE, and the resource's failure reason is a resource-handler message with HandlerErrorCode InvalidRequest. The rollback leaves neither the instance (DescribeDBInstances -> DBInstanceNotFound, message "DBInstance <id> not found." with the identifier taken from the request) nor either secret (DescribeSecret -> ResourceNotFoundException, message "Secrets Manager can't find the specified secret."). The decisive event order is ConnAttachment CREATE_COMPLETE, Gate CREATE_COMPLETE, UserOnlyAttachment CREATE_FAILED, Db DELETE_COMPLETE, UserOnlySecret DELETE_COMPLETE.
Emulator: nothing of that is observable. The replay reports "Error: the check timed out: its process outlived its 60s budget and was killed" — the stack never reached the point the check's first poll waits for (the control attachment landing and the Gate resource appearing, or the stack leaving CREATE_IN_PROGRESS), so no status, no event and no refusal was ever served. Hypothesis: one step of the create does not advance — the DB instance never reaches available, or the WaitCondition gate / the second attachment never settles — so the stack stays CREATE_IN_PROGRESS indefinitely.
Why: a client gets a stack that hangs instead of either deploying or refusing. The whole negative behavior this scenario exists to prove — that an attachment to a secret with no password key fails with HandlerErrorCode InvalidRequest, leaves the secret untouched, and rolls the stack back without leaking the instance or the secrets — is unreachable, and so is the positive control that the attachment merges connection fields into a complete secret.
Fix: the stack-create progression for this resource mix in the CloudFormation service — the AWS::SecretsManager::SecretTargetAttachment provisioner (both the merge path and the missing-password-key refusal it must surface as CREATE_FAILED with HandlerErrorCode InvalidRequest), the AWS::RDS::DBInstance provisioner's progression to available, and the WaitCondition gate's settling.
Traces: check cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected.

## Evidence
Check cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected:
  Expected: the stack create advances to the gate (the control attachment CREATE_COMPLETE, the Gate resource present), the DB instance reads available, the complete secret carries {username, password, engine, host, port, dbInstanceIdentifier}, the user-only secret stays {username}; after SignalResource the second attachment records CREATE_FAILED with HandlerErrorCode InvalidRequest, the stack settles ROLLBACK_COMPLETE, DescribeDBInstances answers DBInstanceNotFound "DBInstance <id> not found." and DescribeSecret answers ResourceNotFoundException "Secrets Manager can't find the specified secret." for both secrets.
  Actual: Error: the check timed out: its process outlived its 60s budget and was killed — no terminal stack status was ever observed, so none of the above could be asserted.

## Steps to Reproduce
1. CreateDBSubnetGroup over the account's subnets.
2. CreateStack with a template that declares: a Secrets Manager secret with a generated password (the complete secret), a second secret whose SecretString holds only {"username": ...} (the user-only secret), an AWS::RDS::DBInstance (mysql, db.t3.micro, that subnet group, PubliclyAccessible false) credentialed from the complete secret, an AWS::SecretsManager::SecretTargetAttachment binding the complete secret to the instance, a WaitCondition gate that depends on it, and a second SecretTargetAttachment binding the user-only secret to the same instance.
3. Poll DescribeStacks / DescribeStackResource for the Gate resource.
   - AWS: the control attachment and the Gate reach CREATE_COMPLETE well inside the check's budget, SignalResource releases the gate, the second attachment reports CREATE_FAILED and the stack settles ROLLBACK_COMPLETE.
   - Emulator: the stack does not progress; the check is killed at its 60 s budget with no terminal status.
