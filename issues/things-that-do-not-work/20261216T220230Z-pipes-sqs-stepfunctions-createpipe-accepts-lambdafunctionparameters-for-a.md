Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes__sqs__stepfunctions.pipes-state-machine-target-given-lambda-parameters-rejected
Issue-Key: pipes__sqs__stepfunctions.pipes-state-machine-target-given-lambda-parameters-rejected|run#29|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.pipes#Pipes com.amazonaws.sfn#AWSStepFunctions com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# pipes__sqs__stepfunctions: CreatePipe accepts LambdaFunctionParameters for a state-machine target

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
Cause 1 of 1: TargetParameters whose member does not match the target's service are accepted.

AWS: Smithy: CreatePipe models ValidationException (400); TargetParameters (PipeTargetParameters) carries one per-target-type member. Recorded behaviour: TargetParameters.LambdaFunctionParameters on a pipe whose Target is a Step Functions state machine ARN is refused with ValidationException and no pipe is created.

Emulator: the call returned HTTP 200 with `Arn: arn:aws:pipes:<region>:<account>:pipe/<name>`, DesiredState RUNNING, CurrentState CREATING — a pipe exists carrying parameters that can never apply to its target.

Why: a client's misconfiguration is accepted and then silently ignored at delivery time (for example the invocation type it asked for is not honoured), with no error at any point to explain why the configured behaviour never happens.

Fix: the CreatePipe handler's TargetParameters validation in Pipes — reject a parameters member that does not match the Target ARN's service, creating nothing.

Traces: pipes__sqs__stepfunctions.pipes-state-machine-target-given-lambda-parameters-rejected.

## Evidence
Expected: CreatePipe refused with ValidationException, nothing created.
Actual: AssertionError: CreatePipe accepted LambdaFunctionParameters for a state machine target: {'HTTPStatusCode': 200, 'Arn': 'arn:aws:pipes:us-west-2:000000000000:pipe/sim2real-xsvc-sfnparam-no<id>', 'DesiredState': 'RUNNING', 'CurrentState': 'CREATING', ...}.

## Steps to Reproduce
1. Create a queue, a state machine and a pipe role.
2. Call pipes:CreatePipe with Target=<the state machine ARN> and TargetParameters={'LambdaFunctionParameters': {'InvocationType': 'FIRE_AND_FORGET'}}.
3. The call returns 200 and creates the pipe instead of raising ValidationException.
