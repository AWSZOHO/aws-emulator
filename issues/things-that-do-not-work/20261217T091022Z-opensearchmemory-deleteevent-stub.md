Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearchmemory.delete-event-by-another-actor-rejected-keeps-event-searchable opensearchmemory.delete-event-for-another-actor-rejected
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: opensearchmemory.delete-event-by-another-actor-rejected-keeps-event-searchable|run#24|AssertionError|assert code == _NOT_FOUND, f"DeleteEvent naming another actor answered {code!r}: {message!r}"
Issue-Key: opensearchmemory.delete-event-for-another-actor-rejected|run#17|AssertionError|assert got == missing, (
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: 7f4a6d3e3f3a02d93221a305d22ed09b7bf1ba3d

# Implement opensearchmemory DeleteEvent: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `7f4a6d3e3f3a02d93221a305d22ed09b7bf1ba3d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteEvent

## Description
`DeleteEvent` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-opensearchmemory-opensearchmemory/src/ops/delete_event.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `DeleteEvent` call, so each one unblocks only when `DeleteEvent` works: `opensearchmemory.delete-event-by-another-actor-rejected-keeps-event-searchable`, `opensearchmemory.delete-event-for-another-actor-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-opensearchmemory-opensearchmemory/src/ops/delete_event.rs`. Replaying the corpus, the emulator refused the `DeleteEvent` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_opensearchmemory_delete_event_by_another_actor_rejected_keeps_event_searchable.py", line 144, in run
    assert code == _NOT_FOUND, f"DeleteEvent naming another actor answered {code!r}: {message!r}"
           ^^^^^^^^^^^^^^^^^^
AssertionError: DeleteEvent naming another actor answered 'NotImplemented': 'operation DeleteEvent is scaffolded but not implemented in this emulator'

## Steps to Reproduce
Boot the opensearchmemory emulator
Call DeleteEvent and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
