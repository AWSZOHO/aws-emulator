Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: deadline.create-storage-profile-client-token-replay-returns-the-same-profile-and-reuse-with-other-parameters-rejected
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|ListStorageProfiles|NotImplemented
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline
Issue-Commit: e2e201b53a6b34437484373e0bef44ff2a2a8349

# Implement deadline ListStorageProfiles: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `e2e201b53a6b34437484373e0bef44ff2a2a8349`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListStorageProfiles

## Description
`ListStorageProfiles` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-deadline-deadline/src/ops/list_storage_profiles.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `ListStorageProfiles` call, so each one unblocks only when `ListStorageProfiles` works: `deadline.create-storage-profile-client-token-replay-returns-the-same-profile-and-reuse-with-other-parameters-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-deadline-deadline/src/ops/list_storage_profiles.rs`. Replaying the corpus, the emulator refused the `ListStorageProfiles` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListStorageProfiles operation: operation ListStorageProfiles is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the deadline emulator
Call ListStorageProfiles and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
