Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: ef59846ac0efd4b2586d9bbf191792ee08b20353

# cloudformation__rds__secretsmanager: a stack gating a SecretTargetAttachment behind a WaitCondition never settles, so the missing-password-key attachment refusal and its rollback reach no verdict

> _Note: this issue was identified against the code base at commit `ef59846ac0efd4b2586d9bbf191792ee08b20353`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a stack containing two AWS::SecretsManager::Secret resources, an AWS::RDS::DBInstance, two AWS::SecretsManager::SecretTargetAttachment resources and an AWS::CloudFormation::WaitCondition gate never progresses far enough for the check to observe anything: the check polls DescribeStacks/DescribeStackResources for the Gate resource (or any non-CREATE_IN_PROGRESS stack status) and is killed while still polling. Failing check: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected.

NOTE: several open issues describe neighbouring SecretTargetAttachment defects — 20261113T072129Z-cloudformation-rds-secretsmanager-aws-secretsmanager-secrettargetattachment-is-inert.md (which owns this check's two siblings) and the never-settles reports 20261219T182856Z-cloudformation-rds-secretsmanager-a-stack-holding-a-secrettargetattachment.md and 20261219T151252Z-cloudformation-rds-secretsmanager-the-secrettargetattachment-stack-secrets-db.md. None of them carries this check's replay key (the replay report marks it neither ALREADY FILED nor OWNED), so it is filed here and those issues are named.

AWS: CreateStack is asynchronous and the stack always converges on a terminal StackStatus (Smithy: cloudformation StackStatus terminal members CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE/ROLLBACK_FAILED, ...). In the recording the resources settle in order: both secrets and the DB instance reach CREATE_COMPLETE, the first SecretTargetAttachment (over the secret holding username+password) reaches CREATE_COMPLETE and merges the instance's connection fields into that secret (engine, host, port, dbInstanceIdentifier beside username and password), the WaitCondition holds the stack until SignalResource, and the second attachment — over a secret whose SecretString has only a username — fails with a resource-handler reason of the form 'Resource handler returned message: "The keys "username" and "password" must exist in the secret to attach a target." (RequestToken: <token>, HandlerErrorCode: InvalidRequest)' — the sentence and the HandlerErrorCode InvalidRequest are fixed text, the RequestToken is per-run — after which the stack rolls back to ROLLBACK_COMPLETE, leaving no DB instance (DescribeDBInstances answers DBInstanceNotFound, "DBInstance <id> not found.") and no secrets (DescribeSecret answers ResourceNotFoundException, "Secrets Manager can't find the specified secret."). SecretTargetAttachment is a CloudFormation resource type, so its handler message is recorded behavior only, not Smithy-modeled.

Emulator: the check never reaches any of those observations — replay output: "Error: the check timed out: its process outlived its 60s budget and was killed". The stack is accepted and then neither publishes the Gate resource nor leaves CREATE_IN_PROGRESS, so the control attachment's merged secret, the refused attachment's CREATE_FAILED reason, the rollback order and the post-rollback absence of the instance and both secrets are all unobservable.

Why: a client deploying the documented secret-attachment pattern (generate a secret, create the DB instance from it with {{resolve:secretsmanager:...}}, then attach the secret to the instance) gets a stack that is accepted and then hangs: every waiter blocks forever, the secret never gains its connection fields, and an invalid attachment never fails the stack, so the rollback that AWS performs — and the cleanup it implies — never happens.

Fix: the CloudFormation provisioning path for this resource set — the AWS::RDS::DBInstance and AWS::SecretsManager::SecretTargetAttachment resource handlers and the WaitCondition/SignalResource gate — must drive each resource to a terminal resource status and the stack to a terminal StackStatus, failing the passwordless attachment with the InvalidRequest handler reason and rolling the stack back.

Traces: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected.

## Evidence
Expected: DescribeStackResources shows ConnSecret, UserOnlySecret, Db and ConnAttachment at CREATE_COMPLETE with the Gate resource present; the full secret reads {username, password, engine, host, port, dbInstanceIdentifier}; after SignalResource the second attachment emits CREATE_FAILED with reason 'Resource handler returned message: "The keys "username" and "password" must exist in the secret to attach a target." (RequestToken: <token>, HandlerErrorCode: InvalidRequest)'; the stack ends ROLLBACK_COMPLETE and neither the instance nor either secret survives.
Actual: "Error: the check timed out: its process outlived its 60s budget and was killed" — the stack never settled and the Gate resource never appeared, so none of those assertions was reached.

## Steps to Reproduce
1. CreateDBSubnetGroup over the run's subnets.
2. CreateStack with a template containing: AWS::SecretsManager::Secret with GenerateSecretString (SecretStringTemplate {"username":"probe"}, GenerateStringKey "password"); a second AWS::SecretsManager::Secret whose SecretString is {"username":"probe"} only; an AWS::RDS::DBInstance (mysql, db.t3.micro, 20 GiB) whose MasterUsername/MasterUserPassword use {{resolve:secretsmanager:...}} against the first secret; an AWS::SecretsManager::SecretTargetAttachment from the first secret to the instance; an AWS::CloudFormation::WaitCondition with a ResourceSignal CreationPolicy depending on that attachment; and a second SecretTargetAttachment from the username-only secret to the instance, depending on the gate.
3. Poll DescribeStacks/DescribeStackResources for the Gate resource or a non-CREATE_IN_PROGRESS status — neither ever appears, and the caller is killed while still polling.
