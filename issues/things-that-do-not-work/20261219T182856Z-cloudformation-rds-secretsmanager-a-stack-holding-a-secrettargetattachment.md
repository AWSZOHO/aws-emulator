Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 104391d5c4c18484ce57c8e8f6e760a6748d9595

# cloudformation__rds__secretsmanager: a stack holding a SecretTargetAttachment behind a WaitCondition and a second attachment to a secret with no password key never reaches a terminal StackStatus

> _Note: this issue was identified against the code base at commit `104391d5c4c18484ce57c8e8f6e760a6748d9595`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack that provisions two AWS::SecretsManager::Secret resources, an AWS::RDS::DBInstance, an AWS::SecretsManager::SecretTargetAttachment gated by an AWS::CloudFormation::WaitCondition, and a second SecretTargetAttachment onto a secret whose SecretString carries only `username` (no password key) never settles — the stack stays in an *_IN_PROGRESS StackStatus until the replay process is killed.

AWS: CloudFormation drives every stack to a terminal StackStatus. Smithy: cloudformation#StackStatus is an enum whose terminal members are CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED, DELETE_COMPLETE, DELETE_FAILED, UPDATE_COMPLETE, UPDATE_FAILED, UPDATE_ROLLBACK_COMPLETE, UPDATE_ROLLBACK_FAILED, IMPORT_COMPLETE, IMPORT_ROLLBACK_COMPLETE and IMPORT_ROLLBACK_FAILED. For this template AWS: (a) creates the first secret, the DB instance and the first attachment, merging engine/host/port/dbInstanceIdentifier into the full secret's JSON alongside its generated username/password; (b) holds at the WaitCondition until SignalResource(Status=SUCCESS) arrives; (c) refuses the second attachment because the target secret has no password key, recording a CREATE_FAILED whose ResourceStatusReason is the handler-wrapped form `Resource handler returned message: "<message>" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)` — fixed text `Resource handler returned message: "`, `" (RequestToken: `, `, HandlerErrorCode: `, `)`, variable parts the inner Secrets Manager message, the request token and the handler error code, with the inner message naming the secret and the DB instance from the request; (d) rolls the stack back to ROLLBACK_COMPLETE, deleting the DB instance before the user-only secret, so afterwards DescribeDBInstances(DBInstanceIdentifier=<id>) is refused with code DBInstanceNotFound and message `DBInstance <id> not found.` (fixed text `DBInstance `, ` not found.`; the variable part is the identifier from the request) and DescribeSecret on either secret is refused with code ResourceNotFoundException and message `Secrets Manager can't find the specified secret.` (entirely fixed text). Throughout the rollback the user-only secret must keep exactly `{"username": ...}` and exactly one version stage, AWSCURRENT.

Emulator: the replayed check is killed at its 60s budget with no terminal stack status recorded — `Error: the check timed out: its process outlived its 60s budget and was killed`. The check polls DescribeStacks and DescribeStackResources every 2s and never observes the gate resource appearing nor the stack leaving CREATE_IN_PROGRESS, so neither the control attachment's merged secret, nor the missing-password-key refusal wording, nor the rollback ordering, nor the post-rollback not-found refusals is ever exercised. Against an emulator this stack should settle in seconds, so the 60s expiry is evidence the stack state machine stops advancing rather than evidence of a slow runner.

Why: a client that creates this stack and waits for it — any CloudFormation waiter, `aws cloudformation deploy`, CDK — blocks forever. The invalid attachment is never surfaced as a resource failure, the guaranteed rollback never happens, and the DB instance and both secrets are left behind rather than deleted, so a caller cannot tell "still working" from "will never finish".

Fix: the CloudFormation stack engine's provisioning/rollback driver — the code that advances a stack from CREATE_IN_PROGRESS through resource provisioning, WaitCondition/ResourceSignal gating and rollback to CREATE_COMPLETE or ROLLBACK_COMPLETE — together with the AWS::SecretsManager::SecretTargetAttachment handler's validation, which must refuse a secret lacking a password key so the rollback has a failure to report.

Related open issues describe the same symptom but do not carry this check's replay key: 20261219T151252Z-cloudformation-rds-secretsmanager-the-secrettargetattachment-stack-secrets-db.md, 20261218T181405Z-cloudformation-rds-secretsmanager-a-secrettargetattachment-over-a-secret.md, 20261217T171635Z-cloudformation-rds-secretsmanager-an-aws-secretsmanager-secrettargetattachment-to-a-secret-with.md and 20261217T104059Z-cloudformation-rds-secretsmanager-a-stack-that-gates-a.md.

Traces: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected.

## Evidence
Expected (AWS): the stack holds at the WaitCondition with ConnSecret, UserOnlySecret, Db and ConnAttachment all CREATE_COMPLETE; GetSecretValue on the full secret returns exactly {username, password, engine, host, port, dbInstanceIdentifier}; after SignalResource the UserOnlyAttachment records CREATE_FAILED with ResourceStatusReason `Resource handler returned message: "<missing-password-key message naming the secret and the DB instance>" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)`; the stack settles at ROLLBACK_COMPLETE with events ordered ConnAttachment CREATE_COMPLETE -> Gate CREATE_COMPLETE -> UserOnlyAttachment CREATE_FAILED -> Db DELETE_COMPLETE -> UserOnlySecret DELETE_COMPLETE; DescribeDBInstances then answers DBInstanceNotFound `DBInstance <id> not found.` and DescribeSecret answers ResourceNotFoundException `Secrets Manager can't find the specified secret.`

Actual (emulator): no terminal StackStatus is ever returned. The replay reports `Error: the check timed out: its process outlived its 60s budget and was killed` while polling DescribeStacks/DescribeStackResources every 2s, so none of the above assertions is reached — the stack is still in an *_IN_PROGRESS status when the process is killed.

## Steps to Reproduce
1. Boot the emulator; create an RDS DB subnet group over the network's subnets.
2. CreateStack with a template containing: ConnSecret (AWS::SecretsManager::Secret with GenerateSecretString over {"username": <user>} generating `password`), UserOnlySecret (AWS::SecretsManager::Secret whose SecretString is {"username": <user>} only), Db (AWS::RDS::DBInstance, mysql/db.t3.micro, DependsOn UserOnlySecret), ConnAttachment (AWS::SecretsManager::SecretTargetAttachment -> ConnSecret/Db/AWS::RDS::DBInstance), Gate (AWS::CloudFormation::WaitCondition with CreationPolicy ResourceSignal Count=1 Timeout=PT15M, DependsOn ConnAttachment), and UserOnlyAttachment (SecretTargetAttachment -> UserOnlySecret/Db, DependsOn Gate).
3. Poll DescribeStacks(StackName=<stack-id>) and DescribeStackResources for the Gate resource.
4. Observe the Gate never appears and StackStatus never enters the terminal set; AWS reaches ROLLBACK_COMPLETE after the signalled gate and the refused second attachment.
5. Replay check cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected to confirm.
