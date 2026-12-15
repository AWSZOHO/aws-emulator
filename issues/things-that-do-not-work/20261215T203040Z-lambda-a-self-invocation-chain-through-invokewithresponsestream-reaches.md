Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.stream-self-invocation-chain-stopped-by-recursion-guardrail-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.stream-self-invocation-chain-stopped-by-recursion-guardrail-rejected|_start_chain#10|Timeout|resp = lam.invoke_with_response_stream(
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: cbc07e05d72ff6acd76ee32847f259ce393ba69e

# lambda: a self-invocation chain through InvokeWithResponseStream reaches no verdict — the recursion guardrail never refuses it and the nested chain consumes the whole per-check budget

> _Note: this issue was identified against the code base at commit `cbc07e05d72ff6acd76ee32847f259ce393ba69e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeWithResponseStream

## Description
One net-new root cause, grounded in the single net-new failing check listed under the `lambda` heading (every other `lambda` failure in this sweep is marked OWNED by an existing issue and was skipped).

Cause 1 of 1: a function invoking itself through InvokeWithResponseStream is never stopped by the recursion guardrail, and the chain makes no progress inside the budget.
  AWS: Smithy — lambda models `PutFunctionRecursionConfig`/`GetFunctionRecursionConfig` with `RecursiveLoop` taking `Allow` or `Terminate`, and `InvokeWithResponseStream` returns an event stream of `PayloadChunk` and `InvokeComplete` frames, with `InvokeComplete.ErrorCode` carrying an in-band failure. AWS documents the recursive-loop guardrail: with `RecursiveLoop=Terminate` a function that invokes itself is stopped after approximately 16 invocations, and the invoking call is refused with `RecursiveInvocationException` and the message `The invocation request exceeded maximum recursion depth.` (fixed text, no variable parts). With `RecursiveLoop=Allow` the identical chain is not stopped by the guardrail and runs to the caller's own depth limit; flipping back to `Allow` lifts the refusal again.
  Emulator: no verdict is produced at all — `Error: Check timed out after 60.0s`. The whole per-check budget is spent inside the nested chain, so the emulator never reaches the point where the `Terminate` refusal would be observed; the guardrail's refusal is never produced, and the `Allow` positive control never completes either. Hypothesis: with response streaming buffered to completion (the behaviour already filed as open 20261128T180000Z-lambda-response-streaming-is-buffered-to-completion-and-re-framed.md), each level of the chain blocks on its child's full response before returning, so a chain with no depth cut-off cannot settle; with the guardrail working, the chain would terminate at ~16 levels long before the budget.
  Why: a client relying on the recursion guardrail gets no protection — a self-invoking streaming function is never refused with `RecursiveInvocationException`, so a runaway recursion that real Lambda stops after ~16 invocations instead runs until something else gives out, and `PutFunctionRecursionConfig(RecursiveLoop=Terminate)` has no observable effect on the InvokeWithResponseStream path.
  Fix: the InvokeWithResponseStream handler's recursion-guardrail check — the step that must count the chain depth carried on a nested invocation and refuse with `RecursiveInvocationException` / "The invocation request exceeded maximum recursion depth." once the function's `RecursiveLoop` is `Terminate`, together with whatever makes a nested streaming invoke unable to make progress.
  Traces: lambda.stream-self-invocation-chain-stopped-by-recursion-guardrail-rejected.

## Evidence
Expected: with `PutFunctionRecursionConfig(RecursiveLoop="Allow")` the chain reaches the handler's own depth limit and reports halt="limit"; with `RecursiveLoop="Terminate"` the nested InvokeWithResponseStream is refused with error code `RecursiveInvocationException` and message `The invocation request exceeded maximum recursion depth.` at a depth in the band around AWS's documented ~16 invocations; restoring `Allow` lets the identical chain reach its limit again.
Actual: no response at all within the budget — `Error: Check timed out after 60.0s`. Neither the Allow control nor the Terminate refusal is ever observed, so no `RecursiveInvocationException` is produced on this path.

## Steps to Reproduce
1. Create a python3.13 function whose handler calls lambda:InvokeWithResponseStream on `context.function_name` with `level+1` and drains the returned event stream, returning the child's report, and whose execution role grants lambda:InvokeFunction on itself only.
2. PutFunctionRecursionConfig(FunctionName=<fn>, RecursiveLoop="Allow") and start the chain with InvokeWithResponseStream at level 1 with a depth limit deeper than 16 (e.g. 22): the chain should reach the limit.
3. PutFunctionRecursionConfig(FunctionName=<fn>, RecursiveLoop="Terminate") and start the identical chain: the nested invoke should be refused with RecursiveInvocationException "The invocation request exceeded maximum recursion depth." at a depth around 16.
4. Observe that the chain never settles and the check is cut off at the 60 s budget without either outcome.
5. Replay: lambda.stream-self-invocation-chain-stopped-by-recursion-guardrail-rejected.
