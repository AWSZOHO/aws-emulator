Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 3031902b7299a0edff30ea03fc68c40dd66a8d45

# cloudformation__rds__secretsmanager: a gated SecretTargetAttachment stack over a secret without a password key never settles — the refusal reaches no verdict

> _Note: this issue was identified against the code base at commit `3031902b7299a0edff30ea03fc68c40dd66a8d45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
1 net-new root cause of service cloudformation__rds__secretsmanager, grounded in the one failing behavioral check named in trace_ids, which the replay report marks neither ALREADY FILED nor OWNED (its sibling checks in the same suite ARE owned by 20261113T072129Z-cloudformation-rds-secretsmanager-aws-secretsmanager-secrettargetattachment-is-inert.md, which does not carry this check's replay key). Open issues describing this same scenario that do NOT carry this check's replay key, so they do not cover it: 20261217T140959Z/20261217T140955Z-cloudformation-rds-secretsmanager-a-secrettargetattachment-gated-behind-a.md, 20261217T123328Z-cloudformation-rds-secretsmanager-a-secrettargetattachment-stack-over-a-secret-without-a.md, 20261217T104059Z-cloudformation-rds-secretsmanager-a-stack-that-gates-a.md and 20261217T020504Z-cloudformation-rds-secretsmanager-the-secrettargetattachment-to-a-passwordless.md.

Cause 1 of 1: a stack that creates two secrets, an RDS DB instance, a control AWS::SecretsManager::SecretTargetAttachment, a WaitCondition gate and a second attachment to a secret that holds only a "username" key never reaches ANY of its assertions — the run is killed at the harness cap with nothing graded. Failing check: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected.

AWS: Smithy (com.amazonaws.cloudformation) models the whole observation path this check uses — CreateStack, DescribeStacks (Stack.StackStatus), DescribeStackResources (StackResource.ResourceStatus/PhysicalResourceId), DescribeStackEvents (StackEvent.ResourceStatus/ResourceStatusReason, paginated on NextToken/StackEvents) and SignalResource (StackName, LogicalResourceId, UniqueId, Status, all required). The resource semantics are documented, not modelled (https://docs.aws.amazon.com/AWSCloudFormation/latest/TemplateReference/aws-resource-secretsmanager-secrettargetattachment.html): a SecretTargetAttachment whose SecretId names a secret that does not hold both a "username" and a "password" key is refused by the resource handler, so that logical resource goes CREATE_FAILED with a ResourceStatusReason of the registry-handler form `Resource handler returned message: "<message>" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)` — the fixed message text being `The keys "username" and "password" must exist in the secret to attach a target.` and HandlerErrorCode `InvalidRequest`; the RequestToken is a per-run value, not part of the requirement. The stack then rolls back to ROLLBACK_COMPLETE, the refused secret gains NO connection fields and no extra version (its versions stay exactly [["AWSCURRENT"]]), while the sibling attachment to a full secret merges engine/host/port/dbInstanceIdentifier into it. After rollback the DB instance is gone (DescribeDBInstances -> DBInstanceNotFound, `DBInstance <identifier> not found.`) and both secrets are gone (DescribeSecret -> ResourceNotFoundException, `Secrets Manager can't find the specified secret.`).

Emulator: no assertion and no traceback is produced — `Error: the check timed out: its process outlived its 60s budget and was killed`. Nothing on the path is answered: the gate resource is never observed, the control attachment's merge is never read, the UserOnlyAttachment CREATE_FAILED row and its handler reason never appear, and the stack never reaches a terminal status. Hypothesis (the replay output names no frame): the stack (or the DB instance / WaitCondition / SecretTargetAttachment resources inside it) never advances to a terminal CREATE_COMPLETE/CREATE_FAILED/ROLLBACK_COMPLETE state, so the check's bounded polls of DescribeStacks and DescribeStackEvents spin until the process is killed.

Why: a client deploying a secret-plus-database stack relies on CloudFormation both merging the connection fields into a well-formed secret and REFUSING an attachment to a secret with no password — the refusal is what tells an operator the secret is malformed, and the rollback is what guarantees no half-attached secret and no orphaned DB instance survive. Against this emulator the stack neither completes nor fails: an automation that waits on a terminal stack status hangs forever, and nothing ever reports the InvalidRequest reason that names the missing keys.

Fix: the CloudFormation engine's resource-provider path in the cloudformation service crate — the AWS::SecretsManager::SecretTargetAttachment handler must validate the referenced secret's keys and fail the resource with HandlerErrorCode InvalidRequest and the documented message, and the stack state machine (including AWS::CloudFormation::WaitCondition/SignalResource gating, AWS::RDS::DBInstance provisioning and the rollback path) must drive every resource to a terminal status so DescribeStacks/DescribeStackEvents converge.

Traces: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected.

## Evidence
Replay report (suite simparity-behavioral-aws-v1), service cloudformation__rds__secretsmanager 1/4 (25%), 3 failed:

  [mismatch] cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected
  Error: the check timed out: its process outlived its 60s budget and was killed

No Python frame and no assertion text — the process was killed while polling for stack/resource state, so nothing was graded.

Expected (AWS):
  - Before the gate: ConnSecret, UserOnlySecret, Db and ConnAttachment all CREATE_COMPLETE; each secret's PhysicalResourceId is a secret ARN; the DB instance reads available/mysql/db.t3.micro.
  - The control secret merges to exactly {username, password, engine, host, port, dbInstanceIdentifier} (values are per-run); the user-only secret still reads {"username": "probe"}.
  - After SignalResource on the gate: UserOnlyAttachment CREATE_FAILED with ResourceStatusReason `Resource handler returned message: "The keys \"username\" and \"password\" must exist in the secret to attach a target." (RequestToken: <token>, HandlerErrorCode: InvalidRequest)` — the quoted sentence and the HandlerErrorCode are the fixed requirement, the RequestToken is per-run.
  - The refused secret still reads {"username": "probe"} and its versions are [["AWSCURRENT"]]; the stack ends ROLLBACK_COMPLETE with the event order ConnAttachment CREATE_COMPLETE -> Gate CREATE_COMPLETE -> UserOnlyAttachment CREATE_FAILED -> Db DELETE_COMPLETE -> UserOnlySecret DELETE_COMPLETE.
  - Afterwards: DescribeDBInstances -> DBInstanceNotFound `DBInstance <id> not found.`; DescribeSecret on both ARNs -> ResourceNotFoundException `Secrets Manager can't find the specified secret.`
Actual (emulator): none of the above observed — the run is terminated at the 60 s cap with no terminal stack status, so no resource status, handler reason or post-rollback state exists to compare.

## Steps to Reproduce
Boot the emulator from this checkout and replay cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected.

1. rds.CreateDBSubnetGroup over the run's subnets.
2. cloudformation.CreateStack with: ConnSecret (AWS::SecretsManager::Secret with GenerateSecretString: SecretStringTemplate {"username":"probe"}, GenerateStringKey "password", PasswordLength 24), UserOnlySecret (SecretString {"username":"probe"}), Db (AWS::RDS::DBInstance, mysql/db.t3.micro, MasterUsername and MasterUserPassword from {{resolve:secretsmanager:${ConnSecret}:SecretString:...}}), ConnAttachment (AWS::SecretsManager::SecretTargetAttachment -> ConnSecret/Db), Gate (AWS::CloudFormation::WaitCondition with a ResourceSignal CreationPolicy, DependsOn ConnAttachment) and UserOnlyAttachment (SecretTargetAttachment -> UserOnlySecret/Db, DependsOn Gate).
3. Poll DescribeStacks/DescribeStackResources until the Gate resource appears -> expect ConnSecret, UserOnlySecret, Db and ConnAttachment to be CREATE_COMPLETE.
4. GetSecretValue on the ConnSecret ARN -> expect the merged connection fields; on the UserOnlySecret ARN -> expect {"username":"probe"}.
5. SignalResource(StackName=<stack id>, LogicalResourceId=Gate, UniqueId=control-read, Status=SUCCESS).
6. Poll DescribeStackEvents for UserOnlyAttachment CREATE_FAILED -> expect the InvalidRequest handler reason naming the missing "username"/"password" keys, then a ROLLBACK_COMPLETE stack and no surviving instance or secrets.
Observed: the stack never reaches a terminal status and no CREATE_FAILED row for UserOnlyAttachment ever appears; the run is killed at 60 s before anything is graded.
