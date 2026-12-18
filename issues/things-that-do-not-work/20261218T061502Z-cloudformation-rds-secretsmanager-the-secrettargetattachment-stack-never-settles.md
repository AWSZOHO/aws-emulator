Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 395ecf43d0b54c381acbcc4f7416cfdc1f1941bf

# cloudformation__rds__secretsmanager: the SecretTargetAttachment stack never settles, so the missing-password-key attachment failure and its rollback reach no verdict

> _Note: this issue was identified against the code base at commit `395ecf43d0b54c381acbcc4f7416cfdc1f1941bf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a stack holding two secrets, a DB instance, a WaitCondition gate and two AWS::SecretsManager::SecretTargetAttachment resources never progresses far enough to be graded — the check's process is killed at its budget while polling DescribeStacks/DescribeStackEvents, so neither the control attachment's merge into the full secret nor the refusal of the attachment to a secret that carries no 'password' key, nor the stack's rollback, is ever observed. Failing check id: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected.

AWS: recorded behavior only for the CloudFormation resource semantics (AWS::SecretsManager::SecretTargetAttachment is a registry resource type, not a Smithy operation). The recording shows: the stack's two secrets, the DB instance and the control attachment all reach CREATE_COMPLETE, and the gate then holds the stack in CREATE_IN_PROGRESS; DescribeDBInstances reports the instance 'available' with Engine mysql and the requested class/subnet group/master user; the control attachment merges exactly {username, password, engine, host, port, dbInstanceIdentifier} into the full secret, host/port being the instance endpoint's Address/Port; the attachment to the username-only secret is reported CREATE_FAILED with a resource-handler reason of the form 'Resource handler returned message: "<message>" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)' — the HandlerErrorCode InvalidRequest and the message's fixed text are the requirement, its secret ARN and DB identifier are values from the request; that secret keeps exactly {username} and a single AWSCURRENT version; the stack ends ROLLBACK_COMPLETE with the event order ConnAttachment CREATE_COMPLETE, Gate CREATE_COMPLETE, UserOnlyAttachment CREATE_FAILED, Db DELETE_COMPLETE, UserOnlySecret DELETE_COMPLETE; after rollback DescribeDBInstances answers DBInstanceNotFound 'DBInstance <id> not found.' and DescribeSecret answers ResourceNotFoundException 'Secrets Manager can't find the specified secret.'

Emulator: the replay reports exactly 'the check timed out: its process outlived its 60s budget and was killed'. Every wait in this scenario exits as soon as its condition holds (terminal StackStatus, the gate row, the CREATE_FAILED row), so the kill means the stack never advanced to one of those points and no assertion ran. Hypothesis: one of the chained resources — the DB instance, the WaitCondition gate, or the SecretTargetAttachment itself — never leaves its in-progress state, so DescribeStacks never leaves CREATE_IN_PROGRESS and the expected CREATE_FAILED/ROLLBACK_COMPLETE outcome is unreachable.

Why: a client that deploys a secret-plus-database stack and waits on CloudFormation's terminal statuses never gets one: a template AWS rejects (an attachment to a secret with no password key) neither fails nor rolls back here, so the client cannot distinguish a bad template from a slow deploy, and the attachment's documented effects — the merged connection fields on the good secret, the untouched username-only secret, the clean rollback that leaves neither instance nor secrets — are never produced.

Fix: the CloudFormation stack-execution state machine behind CreateStack/DescribeStacks/DescribeStackEvents for this resource set (DB instance, WaitCondition gate, SecretTargetAttachment), and the AWS::SecretsManager::SecretTargetAttachment handler's validation, which must fail the attachment to a secret lacking a 'password' key with HandlerErrorCode InvalidRequest and let the stack roll back.

Traces: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected (killed at its 60 s budget, no assertion reached). The open issue 20261113T072129Z-cloudformation-rds-secretsmanager-aws-secretsmanager-secrettargetattachment-is-inert.md owns the two sibling attachment checks but carries no replay key for this one, so this failure is filed here and that issue is named rather than assumed to cover it.

## Evidence
Expected (AWS): DescribeStackEvents shows ConnAttachment/Gate/ConnSecret/UserOnlySecret/Db at CREATE_COMPLETE with the stack held at the gate; the full secret reads exactly {username, password, engine, host, port, dbInstanceIdentifier}; UserOnlyAttachment is CREATE_FAILED with reason 'Resource handler returned message: "..." (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)'; the username-only secret still reads {username} with one AWSCURRENT version; DescribeStacks ends ROLLBACK_COMPLETE and afterwards DescribeDBInstances answers DBInstanceNotFound 'DBInstance <id> not found.' and DescribeSecret answers ResourceNotFoundException 'Secrets Manager can't find the specified secret.'
Actual (emulator): 'Error: the check timed out: its process outlived its 60s budget and was killed' — the stack never reached the gate or any terminal status within the budget, so none of the attachment, refusal or rollback behavior was observed.

## Steps to Reproduce
1. CreateStack with a template holding two AWS::SecretsManager::Secret resources (one generating a full connection secret, one holding only {"username": ...}), an AWS::RDS::DBInstance (mysql, db.t3.micro, on a DB subnet group), an AWS::CloudFormation::WaitCondition gate, and two AWS::SecretsManager::SecretTargetAttachment resources pointing at the instance.
2. Poll DescribeStacks/DescribeStackEvents until the control attachment is CREATE_COMPLETE and the stack is held at the gate; read both secrets.
3. SignalResource SUCCESS on the gate and poll for the username-only attachment's CREATE_FAILED row and the stack's terminal status.
Observed: the polling never completes — the process is killed at the check budget, so steps 2 and 3 are never graded. Expected: the gate is reached, the attachment to the password-less secret fails with HandlerErrorCode InvalidRequest, and the stack reaches ROLLBACK_COMPLETE leaving neither the instance nor the secrets.
