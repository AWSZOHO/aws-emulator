Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive lambda__pipes__sqs.lambda-target-given-queue-target-parameters-rejected
Issue-Key: lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive|run#11|Timeout|resp = sqs.receive_message(QueueUrl=result_url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Key: lambda__pipes__sqs.lambda-target-given-queue-target-parameters-rejected|_refused#30|AssertionError|raise AssertionError(f"expected a refusal, the call returned {out!r}")
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.pipes#Pipes com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# lambda__pipes__sqs: a CloudFormation-deployed pipe with FilterCriteria never relays, and CreatePipe accepts SqsQueueParameters for a Lambda target

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
Two root causes in the Pipes surface with a Lambda target. The open issue 20261212T034911Z-lambda-pipes-sqs-the-under-permissioned-pipe-negative--r2.md covers the under-permissioned-pipe negative and does not carry either of these replay keys.

Cause 1 of 2: a pipe deployed by CloudFormation with a source filter pattern never delivers the matching record.
AWS: recorded behaviour only. A stack-provisioned pipe whose SourceParameters.FilterCriteria matches a record relays that record to its Lambda target, and the function's effect is observable within the stack's lifetime.
Emulator: the check waited on the pipe's effect and was killed at its 60s budget (`Check timed out after 60.0s`), so the matching record was never relayed.
Why: a client deploying pipes by template sees CREATE_COMPLETE and a pipe in RUNNING, but matching records are never forwarded, so the whole pipe is inert.
Fix: the Pipes relay loop for an SQS source with FilterCriteria (and its wiring from the CloudFormation AWS::Pipes::Pipe resource).
Traces: lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive.

Cause 2 of 2: CreatePipe accepts TargetParameters that do not belong to the target's type.
AWS: Smithy: CreatePipe models ValidationException (400) and takes TargetParameters as a union-like PipeTargetParameters whose members are per-target-type. Recorded behaviour: TargetParameters.SqsQueueParameters (MessageGroupId) on a pipe whose Target is a Lambda function ARN is refused with ValidationException and no pipe is created.
Emulator: the call returned HTTP 200 with `Arn: arn:aws:pipes:<region>:<account>:pipe/<name>`, CurrentState CREATING — a pipe exists with target parameters that can never apply.
Why: a client's misconfiguration is silently accepted and the parameters are ignored at runtime, so the behaviour it configured (a message group) never happens and no error ever says why.
Fix: the CreatePipe handler's TargetParameters validation — reject parameters whose member does not match the Target ARN's service, creating nothing.
Traces: lambda__pipes__sqs.lambda-target-given-queue-target-parameters-rejected.

## Evidence
Cause 1 — expected: the matching record relayed to the Lambda target. Actual: 'Check timed out after 60.0s'.
Cause 2 — expected: a refusal (ValidationException), nothing created. Actual: AssertionError: expected a refusal, the call returned {'HTTPStatusCode': 200, 'Arn': 'arn:aws:pipes:us-west-2:000000000000:pipe/sim2real-xsvc-lp-bad-<id>', 'DesiredState': 'STOPPED', 'CurrentState': 'CREATING', ...}.

## Steps to Reproduce
1. Deploy a stack with an AWS::Pipes::Pipe from an SQS queue to a Lambda function, with SourceParameters.FilterCriteria matching the record you send; send a matching record and look for the function's effect — none.
2. Call pipes:CreatePipe with Target=<a Lambda function ARN> and TargetParameters={'SqsQueueParameters': {'MessageGroupId': 'g1'}} — returns 200 and creates the pipe instead of a ValidationException.
