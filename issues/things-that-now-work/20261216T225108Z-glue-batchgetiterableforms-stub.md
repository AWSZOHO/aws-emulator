Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.batch-get-iterable-forms-duplicate-item-identifiers-rejected glue.batch-get-iterable-forms-malformed-asset-identifier-not-found glue.batch-get-iterable-forms-name-over-256-chars-rejected
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|BatchGetIterableForms|NotImplemented
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: b698fc55bfeb3f2528b88aed065372c874683937

# Implement glue BatchGetIterableForms: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `b698fc55bfeb3f2528b88aed065372c874683937`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetIterableForms

## Description
`BatchGetIterableForms` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-glue-awsglue/src/ops/batch_get_iterable_forms.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

3 recorded unit(s) fail on their `BatchGetIterableForms` call, so each one unblocks only when `BatchGetIterableForms` works: `glue.batch-get-iterable-forms-duplicate-item-identifiers-rejected`, `glue.batch-get-iterable-forms-malformed-asset-identifier-not-found`, `glue.batch-get-iterable-forms-name-over-256-chars-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-glue-awsglue/src/ops/batch_get_iterable_forms.rs`. Replaying the corpus, the emulator refused the `BatchGetIterableForms` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the BatchGetIterableForms operation: operation BatchGetIterableForms is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the glue emulator
Call BatchGetIterableForms and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
