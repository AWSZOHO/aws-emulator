Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ds__secretsmanager.update-hybrid-ad-with-neither-update-rejected-while-a-secret-only-update-passes
Issue-Key: ds__secretsmanager.update-hybrid-ad-with-neither-update-rejected-while-a-secret-only-update-passes|run#9|AssertionError|assert secret_only == lookup_miss, (
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.directoryservice#DirectoryService_20150416 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 8c51e8625d8880c2e9c63109ee2eba8eda305a6f

# Implement directory-service UpdateHybridAD: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `8c51e8625d8880c2e9c63109ee2eba8eda305a6f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateHybridAD

## Description
`UpdateHybridAD` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-directoryservice-directoryservice-20150416/src/ops/update_hybrid_ad.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `UpdateHybridAD` call, so each one unblocks only when `UpdateHybridAD` works: `ds__secretsmanager.update-hybrid-ad-with-neither-update-rejected-while-a-secret-only-update-passes`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-directoryservice-directoryservice-20150416/src/ops/update_hybrid_ad.rs`. Replaying the corpus, the emulator refused the `UpdateHybridAD` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_ds__secretsmanager_update_hybrid_ad_with_neither_update_rejected_while_a_secret_only_update_passes.py", line 75, in run
    assert secret_only == lookup_miss, (
           ^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: a secret-only update reached ('NotImplemented', 'operation UpdateHybridAD is scaffolded but not implemented in this emulator'), not the directory lookup

## Steps to Reproduce
Boot the directory-service emulator
Call UpdateHybridAD and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
