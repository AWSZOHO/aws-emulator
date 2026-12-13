Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-get-durable-execution-alias-qualifier-arn-refused
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-get-durable-execution-alias-qualifier-arn-refused lambda-get-durable-execution-well-formed-arn-refusals lambda-get-durable-execution-history-arn-pattern-edge lambda-stop-durable-execution-alias-qualifier-arn-refused
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|GetDurableExecution|4xx->4xx|$.Message
Issue-Key: lambda|GetDurableExecution|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda|GetDurableExecution|4xx->4xx|status
Issue-Key: lambda|GetDurableExecutionHistory|4xx->4xx|$.Message
Issue-Key: lambda|GetDurableExecutionHistory|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda|GetDurableExecutionHistory|4xx->4xx|status
Issue-Key: lambda|StopDurableExecution|4xx->4xx|$.Message
Issue-Key: lambda|StopDurableExecution|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda|StopDurableExecution|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 0dba5ef69725666ac031b40864c6ebf478fe3145

# lambda durable executions: a well-formed qualified DurableExecutionArn for an absent function is refused InvalidParameterValueException instead of ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `0dba5ef69725666ac031b40864c6ebf478fe3145`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDurableExecution

## Description
This bundle has 3 causes, all one shared fault: every operation that takes a `DurableExecutionArn` as an httpLabel parses that ARN more narrowly than the modeled pattern, so a well-formed ARN whose function qualifier is a published version number or `$LATEST` is rejected as syntactically invalid. AWS accepts the ARN as well-formed, resolves it, finds no such function/execution, and answers ResourceNotFoundException. The emulator never gets as far as resolution and answers a validation error instead, so the wrong status CLASS (400 vs 404) and the wrong error code are returned for a plain not-found.

The modeled constraint is the ground truth here. Smithy: shape `DurableExecutionArn`, @length min 1 max 1024, @pattern `^arn:([a-zA-Z0-9-]+):lambda:([a-zA-Z0-9-]+):(\d{12}):function:([a-zA-Z0-9_-]+):(\$LATEST(?:\.PUBLISHED)?|[0-9]+)/durable-execution/([a-zA-Z0-9_-]+)/([a-zA-Z0-9_-]+)$`. The qualifier group explicitly admits BOTH a numeric published version and `$LATEST` (optionally `.PUBLISHED`), so an ARN carrying either qualifier satisfies the model and MUST NOT draw a syntax refusal. All three operations model both InvalidParameterValueException (400) and ResourceNotFoundException (404); the recorded responses select the latter.

--- Cause 1 of 3: GetDurableExecution ---
AWS: for a DurableExecutionArn that matches the modeled `DurableExecutionArn` pattern but names a function that does not exist, GetDurableExecution returns HTTP 404, `x-amzn-errortype: ResourceNotFoundException`, body of shape ResourceNotFoundException (members `Type`, `Message` — note the capital `M`, unlike InvalidParameterValueException's lowercase `message`) with `Message` = `Function not found`. That message is entirely FIXED text for this error class: it has no variable part, it does not interpolate the ARN, the function name or the execution id. Smithy: GetDurableExecution errors include ResourceNotFoundException @httpError 404; input DurableExecutionArn @httpLabel @required with the pattern above.
Emulator: returns HTTP 400 with `x-amzn-errortype: InvalidParameterValueException` and `Message` = `Invalid durable execution arn: '<the request's DurableExecutionArn>'` — fixed text `Invalid durable execution arn: ` followed by the ARN quoted from the request. The replayed ARN carried the `:1` published-version qualifier, which the modeled pattern admits.
Why: a client cannot distinguish "this execution is gone" from "you sent me garbage". SDK-level handling branches on the error code — ResourceNotFoundException is the normal, expected, often-swallowed outcome of polling an execution that has aged out or whose function was deleted, while InvalidParameterValueException is a non-retryable programming error that surfaces to the caller. A poller written against AWS treats a 404 as "stop polling, done" and treats a 400 as a bug to escalate, so correct client code fails loudly against the emulator on a path AWS resolves quietly. The 400-vs-404 status class also defeats generic retry/404-tolerant middleware.
Fix: the GetDurableExecution handler's input validation / ARN parsing for the DurableExecutionArn httpLabel. The parser must accept the full modeled qualifier alternation (numeric version, `$LATEST`, `$LATEST.PUBLISHED`) and fall through to state lookup, which raises ResourceNotFoundException when the function or execution is absent. Only an ARN that genuinely fails the modeled pattern should yield InvalidParameterValueException.
Traces: lambda-get-durable-execution-alias-qualifier-arn-refused#task#2; lambda-get-durable-execution-well-formed-arn-refusals#task#1.

--- Cause 2 of 3: GetDurableExecutionHistory ---
AWS: same rule on the same input member. For a DurableExecutionArn matching the modeled pattern whose function does not exist, GetDurableExecutionHistory returns HTTP 404, `x-amzn-errortype: ResourceNotFoundException`, `Message` = `Function not found` (fixed text, no interpolation). Smithy: GetDurableExecutionHistory errors include ResourceNotFoundException @httpError 404; input DurableExecutionArn @httpLabel @required, same pattern.
Emulator: returns HTTP 400 with `x-amzn-errortype: InvalidParameterValueException` and `Message` = `Invalid durable execution arn: '<the request's DurableExecutionArn>'`. The replayed ARN carried the `$LATEST` qualifier, which the modeled pattern admits explicitly.
Why: as cause 1, and worse for a paginated reader — GetDurableExecutionHistory is @paginated (Marker/NextMarker), so a history reader that tolerates a 404 mid-walk (execution expired while paging) instead aborts on a non-retryable 400.
Fix: the GetDurableExecutionHistory handler's ARN parsing/validation, same component and same correction as cause 1; share one parser across the durable-execution operations so the qualifier alternation cannot drift per operation.
Traces: lambda-get-durable-execution-history-arn-pattern-edge#task#2.

--- Cause 3 of 3: StopDurableExecution ---
AWS: same rule on the same input member. For a DurableExecutionArn matching the modeled pattern whose function does not exist, StopDurableExecution returns HTTP 404, `x-amzn-errortype: ResourceNotFoundException`, `Message` = `Function not found` (fixed text, no interpolation). Smithy: StopDurableExecution errors include ResourceNotFoundException @httpError 404; input DurableExecutionArn @httpLabel @required, same pattern.
Emulator: returns HTTP 400 with `x-amzn-errortype: InvalidParameterValueException` and `Message` = `Invalid durable execution arn: '<the request's DurableExecutionArn>'`. The replayed ARN carried the `:1` published-version qualifier.
Why: as cause 1, and this is a write path — stopping an execution is naturally idempotent against AWS, where a repeated or late Stop of a vanished execution returns 404 and the caller treats the intent as satisfied. Against the emulator the same call is a hard 400, so cleanup and cancellation logic cannot be made idempotent.
Fix: the StopDurableExecution handler's ARN parsing/validation, same component and same correction as cause 1.
Traces: lambda-stop-durable-execution-alias-qualifier-arn-refused#task#2.

Related open issues describe the durable-execution feature not running at all (20261128T011751Z-lambda-durable-execution-is-unusable-end-to-end.md, 20261213T014831Z-lambda-durable-execution-8-net-new-causes-the.md, 20261027T203721Z-lambda-a-durable-execution-is-accepted-but-never-runs.md). None of them covers this fault: this is purely the ARN-syntax gate in front of the three read/stop operations rejecting a qualifier the model admits, and it is observable without any execution ever running.

## Evidence
Replayed against the emulator from trace set simparity-wire-aws-v1 (325 fixtures, 3290 steps, 67 mismatched).

Cause 1 — GetDurableExecution, fixture lambda-get-durable-execution-alias-qualifier-arn-refused step task#2 (cluster also covers lambda-get-durable-execution-well-formed-arn-refusals#task#1):
  expected status 404, actual status 400
  $.Message: value_mismatch (expected 'Function not found', got "Invalid durable execution arn: 'arn:aws:lambda:us-west-2:000000000000:function:sim2real-probe-lambda-absent-0d11e9e4:1/durable-execution/run-764c1369/id-638ce96cd440d4e5'")
  $headers.x-amzn-errortype: shape_mismatch (expected ResourceNotFoundException, got 'InvalidParameterValueException')

Cause 2 — GetDurableExecutionHistory, fixture lambda-get-durable-execution-history-arn-pattern-edge step task#2:
  expected status 404, actual status 400
  $.Message: value_mismatch (expected 'Function not found', got "Invalid durable execution arn: 'arn:aws:lambda:us-west-2:000000000000:function:sim2real-probe-lambda-hpe-bc878ec3:$LATEST/durable-execution/edge-run/0f1e2d3c'")
  $headers.x-amzn-errortype: shape_mismatch (expected ResourceNotFoundException, got 'InvalidParameterValueException')

Cause 3 — StopDurableExecution, fixture lambda-stop-durable-execution-alias-qualifier-arn-refused step task#2:
  expected status 404, actual status 400
  $.Message: value_mismatch (expected 'Function not found', got "Invalid durable execution arn: 'arn:aws:lambda:us-west-2:000000000000:function:sim2real-probe-lambda-absent-262bc779:1/durable-execution/run-c23751f9/id-62476ae69cf6eb79'")
  $headers.x-amzn-errortype: shape_mismatch (expected ResourceNotFoundException, got 'InvalidParameterValueException')

The ARNs above are per-run values filling the template; the requirement is the rule, not these strings. Both qualifier forms exercised (`:1` and `:$LATEST`) are admitted by the modeled DurableExecutionArn @pattern, so neither request is malformed and neither may draw a 400.

Model evidence (services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json):
  DurableExecutionArn @pattern qualifier group = (\$LATEST(?:\.PUBLISHED)?|[0-9]+)  -> both forms legal
  GetDurableExecution        GET  /2025-12-01/durable-executions/{DurableExecutionArn}          errors: InvalidParameterValueException(400), ResourceNotFoundException(404)
  GetDurableExecutionHistory GET  /2025-12-01/durable-executions/{DurableExecutionArn}/history  errors: InvalidParameterValueException(400), ResourceNotFoundException(404)
  StopDurableExecution       POST /2025-12-01/durable-executions/{DurableExecutionArn}/stop     errors: InvalidParameterValueException(400), ResourceNotFoundException(404)
  ResourceNotFoundException: members Type, Message (capital M), @httpError 404

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Cause 1: GET /2025-12-01/durable-executions/arn:aws:lambda:<region>:<account>:function:<a-function-that-does-not-exist>:1/durable-execution/<run>/<id>
   Expect 404 + x-amzn-errortype: ResourceNotFoundException + {"Type":"User","Message":"Function not found"}. Observe 400 + InvalidParameterValueException + "Invalid durable execution arn: '<arn>'".
3. Cause 2: GET /2025-12-01/durable-executions/arn:aws:lambda:<region>:<account>:function:<absent-function>:$LATEST/durable-execution/<run>/<id>/history — same expected/observed divergence.
4. Cause 3: POST /2025-12-01/durable-executions/arn:aws:lambda:<region>:<account>:function:<absent-function>:1/durable-execution/<run>/<id>/stop — same expected/observed divergence.
5. Or replay the three fixtures directly: lambda-get-durable-execution-alias-qualifier-arn-refused#task#2, lambda-get-durable-execution-history-arn-pattern-edge#task#2, lambda-stop-durable-execution-alias-qualifier-arn-refused#task#2 (plus lambda-get-durable-execution-well-formed-arn-refusals#task#1 in cause 1's cluster). All four must pass before this issue is closed.
