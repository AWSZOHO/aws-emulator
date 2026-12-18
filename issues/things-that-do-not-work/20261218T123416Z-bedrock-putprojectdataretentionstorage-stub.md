Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.default-project-retention-storage-rejected bedrock.retention-storage-destination-mismatch-outranks-archived-project
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.default-project-retention-storage-rejected|run#6|AssertionError|assert got == ("ValidationException", _DEFAULT), f"writing storage for the default project gave {got!r}"
Issue-Key: bedrock.retention-storage-destination-mismatch-outranks-archived-project|run#8|AssertionError|assert active == ("ValidationException", expected), f"{label} write on the active project gave {active!r}"
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 32924ce52896d9498f3855ff52c14eeb38d40da3

# Implement bedrock PutProjectDataRetentionStorage: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `32924ce52896d9498f3855ff52c14eeb38d40da3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutProjectDataRetentionStorage

## Description
`PutProjectDataRetentionStorage` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/ops/put_project_data_retention_storage.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `PutProjectDataRetentionStorage` call, so each one unblocks only when `PutProjectDataRetentionStorage` works: `bedrock.default-project-retention-storage-rejected`, `bedrock.retention-storage-destination-mismatch-outranks-archived-project`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/ops/put_project_data_retention_storage.rs`. Replaying the corpus, the emulator refused the `PutProjectDataRetentionStorage` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_bedrock_default_project_retention_storage_rejected.py", line 68, in run
    assert got == ("ValidationException", _DEFAULT), f"writing storage for the default project gave {got!r}"
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: writing storage for the default project gave ('NotImplemented', 'operation PutProjectDataRetentionStorage is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the bedrock emulator
Call PutProjectDataRetentionStorage and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
