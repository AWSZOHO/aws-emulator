Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup-external.agent-download-rejects-unlisted-platform
Issue-Shape-Id: com.amazonaws.backupexternal#BackupExternal
Issue-Key: backup-external.agent-download-rejects-unlisted-platform|run#4|AssertionError|assert got == ("ResourceNotFoundException", _NO_AGENT), (
Issue-Finder-Service: com.amazonaws.backupexternal#BackupExternal
Issue-Trace-Services: com.amazonaws.backupexternal#BackupExternal
Issue-Commit: 8b2425fb9ce56669dfcc40aefb51b1699ae096aa

# Implement backup-external GetAgentDownload: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `8b2425fb9ce56669dfcc40aefb51b1699ae096aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAgentDownload

## Description
`GetAgentDownload` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-backupexternal-backupexternal/src/ops/get_agent_download.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `GetAgentDownload` call, so each one unblocks only when `GetAgentDownload` works: `backup-external.agent-download-rejects-unlisted-platform`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-backupexternal-backupexternal/src/ops/get_agent_download.rs`. Replaying the corpus, the emulator refused the `GetAgentDownload` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_backup_external_agent_download_rejects_unlisted_platform.py", line 162, in run
    assert got == ("ResourceNotFoundException", _NO_AGENT), (
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: allowed platform WINDOWS on an appliance with no nodes was answered ('NotImplemented', 'operation GetAgentDownload is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the backup-external emulator
Call GetAgentDownload and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
