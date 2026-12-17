Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: deadline.associate-member-to-farm-unknown-identity-center-principal-rejected
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline.associate-member-to-farm-unknown-identity-center-principal-rejected|run#10|AssertionError|assert got == (404, "ResourceNotFoundException", "Principal ID or Identity Store ID not found."), (
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline
Issue-Commit: 628f580af112176c746d560fd54656a0f591a123

# Implement deadline AssociateMemberToFarm: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `628f580af112176c746d560fd54656a0f591a123`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateMemberToFarm

## Description
`AssociateMemberToFarm` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-deadline-deadline/src/ops/associate_member_to_farm.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `AssociateMemberToFarm` call, so each one unblocks only when `AssociateMemberToFarm` works: `deadline.associate-member-to-farm-unknown-identity-center-principal-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-deadline-deadline/src/ops/associate_member_to_farm.rs`. Replaying the corpus, the emulator refused the `AssociateMemberToFarm` call: File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_deadline_associate_member_to_farm_unknown_identity_center_principal_rejected.py", line 68, in run
    assert got == (404, "ResourceNotFoundException", "Principal ID or Identity Store ID not found."), (
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: associating an unknown principal with the farm answered (501, 'NotImplemented', 'operation AssociateMemberToFarm is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the deadline emulator
Call AssociateMemberToFarm and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
