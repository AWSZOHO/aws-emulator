Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connect__lambda.associating-a-deleted-function-with-an-instance-rejected connect__lambda.saved-alias-reads-the-draft-function-while-default-read-keeps-the-published-one
Issue-Key: connect__lambda.associating-a-deleted-function-with-an-instance-rejected|run#16|AssertionError|assert got == expected, f"associating a deleted function: got {got!r}, expected {expected!r}"
Issue-Key: connect|AssociateLambdaFunction|NotImplemented
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 90ab7802670ab9777e8814960e23f76c9aff07da

# Implement connect AssociateLambdaFunction: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `90ab7802670ab9777e8814960e23f76c9aff07da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateLambdaFunction

## Description
`AssociateLambdaFunction` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-connect-amazonconnectservice/src/ops/associate_lambda_function.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `AssociateLambdaFunction` call, so each one unblocks only when `AssociateLambdaFunction` works: `connect__lambda.associating-a-deleted-function-with-an-instance-rejected`, `connect__lambda.saved-alias-reads-the-draft-function-while-default-read-keeps-the-published-one`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-connect-amazonconnectservice/src/ops/associate_lambda_function.rs`. Replaying the corpus, the emulator refused the `AssociateLambdaFunction` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_connect__lambda_associating_a_deleted_function_with_an_instance_rejected.py", line 188, in run
    assert got == expected, f"associating a deleted function: got {got!r}, expected {expected!r}"
           ^^^^^^^^^^^^^^^
AssertionError: associating a deleted function: got ('NotImplemented', 'operation AssociateLambdaFunction is scaffolded but not implemented in this emulator'), expected ('ResourceNotFoundException', 'Specified resource not found')

## Steps to Reproduce
Boot the connect emulator
Call AssociateLambdaFunction and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
