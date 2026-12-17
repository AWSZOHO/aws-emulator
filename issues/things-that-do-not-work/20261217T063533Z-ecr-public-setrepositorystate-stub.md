Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr-public.set-repository-state-free-repository-type-rejected ecr-public.set-repository-state-rejects-the-free-repository-type
Issue-Shape-Id: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Key: ecr-public.set-repository-state-free-repository-type-rejected|run#5|AssertionError|assert got == ("InvalidParameterException", _FREE_HAS_NO_STATE), (
Issue-Key: ecr-public.set-repository-state-rejects-the-free-repository-type|run#8|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Trace-Services: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# Implement ecr-public SetRepositoryState: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetRepositoryState

## Description
`SetRepositoryState` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-ecrpublic-spencerfrontendservice/src/ops/set_repository_state.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `SetRepositoryState` call, so each one unblocks only when `SetRepositoryState` works: `ecr-public.set-repository-state-free-repository-type-rejected`, `ecr-public.set-repository-state-rejects-the-free-repository-type`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-ecrpublic-spencerfrontendservice/src/ops/set_repository_state.rs`. Replaying the corpus, the emulator refused the `SetRepositoryState` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_ecr_public_set_repository_state_free_repository_type_rejected.py", line 50, in run
    assert got == ("InvalidParameterException", _FREE_HAS_NO_STATE), (
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: setting state AVAILABLE on a FREE repository answered ('NotImplemented', 'operation SetRepositoryState is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the ecr-public emulator
Call SetRepositoryState and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
