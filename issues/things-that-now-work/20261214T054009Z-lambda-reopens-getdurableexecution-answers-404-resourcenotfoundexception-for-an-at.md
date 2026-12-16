Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.get-durable-execution-arn-past-1024-chars-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.get-durable-execution-arn-past-1024-chars-rejected|run#10|AssertionError|(status, code) == (400, "InvalidParameterValueException")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: a7c027b099843adbff3873b1cd1968f9323e9a13

# REOPENS: GetDurableExecution answers 404 ResourceNotFoundException for an at-maximum (1024-character) DurableExecutionArn where AWS answers 400 InvalidParameterValueException

> _Note: this issue was identified against the code base at commit `a7c027b099843adbff3873b1cd1968f9323e9a13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDurableExecution

## Description
REOPENS 20261209T095639Z-lambda-6-further-net-new-causes-durable-arn.md: its fix left the call refused. That issue's Cause 1 of 6 carried this exact replay key (`lambda.get-durable-execution-arn-past-1024-chars-rejected`) and is marked fixed, but GetDurableExecution still refuses the same request with the wrong status class, the wrong error code and the wrong message. This is not a new defect; it is that cause still open.

This issue has exactly ONE root cause.

Cause 1 of 1: GetDurableExecution does not validate DurableExecutionArn against its own ARN bound before resolving the function, so an ARN sitting exactly at the modeled length maximum falls through to state lookup and is answered as a missing function.

AWS: GetDurableExecution gates DurableExecutionArn ahead of any function/execution resolution. A DurableExecutionArn that satisfies the modeled @pattern and is exactly 1024 characters long (the @length maximum) is refused with HTTP 400, error code `InvalidParameterValueException`, and a message whose FIXED text is `Invalid durable execution arn: '` ... `'` — i.e. the literal prefix `Invalid durable execution arn: ` followed by the request's own DurableExecutionArn in single quotes. The only variable part of that message is the ARN value, taken verbatim from the request; nothing else in it varies. One character further (1025) is a different refusal entirely: HTTP 400, error code `ValidationException`, message `1 validation error detected: Value '<the request's DurableExecutionArn>' at 'durableExecutionArn' failed to satisfy constraint: Member must have length less than or equal to 1024` — fixed text around one variable part (the submitted value), with the member name `durableExecutionArn` and the bound 1024 taken from the model. Smithy (services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json): GetDurableExecution GET /2025-12-01/durable-executions/{DurableExecutionArn}; input member DurableExecutionArn @httpLabel @required, @length min 1 max 1024, @pattern ^arn:([a-zA-Z0-9-]+):lambda:([a-zA-Z0-9-]+):(\d{12}):function:([a-zA-Z0-9_-]+):(\$LATEST(?:\.PUBLISHED)?|[0-9]+)/durable-execution/([a-zA-Z0-9_-]+)/([a-zA-Z0-9_-]+)$; modeled errors include InvalidParameterValueException @httpError 400 and ResourceNotFoundException @httpError 404. The model fixes the length bound and the two candidate error shapes; that the at-maximum ARN selects InvalidParameterValueException rather than ResourceNotFoundException is recorded behavior only. Hypothesis: AWS's ARN parser additionally bounds the trailing durable-execution/run and id segments, so an ARN padded out to 1024 characters in the id segment fails parsing before resolution — but the requirement here is only the recorded status/code/message, not that explanation.

Emulator: answers HTTP 404 with error code `ResourceNotFoundException` and a message ending `Function not found`. It never applies the ARN gate; it parses the ARN far enough to extract a function name, looks it up, finds nothing, and reports the absent function. The second leg of the scenario (the 1025-character ARN, which must draw 400 `ValidationException` with the length-constraint message) is never reached because the check stops at the first divergence, so it is unverified and must be checked as part of the fix rather than assumed correct.

Why: a client cannot tell a malformed request from a missing resource. `ResourceNotFoundException` is the ordinary, expected, usually-swallowed outcome of reading a durable execution that has aged out or whose function was deleted; `InvalidParameterValueException` is a non-retryable programming error that must surface to the caller. Code written against AWS branches on exactly that distinction: a poller that treats 404 as "not created yet, keep waiting" spins forever against the emulator on a request AWS rejects outright as bad input, and 404-tolerant retry middleware swallows an error it is supposed to raise. The status class is wrong too (404 vs 400), so generic 4xx classification also diverges.

Fix: the input validation of the GetDurableExecution handler — the DurableExecutionArn httpLabel must be validated (length bound and ARN parse) before any function or execution lookup, emitting InvalidParameterValueException/400 with AWS's `Invalid durable execution arn: '<arn>'` wording for an ARN that fails the parse and ValidationException/400 with the `1 validation error detected: ...` wording for one past the 1024 bound; only an ARN that passes both may fall through to resolution and yield ResourceNotFoundException. Share that validator with GetDurableExecutionHistory and StopDurableExecution so the gate cannot drift per operation (see the related open issue 20261213T043257Z-lambda-durable-executions-a-well-formed-qualified-durableexecutionarn.md, which covers the opposite direction — a well-formed qualified ARN wrongly drawing a 400 — and does NOT cover this at-maximum-length case).

Traces: lambda.get-durable-execution-arn-past-1024-chars-rejected

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading `### lambda`, check `lambda.get-durable-execution-arn-past-1024-chars-rejected` [mismatch]:

  File "check_lambda_get_durable_execution_arn_past_1024_chars_rejected.py", line 61, in run
    (status, code) == (400, "InvalidParameterValueException")
  AssertionError: a 1024-character ARN answered (404, 'ResourceNotFoundException') with message ending 'Function not found'

Expected (AWS, first leg): status 400, code `InvalidParameterValueException`, message starting `Invalid durable execution arn: '` and ending `'`.
Actual (emulator): status 404, code `ResourceNotFoundException`, message ending `Function not found`.

Expected (AWS, second leg — not reached, so unverified): status 400, code `ValidationException`, message starting `1 validation error detected: Value '` and ending `' at 'durableExecutionArn' failed to satisfy constraint: Member must have length less than or equal to 1024`.

Message anatomy — `Invalid durable execution arn: ` is fixed text; the quoted ARN is the DurableExecutionArn copied from the request. `Function not found` is fixed text of the wrong error class. In the length message, `1 validation error detected: Value '`, `' at 'durableExecutionArn' failed to satisfy constraint: Member must have length less than or equal to ` are fixed, the quoted value comes from the request and `1024` is the modeled bound. The function name and account/region in any particular run's ARN are per-run values filling the template, not part of the requirement.

The prior issue 20261209T095639Z-lambda-6-further-net-new-causes-durable-arn.md recorded the identical evidence for its Cause 1 ("AssertionError: a 1024-character ARN answered (404, 'ResourceNotFoundException') with message ending 'Function not found'; expected (400, 'InvalidParameterValueException')") and is marked fixed; the replay shows the refusal unchanged.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. GetCallerIdentity to learn the partition and the 12-digit account id.
3. Build a DurableExecutionArn that satisfies the modeled @pattern and is EXACTLY 1024 characters long, by padding the execution-id segment:
   arn:<partition>:lambda:<region>:<account>:function:<a-function-name-that-does-not-exist>:$LATEST/durable-execution/run/xxxx...  (pad with 'x' until len == 1024)
4. Call GetDurableExecution(DurableExecutionArn=<that 1024-char ARN>).
   Expect: HTTP 400, x-amzn-errortype InvalidParameterValueException, message `Invalid durable execution arn: '<the ARN sent>'`.
   Observe: HTTP 404, ResourceNotFoundException, message ending `Function not found`.
5. Then call GetDurableExecution with the same ARN plus one more 'x' (1025 characters).
   Expect: HTTP 400, ValidationException, message `1 validation error detected: Value '<the ARN sent>' at 'durableExecutionArn' failed to satisfy constraint: Member must have length less than or equal to 1024`. This leg is currently unverified because step 4 fails first — confirm it as part of the fix.
6. Or replay the behavioral check directly: lambda.get-durable-execution-arn-past-1024-chars-rejected. It must pass before this issue is closed.
