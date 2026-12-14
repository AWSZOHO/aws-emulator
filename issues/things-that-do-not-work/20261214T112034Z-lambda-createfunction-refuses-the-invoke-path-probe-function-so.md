Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-function-invocation-paths
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-function-invocation-paths lambda-invoke-modes-comparison
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|Invoke|2xx->4xx|$.statusCode
Issue-Key: lambda|Invoke|2xx->4xx|status
Issue-Key: lambda|Invoke|2xx->4xx|$
Issue-Key: lambda|InvokeAsync|2xx->4xx|$
Issue-Key: lambda|InvokeAsync|2xx->4xx|status
Issue-Key: lambda|DeleteFunction|2xx->4xx|status
Issue-Key: lambda|Invoke|2xx->4xx|$.body
Issue-Related: 20261214T112034Z-lambda-enforces-an-1800-second-timeout-ceiling-where.md
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 49ff730c72ffea7905532e411e5c1b1c4093decd

# CreateFunction refuses the invoke-path probe function, so every Invoke and the teardown 404 (6 causes)

> _Note: this issue was identified against the code base at commit `49ff730c72ffea7905532e411e5c1b1c4093decd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
The emulator refuses the plain Zip/python3.12 function these invocation fixtures create, so the function never exists and every operation that addresses it answers ResourceNotFoundException. Six divergence clusters, one root refusal plus the five steps it strands.

Cause 1 of 6: CreateFunction returns 400 for a request AWS accepts 201.
  AWS: Smithy: CreateFunction POST /2015-03-31/functions, success code 201, required input FunctionName (@length 1..140), Role (RoleArn @pattern ^arn:(aws[a-zA-Z-]*)?:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$) and Code. The recorded request is an ordinary inline-Zip function — Runtime python3.12, Handler index.handler, PackageType Zip, a 174-byte ZipFile, MemorySize 128, Timeout 3, Architectures [x86_64] and a role ARN of the form arn:aws:iam::<account>:role/<role-name> — and AWS answers 201 with the full FunctionConfiguration (State 'Pending', StateReason 'The function is being created.', StateReasonCode 'Creating', LoggingConfig.LogGroup /aws/lambda/<function-name>, TracingConfig Mode PassThrough, SnapStart ApplyOn None / OptimizationStatus Off, EphemeralStorage Size 512, RuntimeVersionConfig).
  Emulator: answers 400 and returns none of those members. Hypothesis: a validation the emulator applies more narrowly than AWS to one of this request's members (the role ARN form or the inline ZipFile), since very similar creates succeed in other fixtures of this corpus.
  Why: the function is never created, so no client following this ordinary create-then-invoke sequence can get past step one.
  Fix: the CreateFunction request validation / handler.
  Traces: lambda-function-invocation-paths#setup#1 (same cluster: lambda-invoke-modes-comparison#setup#1).

Cause 2 of 6: synchronous Invoke answers 404 instead of 200.
  AWS: Smithy: Invoke POST /2015-03-31/functions/{FunctionName}/invocations returns 200 with the handler's payload (the recording's payload is the handler's JSON object with statusCode 200).
  Emulator: 404 with no payload at all, because the function does not exist.
  Why: a client gets ResourceNotFoundException where AWS returns the function's result.
  Fix: resolved by cause 1; nothing in Invoke itself.
  Traces: lambda-function-invocation-paths#task#2.

Cause 3 of 6: event-mode Invoke answers 404 instead of 202 with an empty body.
  AWS: Smithy: Invoke with InvocationType Event returns 202 and an empty body.
  Emulator: 404 with body {'__type': 'ResourceNotFoundException', 'Message': 'Function not found: <function ARN>', 'Type': 'User'}.
  Why: asynchronous enqueue fails where AWS accepts it.
  Fix: resolved by cause 1.
  Traces: lambda-function-invocation-paths#task#3.

Cause 4 of 6: InvokeAsync answers 404 instead of 202 with an empty body.
  AWS: Smithy: InvokeAsync returns 202 with an empty body.
  Emulator: 404 ResourceNotFoundException 'Function not found: <function ARN>'.
  Why: as cause 3, on the legacy async entry point.
  Fix: resolved by cause 1.
  Traces: lambda-function-invocation-paths#task#4.

Cause 5 of 6: the teardown DeleteFunction answers 404 instead of 204.
  AWS: Smithy: DeleteFunction returns 204 No Content for an existing function.
  Emulator: 404, so the fixture cannot clean up.
  Why: a client's teardown reports a failure for a function it believes it created.
  Fix: resolved by cause 1.
  Traces: lambda-function-invocation-paths#teardown#6 (same cluster: lambda-invoke-modes-comparison#teardown#7).

Cause 6 of 6: the invoke-modes comparison's synchronous Invoke answers 404 instead of 200 with the handler's body.
  AWS: Smithy: Invoke returns 200; the recording's response payload carries the handler's statusCode 200 and body 'hello'.
  Emulator: 404, no payload.
  Why: the whole sync-vs-async comparison is unobservable.
  Fix: resolved by cause 1.
  Traces: lambda-invoke-modes-comparison#task#2.

The open issue 20261209T162038Z-lambda-refuses-valid-requests-or-refuses-them-as.md bundles other valid-request refusals but does not carry any of these six fixture steps.

## Evidence
lambda-function-invocation-paths#setup#1 (CreateFunction): status expected 201, got 400; the whole recorded FunctionConfiguration body is absent (FunctionName, FunctionArn, Runtime python3.12, Handler index.handler, PackageType Zip, CodeSize 174, MemorySize 128, Timeout 3, State 'Pending', StateReason 'The function is being created.', StateReasonCode 'Creating', LoggingConfig, EphemeralStorage, TracingConfig, SnapStart, RuntimeVersionConfig, Architectures). Same cluster: lambda-invoke-modes-comparison#setup#1.
lambda-function-invocation-paths#task#2 (Invoke): status expected 200, got 404; $.statusCode expected 200, missing.
lambda-function-invocation-paths#task#3 (Invoke, Event): status expected 202 with body {}, got 404 with {'__type': 'ResourceNotFoundException', 'Message': 'Function not found: <arn>', 'Type': 'User'}.
lambda-function-invocation-paths#task#4 (InvokeAsync): status expected 202 with body {}, got 404 ResourceNotFoundException.
lambda-function-invocation-paths#teardown#6 (DeleteFunction): status expected 204, got 404.
lambda-invoke-modes-comparison#task#2 (Invoke): status expected 200, got 404; $.statusCode expected 200 and $.body expected 'hello', both missing.
Model citation: smithy_query operation=CreateFunction on services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json — http {POST /2015-03-31/functions, code 201}, Role @pattern as quoted.

## Steps to Reproduce
1. Replay fixture lambda-function-invocation-paths against the emulator.
2. Step setup#1: CreateFunction (Zip/python3.12/index.handler, inline ZipFile, role arn:aws:iam::<account>:role/<role>) returns 400 where the recording has 201.
3. Steps task#2, task#3, task#4: Invoke (sync), Invoke with InvocationType Event and InvokeAsync all return 404 ResourceNotFoundException instead of 200/202.
4. Step teardown#6: DeleteFunction returns 404 instead of 204.
5. Replay lambda-invoke-modes-comparison: setup#1 fails the same way and task#2's Invoke returns 404 instead of 200 with body 'hello'.
