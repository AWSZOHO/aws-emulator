Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 2d9edd99488b9b61d45969787add6af80f49d799

# cloudformation__rds__secretsmanager: the SecretTargetAttachment stack (secrets + DB instance + attachments) never settles, so the missing-password-key refusal and the rollback are never reached

> _Note: this issue was identified against the code base at commit `2d9edd99488b9b61d45969787add6af80f49d799`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause, filed for the service heading `cloudformation__rds__secretsmanager`. The open issue 20261113T072129Z-cloudformation-rds-secretsmanager-aws-secretsmanager-secrettargetattachment-is-inert.md carries the two sibling checks of this heading (an inert AWS::SecretsManager::SecretTargetAttachment); it does not carry this one, which reaches no verdict at all.

=== Cause 1 of 1: the stack never reaches a terminal status, so the check is killed before any assertion runs ===
AWS: CreateStack of a template holding two AWS::SecretsManager::Secret resources, an AWS::RDS::DBInstance, a WaitCondition gate and two AWS::SecretsManager::SecretTargetAttachment resources is accepted and then SETTLES. Concretely, AWS: takes the secrets and the instance to CREATE_COMPLETE (each secret's PhysicalResourceId is a secret ARN, the instance's is its DBInstanceIdentifier, and DescribeDBInstances reports it `available`); merges the instance's connection fields into the attached secret, so GetSecretValue returns exactly {username, password, engine, host, port, dbInstanceIdentifier}; FAILS the attachment pointed at a secret that carries no `password` key, recording a resource-level CREATE_FAILED whose ResourceStatusReason is the handler envelope with HandlerErrorCode `InvalidRequest`; leaves that secret untouched ({username} only, one AWSCURRENT version); rolls the stack back to ROLLBACK_COMPLETE with events in the order ConnAttachment CREATE_COMPLETE, Gate CREATE_COMPLETE, UserOnlyAttachment CREATE_FAILED, Db DELETE_COMPLETE, UserOnlySecret DELETE_COMPLETE; and leaves neither the instance (DescribeDBInstances -> `DBInstanceNotFound`, `DBInstance <id> not found.`) nor either secret (DescribeSecret -> `ResourceNotFoundException`, `Secrets Manager can't find the specified secret.`). The guarantee this cause is about is the settling itself: every stack operation leaves IN_PROGRESS for a terminal status.
Emulator: the stack never reaches a terminal status. The check's process outlived its 60s budget and was killed while still polling, so none of the behaviour above was observed — no gate, no CREATE_COMPLETE resources, no CREATE_FAILED attachment, no ROLLBACK_COMPLETE, no post-rollback refusals.
Why: a client deploying secrets attached to an RDS instance waits forever. Poll-until-terminal clients (`aws cloudformation wait`, CDK/SAM/Serverless, CI gates) hang instead of learning that the attachment was refused for a secret with no password key; the stack can be neither updated nor deleted while stuck in progress, so the instance and secrets it provisioned cannot be reclaimed.
Fix: the CloudFormation provisioning/state-machine path for this stack in the cloudformation service crate — the AWS::RDS::DBInstance and AWS::SecretsManager::SecretTargetAttachment resource handlers and the stack driver that advances resources to a terminal state; the attachment's refusal must become a resource-level CREATE_FAILED carrying the handler-reason envelope and drive the stack to ROLLBACK_COMPLETE instead of leaving resources in progress.
Traces: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected.

## Evidence
Replay report, service heading `cloudformation__rds__secretsmanager`:

#### [mismatch] cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected
Error: the check timed out: its process outlived its 60s budget and was killed

The check polls for the WaitCondition gate and then asserts, in order:
  assert gate is not None  (the stack must not go terminal before the gate)
  assert states == {ConnSecret, UserOnlySecret, Db, ConnAttachment -> 'CREATE_COMPLETE'}
  assert DescribeDBInstances reads ('available','mysql','db.t3.micro',<subnet group>,<user>,False)
  assert the attached secret merges to {username, password, engine, host, port, dbInstanceIdentifier}
  assert the user-only secret stays {username} with versions [['AWSCURRENT']]
  assert status == 'ROLLBACK_COMPLETE' and the UserOnlyAttachment reason is (<missing-keys message>, 'InvalidRequest')
  assert the event order ConnAttachment/Gate/UserOnlyAttachment/Db/UserOnlySecret is a subsequence
  expect DBInstanceNotFound 'DBInstance <id> not found.' and ResourceNotFoundException "Secrets Manager can't find the specified secret."

expected (AWS): the stack settles — resources reach CREATE_COMPLETE/CREATE_FAILED and the stack reaches ROLLBACK_COMPLETE.
actual (emulator): no terminal status is reached; the process is killed while polling, so not one assertion is evaluated.

## Steps to Reproduce
Boot the emulator and run the behavioral suite (run_behavioral_suite), or reproduce directly with a botocore `cloudformation` client pointed at the emulator endpoint:

1. cf.create_stack(...) with a template containing: two AWS::SecretsManager::Secret resources (one with a GenerateSecretString producing username+password, one whose SecretString is only {"username": "..."}); an AWS::RDS::DBInstance (mysql, db.t3.micro) in a DB subnet group; an AWS::SecretsManager::SecretTargetAttachment binding the full secret to that instance; a WaitCondition gate; and a second SecretTargetAttachment binding the username-only secret to the same instance.
2. Poll cf.describe_stacks(StackName=<stack>)['Stacks'][0]['StackStatus'] and cf.describe_stack_events(StackName=<stack>).

Observe the stack and its resources stay in an in-progress status: the second attachment never records CREATE_FAILED and the stack never reaches ROLLBACK_COMPLETE, so the poll loop never exits.
