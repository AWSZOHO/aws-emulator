Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 9247e7ce8dec90ba88ddb777007659c9dd14b74e

# cloudformation__rds__secretsmanager: a SecretTargetAttachment to a secret with no password key never fails the stack, so the refusal and its rollback are never reached

> _Note: this issue was identified against the code base at commit `9247e7ce8dec90ba88ddb777007659c9dd14b74e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
ONE net-new root cause, grounded in one failing behavioral check of simparity-behavioral-aws-v1 reported under the `### cloudformation__rds__secretsmanager` heading. The check is blocked by no unimplemented scaffold stub and the replay reports it OWNED by no open issue.

Cause 1 of 1: a stack whose AWS::SecretsManager::SecretTargetAttachment points at a secret holding only a `username` key never reaches a terminal status — the attachment neither fails the stack nor rolls it back — so the resource-handler refusal AWS produces and the rollback that follows it are never observed. The check's process is killed at its 60 s budget while polling DescribeStacks.

AWS: recorded behavior only — CloudFormation's resource-handler reasons are not in any Smithy model, and the registry type AWS::SecretsManager::SecretTargetAttachment has no modelled API operation. The recording shows: a stack containing a generated-password secret, a username-only secret, an AWS::RDS::DBInstance, a SecretTargetAttachment for the complete secret and a second SecretTargetAttachment for the username-only secret reaches a terminal status in bounded time; the attachment to the username-only secret fails with a resource-handler reason of the form `Resource handler returned message: "<message>" (RequestToken: <token>, HandlerErrorCode: <code>)` whose message is exactly `The keys "username" and "password" must exist in the secret to attach a target.` — that sentence is the fixed text and carries no value from the request — and the stack then rolls back to a terminal ROLLBACK_COMPLETE, each DescribeStackEvents row recording the failure once. CloudFormation also honours the stack's AWS::CloudFormation::WaitCondition gate: a SignalResource releases it, so the attached secret can be read before rollback.

Emulator: the replay reports exactly 'the check timed out: its process outlived its 60s budget and was killed'. Every wait in the check is condition-bounded on DescribeStacks reaching a terminal status (2 s polling, no fixed sleep), so the kill means the stack never settles: neither CREATE_COMPLETE for the gated prefix nor the CREATE_FAILED/ROLLBACK_COMPLETE the invalid attachment must produce. Nothing about the refusal was graded — not its HandlerErrorCode, not its message, not the rollback ordering, not the delete.

Why: a client that wires a database secret to an instance through CloudFormation and makes a mistake AWS catches (a secret missing its `password` key) gets a stack that hangs instead of a named failure and a clean rollback; the deployment can neither complete nor be diagnosed, and every pipeline that depends on a terminal stack status blocks.

Fix: the CloudFormation resource handler for AWS::SecretsManager::SecretTargetAttachment — its validation of the referenced secret's keys, the CREATE_FAILED reason it must return, and the stack state machine that must take the stack to a terminal ROLLBACK_COMPLETE after it (together with the WaitCondition/ResourceSignal gate this stack depends on).

Related open issues that do NOT cover this check (none carries its replay key): 20261113T072129Z-cloudformation-rds-secretsmanager-aws-secretsmanager-secrettargetattachment-is-inert.md (the attachment is inert — the likely same component), plus 20261217T020504Z-, 20261217T104059Z-, 20261217T123328Z-, 20261217T140955Z-, 20261217T155151Z-, 20261217T171635Z- and 20261218T061502Z- cloudformation__rds__secretsmanager issues recording the same non-settling symptom from earlier commits. This filing re-binds the failing check id so a fixer re-replays it before closing.

Traces: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected (killed at its 60 s budget, no assertion reached).

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 721/842 passed (85.6%), 100 mismatched, 21 errored, bootstrap_signal false. cloudformation__rds__secretsmanager: 1/4 passed; the other two failures are reported OWNED by 20261113T072129Z-...-secrettargetattachment-is-inert.md, this one is not.

[mismatch] cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected
  Error: the check timed out: its process outlived its 60s budget and was killed

EXPECTED (recorded behavior only): the stack reaches a terminal status; the UserOnlyAttachment resource records one CREATE_FAILED event whose ResourceStatusReason matches 'Resource handler returned message: "<message>" (RequestToken: <token>, HandlerErrorCode: <code>)' with <message> exactly 'The keys "username" and "password" must exist in the secret to attach a target.' (fixed text, no request-derived values); the stack then rolls back to ROLLBACK_COMPLETE and deletes to DELETE_COMPLETE. The RequestToken is a per-run value the check masks and is not part of the requirement.
ACTUAL (emulator): DescribeStacks never leaves its in-progress status within the budget, so the process was killed while polling and no reason, code, rollback ordering or delete was graded.

The check's own waits are condition-bounded (wait_stack polls DescribeStacks every 2 s until a status in the terminal set; the stack's WaitCondition gate is signalled by the check itself with a PT15M allowance), so the budget kill reflects a stack that does not settle rather than the check's pacing.

No Smithy grounding is available for the refusal text: CloudFormation resource-handler messages and the SecretTargetAttachment registry type are not modelled, so the message above is recorded behavior only.

## Steps to Reproduce
1. git_clone, build and boot the emulator from this checkout, then replay simparity-behavioral-aws-v1 (or the single check cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected).
2. CreateStack with: ConnSecret (AWS::SecretsManager::Secret with GenerateSecretString over {"username":"probe"} generating key `password`), UserOnlySecret (SecretString = {"username":"probe"} only), Db (AWS::RDS::DBInstance, mysql/db.t3.micro/20 GiB, resolving MasterUsername and MasterUserPassword from ConnSecret), ConnAttachment (AWS::SecretsManager::SecretTargetAttachment to Db), a Gate (AWS::CloudFormation::WaitCondition with CreationPolicy ResourceSignal Count 1) and UserOnlyAttachment (SecretTargetAttachment of UserOnlySecret to Db, DependsOn the Gate).
3. Poll DescribeStacks(StackName=<stack id>) every 2 s and record whether the stack ever reaches a terminal status; signal the WaitCondition as the check does and confirm the gate releases.
4. Expect the UserOnlyAttachment to produce exactly one CREATE_FAILED event whose reason is 'Resource handler returned message: "The keys \"username\" and \"password\" must exist in the secret to attach a target." (RequestToken: <token>, HandlerErrorCode: <code>)', followed by ROLLBACK_COMPLETE. Observed: no terminal status at all.
5. DeleteStack and confirm DELETE_COMPLETE.
6. Re-replay cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected and confirm it completes within its budget and passes.
