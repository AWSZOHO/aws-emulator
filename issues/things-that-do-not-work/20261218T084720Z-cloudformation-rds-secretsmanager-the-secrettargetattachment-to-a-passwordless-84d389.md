Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: c9c84a88dcda64cea3f76792b84b805753e63b36

# cloudformation__rds__secretsmanager: the SecretTargetAttachment-to-a-passwordless-secret deploy reaches no verdict — the scenario consumes its whole 60 s budget before the stack settles

> _Note: this issue was identified against the code base at commit `c9c84a88dcda64cea3f76792b84b805753e63b36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
ONE net-new cause.

Cause 1 of 1: the CloudFormation deploy that attaches an AWS::SecretsManager::SecretTargetAttachment to a secret holding no password key — alongside a sibling attachment to a complete secret and an AWS::RDS::DBInstance — never settles inside the check's budget, so the refusal, the rollback and the secret's post-rollback contents are never observable: the check's process outlived its 60 s budget and was killed with no assertion reached. Failing check: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected.

AWS: recorded behavior only (the AWS::SecretsManager::SecretTargetAttachment template reference is cited by the check itself) — the attachment to the password-less secret fails, the stack rolls back, and that secret gains NO connection fields (no host/port/dbname/engine merged into its SecretString, and its version staging labels are unchanged), while the sibling attachment to the full secret merges the instance's connection fields into its secret. The emulator never reaches the point where any of that can be read.

Emulator: the replay produced no response comparison at all — `the check timed out: its process outlived its 60s budget and was killed`. The check creates a DB subnet group, then one stack holding the DB instance and both attachments, and polls every 2 s for the instance to become available before grading; in the emulator a DB instance is a state transition, not real provisioning, so the scenario should settle well inside the budget rather than being killed with the stack still in progress.

Why: a client that deploys a SecretTargetAttachment over a secret missing the password key gets neither a rollback with a reason nor a completed stack — it hangs — and the guarantee that a failed attachment leaves the target secret untouched (no connection fields, no new staging labels) cannot be relied on because it is never served.

Fix: the AWS::RDS::DBInstance / AWS::SecretsManager::SecretTargetAttachment provisioning path in the CloudFormation resource handlers (whichever step leaves the stack non-terminal — the instance never reaching `available`, or the attachment never failing the resource) so the stack settles. Open issue 20261113T072129Z-cloudformation-rds-secretsmanager-aws-secretsmanager-secrettargetattachment-is-inert.md describes the attachment being inert for two OTHER checks in this service and does not carry this failure's replay key, so it does not cover this stall.

Traces: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected.

## Evidence
Failing check cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected [mismatch]:

    Error: the check timed out: its process outlived its 60s budget and was killed

No assertion was reached, so no response body was graded: the divergence is that the scenario never reaches a verdict.

Expected (AWS): the stack settles. The SecretTargetAttachment naming the password-less secret fails and the stack rolls back; secretsmanager GetSecretValue on that secret returns the original JSON with no host/port/dbname/engine merged in and ListSecretVersionIds reports its unchanged staging labels, while the sibling attachment over the complete secret has merged the DB instance's connection fields into its secret.

Actual (emulator): the check's process was killed at its 60 s budget. The check's waiter polls every 2 s and the stack/instance had not reached the state the grading starts from, so nothing downstream (stack status, CREATE_FAILED reason, secret contents, staging labels) was read. Other CloudFormation deploy checks in this same suite settle within that budget.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite.
2. Replay check cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected.
3. It creates an RDS DB subnet group over the run's subnets, then one stack holding an AWS::RDS::DBInstance in that subnet group, a complete connection secret, a secret with no password key, and an AWS::SecretsManager::SecretTargetAttachment for each.
4. Poll cloudformation DescribeStacks and rds DescribeDBInstances for that stack: the scenario does not reach the state the check grades from before its 60 s budget expires and the process is killed.
5. With a longer manual budget, read the stack's terminal status, the CREATE_FAILED reason for the password-less attachment, secretsmanager GetSecretValue and ListSecretVersionIds for both secrets — none of which is reachable within the suite's budget today.
