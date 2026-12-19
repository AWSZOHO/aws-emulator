Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 35f7de95e926ecd075d4f0c5efe73729faf5e0c1

# lambda: the durable-execution RUNTIME surface a handler is written against, the CALLBACK checkpoint update, the handle's remaining fields and the durable invoke preconditions (5 of 7 causes)

> _Note: these causes were identified against the code base at commit `35f7de95e926ecd075d4f0c5efe73729faf5e0c1`._

> _What moved here: causes 1, 2, 3, 4 and 7 of the seven this report was filed with, plus the chained-invoke outcome classification of cause 6 — the behaviour is implemented and pinned by the service crate's own tests
> (`tests/all/durable_runtime_surface.rs`, `tests/all/durable_checkpoint_callback_updates.rs`,
> `tests/all/durable_checkpoint_update_constraints.rs`, `tests/all/durable_chained_invoke_child_outcome.rs`,
> `tests/all/durable_function_invoke_preconditions.rs`)._
>
> _What did NOT move: cause 5, the rest of cause 6, and the refusal WORDINGS and sub-items the recordings do not disclose. Those are re-filed as
> `issues/things-that-do-not-work/20261130T120000Z-lambda-durable-callback-plane-chained-invoke-child-handle-and-undisclosed-refusal-wordings.md`,
> and EVERY `Issue-Key` and `Issue-Trace-Id` of this bundle moved with them: the bundle's checks drive several causes each, so none of them is recorded as working here._

## Operation
CheckpointDurableExecution

## Description
Cause 1 of 7 — the durable invoke EVENT and the durable `LambdaContext` carry the rest of the runtime surface a durable handler is written against.
The event now carries `InitialExecutionState` beside `DurableExecutionArn` and `CheckpointToken` — the operations the execution has already taken, as every other reader of an execution's operations reports them, read off the stored execution — and the durable context exposes `create_callback` (which MINTS a callback and hands back the handle carrying the id, without waiting for it) and `run_in_child_context` (which runs a callable inside one `CONTEXT` operation of the execution, with every operation that callable takes recorded as running inside it, `OperationUpdate$ParentId`).
Where: `src/state/durable_run.rs`, `src/state/execution/durable_sdk_guest.rs`, `src/ops/invoke.rs`, `src/state/durable_callbacks.rs`, `src/state/durable_steps.rs`.

Cause 2 of 7 — a durable handler's own call to `CheckpointDurableExecution` is served.
The durable-execution RUNTIME operations are the ones a function's own run drives with the `CheckpointToken` Lambda issued it, so a call made WITH that function's own execution-role credential, to one of those operations, about a durable execution OF that function, is authorized by the token rather than by an identity policy. Every other caller of them is decided by IAM exactly as before, and request authentication is untouched.
Where: `src/service/control_plane_authorization.rs`.

Cause 3 of 7 — `CheckpointDurableExecution` opens a CALLBACK operation.
An update of type `CALLBACK` whose action is `START` opens a callback on the execution: the id is minted here, because `OperationUpdate` carries no member for one, the history takes the `CallbackStarted` event carrying it and the `CallbackOptions` the update named, and the answer reports the operation back under `NewExecutionState` with that id. It goes through the same mint the run's own `wait_for_callback` uses.
Where: `src/ops/checkpoint_durable_execution.rs`, `src/state/durable_callbacks.rs`.

Cause 4 of 7 — the remaining fields of the composite identifier.
A `DurableExecutionArn` is read as a request first: the version the function part is qualified by names one this endpoint could have minted, so a handle padded out to the member's own maximum in its version digits is refused as the identifier it fails to be. The execution's NAME is read on no width at all, because a name no execution was started under names the EXECUTION that is missing. The same reading applies to the values nested in `Updates`: an `OperationUpdate` member past the `@length` maximum the model declares for it is refused with the boundary's own clause before the checkpoint is applied.
Where: `src/state/durable_execution_arn.rs`, `src/ops/checkpoint_durable_execution.rs`.

Cause 6 of 7 (part) — what a chained invoke of a durable function is recorded as.
A chained invocation of a durable function is one durable execution of its own, so what the operation came to is that CHILD execution's own outcome, read back from the child: a child its `ExecutionTimeout` ended, and one a caller stopped, did not answer the operation, and the parent records `ChainedInvokeTimedOut` / `ChainedInvokeStopped` carrying the error the child holds.
Where: `src/state/execution/durable_sdk_guest.rs`, `src/state/durable_steps.rs`.

Cause 7 of 7 — the durable INVOKE and READ preconditions.
A durable execution is a resource of a DURABLE function, so a `DurableExecutionName` names the execution such an invocation starts and makes no invocation durable: a function that is not durable runs every invocation and answers no `DurableExecutionArn`, and a handle whose function part names a function that is not durable addresses no execution — the missing resource is the FUNCTION. `InvokeWithResponseStream` against a durable function is refused before the function is reached. A synchronous invocation whose execution its own `ExecutionTimeout` ended answers `200`, `FunctionError: Unhandled` and that timeout's own error document.
Where: `src/ops/invoke.rs`, `src/ops/invoke_with_response_stream.rs`, `src/state/durable_execution_arn.rs`, `src/state/durable_run.rs`.
