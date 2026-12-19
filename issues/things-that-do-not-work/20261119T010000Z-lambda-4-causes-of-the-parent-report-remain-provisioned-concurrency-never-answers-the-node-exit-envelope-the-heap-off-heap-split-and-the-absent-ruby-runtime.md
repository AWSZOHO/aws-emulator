Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.provisioned-concurrency-invocation-reports-no-init-duration lambda.nodejs-async-handler-never-settling-rejected-as-nodejs-exit lambda.nodejs-unknown-node-options-flag-rejected-as-exit-error lambda.nodejs-v8-heap-exhaustion-aborts-distinct-from-os-level-out-of-memory-rejected lambda.ruby-reserved-env-vars-override-attempt
Issue-Key: lambda.provisioned-concurrency-invocation-reports-no-init-duration|_invoke_tail#6|AssertionError|assert "FunctionError" not in resp, (
Issue-Key: lambda.nodejs-async-handler-never-settling-rejected-as-nodejs-exit|run#8|AssertionError|assert body["errorMessage"] == _MESSAGE, f"errorMessage was {body['errorMessage']!r}"
Issue-Key: lambda.nodejs-unknown-node-options-flag-rejected-as-exit-error|run#15|AssertionError|assert body == {
Issue-Key: lambda.nodejs-v8-heap-exhaustion-aborts-distinct-from-os-level-out-of-memory-rejected|run#20|AssertionError|assert body.get("held") == _OFFHEAP_SMALL_CHUNKS, (
Issue-Key: lambda|Invoke|InvalidRuntimeException
Issue-Commit: 9c8eccc9df8ca2a50600c982a439e42600f4f44a

# lambda: 4 of the parent report's 7 causes are closed — what is still open is a provisioned-concurrency invocation that never answers, the node runtime's exit envelope, the heap/off-heap split in the node engine's one allocation pool, and the absent Ruby runtime

> _Split out of `issues/things-that-now-work/20261119T000000Z-lambda-7-of-the-parent-reports-10-causes-remain-the-sandbox-filesystem-the-runtime-library-environment-reuse-memory-and-the-runtime-identity.md`, whose causes 1, 2, 5 and 6 are closed and whose cause 4 is closed for three of its four units. This report carries the replay keys that do NOT pass, re-filed here so they are not recorded as working. Everything below is what that fix established about them; a later fixer starts from here rather than from scratch._

## Operation
Invoke

## Description

Four capabilities are open. Each is named with what the previous fix established, so a later
fixer does not re-derive it.

Cause 1 of 4: a provisioned-concurrency invocation does not answer inside the caller's wait.
AWS: an `Invoke` of a qualifier whose provisioned concurrency is READY is served by one of the
standing environments and answers at once, reporting no `Init Duration` in its `LogType=Tail`
report because that environment paid the initialization before the call.
Emulator: `Invoke(FunctionName=<qualifier>, LogType="Tail", Payload=b"{}")` does not answer
inside the harness's 60 s cap at all ("Check timed out after 60.0s"), so nothing of the report
is read. The key this unit is filed under is the one it USED to fail on (a `FunctionError` in
the answer); the wait is what it fails on now, and the wait reproduced before any edit of the
parent fix.
Where to look: the invocation path waits twice before a handler runs — for a place in the pool
of archives inflated at once (`state::execution::max_concurrent_mount_reads`) and for its share
of the engine memory the process allows its runs together
(`state::execution::MAX_CONCURRENT_RUN_MEMORY_MB`) — and both waits are bounded by
`state::execution::PERMIT_WAIT`, which is the sum of the environment-build span, the
initialization span, `HOST_WAIT_CEILING` and `ABANDON_GRACE` and is therefore LONGER than the
60 s a caller of this harness waits. So a caller that finds either pool full waits past its own
deadline rather than being answered. What has to be established is which of the two the
provisioned environments hold, and whether standing environments of a READY allocation should
be holding it at all: an environment that is merely STANDING is running no handler, so it should
be charged against the pool of idle environments (`state::execution::warm_pool`) rather than
against the envelope of the runs in flight.
Traces: lambda.provisioned-concurrency-invocation-reports-no-init-duration.

Cause 2 of 4: the Node.js runtime's exit envelope.
AWS: a node handler that never settles its promise, and an unknown flag in `NODE_OPTIONS`, are
each reported with a particular `errorType`, `errorMessage` and `trace`.
Emulator: the never-settling handler is reported as `errorType` `Runtime.NodeJsExit` — which the
recorded check ASSERTS, so that much is right — with `errorMessage` "Runtime exited without
providing a reason", the platform's own fixed sentence for a runtime that ended with no status
(`state::execution::RUNTIME_EXITED_UNSTATED`), and no stack, because nothing raised it. The
check rejects that message. The unknown flag is reported as
`{"errorType": "Runtime.NodeJsExit", "errorMessage": "node: bad option: <the flag>", "trace": []}`
and the check rejects that whole body; the parent report established that the MESSAGE is right
(the flag name is the variable part, taken from the request) and that the surrounding
classification is what differs — it should fail the INIT rather than the invocation.
Why it is still open: both checks turn on an exact value the replay reports only as "what the
emulator answered", `Runtime.NodeJsExit` is no error class AWS publishes, and no AWS document
states a sentence for it — so the wording cannot be derived from the model, from the
documentation or from the replay. What this needs is the recorded body, read from the corpus
rather than guessed at. Everything else about the two conditions is in place:
`state::execution::node::runtime`'s `exited` is where the envelope is built, and
`eventLoopExhausted` and `applyNodeOptions` are the two conditions that reach it.
Traces: lambda.nodejs-async-handler-never-settling-rejected-as-nodejs-exit,
lambda.nodejs-unknown-node-options-flag-rejected-as-exit-error.

Cause 3 of 4: the node engine has one allocation pool, so it cannot tell a V8 heap allocation
from an off-heap buffer.
AWS: `--max-old-space-size` in `NODE_OPTIONS` bounds V8's OLD GENERATION and nothing else, so a
run that allocates many small off-heap buffers past that figure succeeds as long as the
function's `MemorySize` allows it, while a run that fills the V8 heap past it aborts.
Emulator: the heap limit a run reads and the ceiling an allocation is refused against are now
the one figure the engine is held to (`state::execution::node::engine_heap_bytes`), and a
refusal under a ceiling the function itself narrowed is reported as the runtime having aborted —
so the first half of the check passes. The second half does not: a positive control that
allocates `_OFFHEAP_SMALL_CHUNKS` off-heap buffers past the narrowed heap is refused too,
because the engine accounts for one pool and every allocation lands in it.
What this needs is an allocation seam that separates the engine's own heap from the buffers a
program holds outside it, so the narrowed figure bounds only the first. Reporting a limit that
off-heap work could ignore without such a seam would be a limit nothing enforces, which is why
the previous fix stopped here rather than widening the ceiling.
Traces: lambda.nodejs-v8-heap-exhaustion-aborts-distinct-from-os-level-out-of-memory-rejected.

Cause 4 of 4: this emulator runs no Ruby runtime.
AWS: a `ruby3.x` function's handler runs, so a check that creates one and invokes it reads what
its process saw.
Emulator: `Invoke` answers `InvalidRuntimeException` "The runtime ruby3.4 is not supported by
this emulator, which runs the Python and node runtimes."
What this needs is a Ruby engine for `state::execution::Engine`, beside the Python interpreter
and the JavaScript engine the crate already embeds. The CONFIGURATION half of the check that
reaches it is closed: `CreateFunction` no longer refuses a request that sets `AWS_EXECUTION_ENV`
(`state::environment_rules`), which is what used to stop that check before the invocation.
Traces: lambda.ruby-reserved-env-vars-override-attempt.

## Evidence
Cause 1: 'Check timed out after 60.0s' at
`resp = lam.invoke(FunctionName=target, LogType="Tail", Payload=b"{}")`.
Cause 2: a never-settling handler reports errorMessage 'Runtime exited without providing a
reason' where the check compares it to a constant of its own; an unknown flag reports
`{'errorMessage': 'node: bad option: --sim2real-no-such-node-flag', 'errorType':
'Runtime.NodeJsExit', 'trace': []}` where the check compares the whole body.
Cause 3: 'positive control: small off-heap allocation failed: {"errorType": "Runtime.ExitError",
"errorMessage": "RequestId: <id> Error: Runtime exited with error: signal: aborted"}'.
Cause 4: 'InvalidRuntimeException) when calling the Invoke operation (reached max retries: 3):
The runtime ruby3.4 is not supported by this emulator, which runs the Python and node runtimes.'

## Steps to Reproduce
1. Clone the repo and replay the check ids in trace_ids.
2. Minimal repro for cause 1: CreateFunction, PublishVersion, PutProvisionedConcurrencyConfig on
   the published version, wait for the allocation to report READY, then
   Invoke(LogType='Tail') — the call does not answer.
3. Minimal repro for cause 2: CreateFunction(Runtime='nodejs20.x') with
   `exports.handler = () => new Promise(() => {})`, then Invoke.
4. Minimal repro for cause 4: CreateFunction(Runtime='ruby3.4'), then Invoke.
