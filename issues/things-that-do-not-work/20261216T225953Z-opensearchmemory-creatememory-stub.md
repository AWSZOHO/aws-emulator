Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearchmemory.create-memory-client-token-replay-returns-same-memory opensearchmemory.direct-memory-takes-strategy-type-and-generated-session-until-deleted opensearchmemory.list-memories-strategy-name-undeclared-or-over-255-rejected opensearchmemory.memory-access-rejected-outside-its-actor-and-strategy opensearchmemory.search-memories-actor-id-filter-in-query-rejected
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: opensearchmemory|CreateMemory|NotImplemented
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: 8835da7893412b2914409d308a74c9408138da0f

# Implement opensearchmemory CreateMemory: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `8835da7893412b2914409d308a74c9408138da0f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMemory

## Description
`CreateMemory` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-opensearchmemory-opensearchmemory/src/ops/create_memory.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

5 recorded unit(s) fail on their `CreateMemory` call, so each one unblocks only when `CreateMemory` works: `opensearchmemory.create-memory-client-token-replay-returns-same-memory`, `opensearchmemory.direct-memory-takes-strategy-type-and-generated-session-until-deleted`, `opensearchmemory.list-memories-strategy-name-undeclared-or-over-255-rejected`, `opensearchmemory.memory-access-rejected-outside-its-actor-and-strategy`, `opensearchmemory.search-memories-actor-id-filter-in-query-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-opensearchmemory-opensearchmemory/src/ops/create_memory.rs`. Replaying the corpus, the emulator refused the `CreateMemory` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the CreateMemory operation: operation CreateMemory is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the opensearchmemory emulator
Call CreateMemory and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
